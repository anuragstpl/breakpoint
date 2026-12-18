//! Breakpoint: tell your computer what to do, and watch it happen.

mod agent;
mod api;
mod apps;
mod commands;
mod config;
mod context;
mod engine;
#[cfg(windows)]
mod focus;
mod input;
mod llm;
mod monitor;
mod phone;
mod pricing;
mod providers;
mod remote;
mod safety;
mod screen;
mod secrets;
mod stt_local;
mod stt_speechify;
mod tools;
mod uia;
mod util;
mod voice;

use engine::Shared;
use std::sync::atomic::Ordering;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

const BAR_W: f64 = 640.0;
const BAR_H: f64 = 72.0;

pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("breakpoint_lib=info")).init();
    // Send whisper.cpp's own output through the logger (filtered out by default) instead of stderr.
    whisper_rs::install_logging_hooks();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // `breakpoint --run "open my downloads"` hands the task to the running instance.
            match run_arg(&args) {
                Some(text) => submit_from_cli(app, text),
                None => show_bar(app, true),
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--background"])))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        if let Some(engine) = app.try_state::<Shared>() {
                            engine::on_hotkey(engine.inner());
                        }
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            api::open_phone_app,
            api::remote_info,
            api::set_remote,
            api::reset_remote,
            api::get_state,
            api::save_config,
            api::set_key,
            api::clear_key,
            api::list_models,
            api::test_model,
            api::account_status,
            api::account_action,
            api::sign_in_openrouter,
            api::submit,
            api::stop,
            api::decide,
            api::toggle_mic,
            api::listen_now,
            api::new_chat,
            api::bar_fit,
            api::open_settings,
            api::hide_bar,
            api::quit,
            api::installed_apps,
            api::stt_models,
            api::stt_download,
            api::stt_remove,
            api::set_bar_minimized,
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let engine = engine::Engine::new(handle.clone());
            app.manage(engine.clone());
            let cfg = engine.cfg.read().clone();

            make_overlay(&handle)?;
            make_bar(&handle)?;
            apply_capture_exclusion(&handle, !cfg.show_in_capture);
            make_tray(&handle)?;

            if let Err(e) = register_hotkey(&handle, "", &cfg.hotkey) {
                // Another app holds it: fall back to the first free alternative and remember it.
                log::warn!("hotkey {}: {e}", cfg.hotkey);
                let alternatives = ["Alt+Shift+Space", "Control+Shift+Space", "Control+Alt+D", "Alt+Shift+D"];
                if let Some(free) = alternatives.iter().find(|h| **h != cfg.hotkey && register_hotkey(&handle, "", h).is_ok()) {
                    log::info!("using {free} instead");
                    let mut c = engine.cfg.write();
                    c.hotkey = free.to_string();
                    let _ = config::save(&c);
                }
            }

            apps::warm();
            stt_local::dir(); // moves models downloaded under the app's old name
            engine::start_voice(&engine);
            remote::apply(&engine);
            if cfg.voice_enabled {
                if let Ok(Some(model)) = engine::local_stt(&cfg) {
                    stt_local::warm(&model);
                }
            }
            start_monitor(&engine);

            if cfg.provider == "chatgpt" {
                let c = engine.codex.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = c.warm().await {
                        log::warn!("codex: {e}");
                    }
                });
            }
            let args: Vec<String> = std::env::args().collect();
            if let Some(text) = run_arg(&args) {
                submit_from_cli(&handle, text);
            } else if !cfg.onboarded {
                show_settings(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Moved(pos) = event {
                if window.label() == "bar" {
                    bar_moved(window, *pos);
                }
            }
            // Closing Settings hides it; the bar and overlay come back if something closes them.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                if window.label() == "bar" {
                    let _ = window.show();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Breakpoint")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit(); // keep running in the tray when windows close
                } else if let Some(engine) = app.try_state::<Shared>() {
                    engine.control.stop();
                }
            }
        });
}

/// The text after `--run`, if any.
fn run_arg(args: &[String]) -> Option<String> {
    let i = args.iter().position(|a| a == "--run" || a == "run")?;
    let text = args[i + 1..].join(" ").trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn submit_from_cli(app: &AppHandle, text: String) {
    let Some(engine) = app.try_state::<Shared>() else { return };
    let engine = engine.inner().clone();
    show_bar(app, false);
    tauri::async_runtime::spawn(async move {
        // Give the bar a moment to unfold, then run it like a typed request (without stealing focus).
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        engine::submit(engine, text, "cli").await;
    });
}

fn make_overlay(app: &AppHandle) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("overlay.html".into()))
        .title("Breakpoint overlay")
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .focused(false)
        .visible(false)
        .inner_size(800.0, 600.0)
        .build()?;
    win.set_ignore_cursor_events(true)?;
    if let Some(engine) = app.try_state::<Shared>() {
        engine.place_overlay();
    }
    win.show()?;
    Ok(())
}

fn make_bar(app: &AppHandle) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, "bar", WebviewUrl::App("bar.html".into()))
        .title("Breakpoint")
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .focused(false)
        .visible(false)
        .inner_size(BAR_W, BAR_H)
        .build()?;
    let cfg = app.try_state::<Shared>().map(|e| e.cfg.read().clone()).unwrap_or_default();
    fit_bar(&win, BAR_W, BAR_H, &cfg);
    win.show()?;
    Ok(())
}

/// Size the bar to its content and keep it centred at the top (or bottom) of the work monitor.
/// When Breakpoint last moved the bar itself, so a drag by the user can be told apart.
static BAR_SET_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Bumped on each user drag; only the last one is saved.
static BAR_DRAG_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn fit_bar(win: &WebviewWindow, width: f64, height: f64, cfg: &config::Config) {
    let width = width.clamp(48.0, 900.0);
    let height = height.clamp(40.0, 900.0);
    BAR_SET_AT.store(util::now_ms(), Ordering::SeqCst);
    let _ = win.set_size(tauri::LogicalSize::new(width, height));
    let custom = match (cfg.bar_position.as_str(), cfg.bar_x, cfg.bar_y) {
        ("custom", Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    // The monitor the bar belongs on: the one holding its saved spot, else the one it is on.
    let monitors = win.available_monitors().unwrap_or_default();
    let holds = |m: &tauri::Monitor, x: f64, y: f64| {
        let s = m.scale_factor();
        let (p, z) = (m.position(), m.size());
        x >= p.x as f64 / s && x < (p.x as f64 + z.width as f64) / s && y >= p.y as f64 / s && y < (p.y as f64 + z.height as f64) / s
    };
    let monitor = custom
        .and_then(|(x, y)| monitors.iter().find(|m| holds(m, x, y)).cloned())
        .or_else(|| win.current_monitor().ok().flatten())
        .or_else(|| win.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let scale = m.scale_factor();
        let mpos = m.position();
        let msize = m.size();
        let wa = m.work_area();
        let (left, top) = (wa.position.x as f64 / scale, wa.position.y as f64 / scale);
        let (right, bottom) = (left + wa.size.width as f64 / scale, top + wa.size.height as f64 / scale);
        let (x, y) = match (custom, cfg.bar_position.as_str()) {
            // Centred on where the user put it, kept fully on screen as it grows.
            (Some((cx, ty)), _) => (cx - width / 2.0, ty),
            (None, "bottom") => (mpos.x as f64 / scale + (msize.width as f64 / scale - width) / 2.0, bottom - height - 16.0),
            _ => (mpos.x as f64 / scale + (msize.width as f64 / scale - width) / 2.0, top + 10.0),
        };
        let x = x.clamp(left, (right - width).max(left));
        let y = y.clamp(top, (bottom - height).max(top));
        let _ = win.set_position(tauri::LogicalPosition::new(x, y));
    }
    BAR_SET_AT.store(util::now_ms(), Ordering::SeqCst);
}

/// The user dragged the bar: remember the spot (its centre and top edge), saving once they let go.
fn bar_moved(window: &tauri::Window, pos: tauri::PhysicalPosition<i32>) {
    if util::now_ms().saturating_sub(BAR_SET_AT.load(Ordering::SeqCst)) < 500 {
        return; // our own move
    }
    let Some(engine) = window.app_handle().try_state::<Shared>() else { return };
    let scale = window.scale_factor().unwrap_or(1.0);
    let width = window.outer_size().map(|s| s.width as f64 / scale).unwrap_or(BAR_W);
    let (cx, ty) = (pos.x as f64 / scale + width / 2.0, pos.y as f64 / scale);
    {
        let mut c = engine.cfg.write();
        c.bar_position = "custom".into();
        c.bar_x = Some(cx);
        c.bar_y = Some(ty);
    }
    let gen = BAR_DRAG_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let engine = engine.inner().clone();
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        if BAR_DRAG_GEN.load(Ordering::SeqCst) != gen {
            return;
        }
        let cfg = engine.cfg.read().clone();
        if let Err(e) = config::save(&cfg) {
            log::warn!("saving bar position: {e}");
        }
        let _ = app.emit("config", &cfg);
    });
}

pub fn show_bar(app: &AppHandle, focus: bool) {
    if let Some(bar) = app.get_webview_window("bar") {
        let _ = bar.show();
        let _ = bar.unminimize();
        if focus {
            let _ = bar.set_focus();
        }
        let _ = app.emit_to("bar", "expand", focus);
    }
}

pub fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Breakpoint Settings")
        .inner_size(1040.0, 740.0)
        .min_inner_size(820.0, 560.0)
        .center()
        .decorations(true)
        .visible(true)
        .build();
    if let Err(e) = built {
        log::warn!("settings window: {e}");
    }
}

pub fn apply_capture_exclusion(app: &AppHandle, exclude: bool) {
    for label in ["bar", "overlay"] {
        if let Some(w) = app.get_webview_window(label) {
            #[cfg(windows)]
            if let Ok(h) = w.hwnd() {
                focus::exclude_from_capture(h.0 as isize, exclude);
            }
            #[cfg(not(windows))]
            {
                let _ = w.set_content_protected(exclude);
            }
        }
    }
}

pub fn register_hotkey(app: &AppHandle, old: &str, new: &str) -> anyhow::Result<()> {
    let gs = app.global_shortcut();
    if !old.is_empty() {
        if let Ok(s) = old.parse::<Shortcut>() {
            let _ = gs.unregister(s);
        }
    }
    let s: Shortcut = new.parse().map_err(|e| anyhow::anyhow!("invalid shortcut {new:?}: {e}"))?;
    gs.register(s).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}

fn start_monitor(engine: &Shared) {
    let (e1, e2, e3, e4, e5) = (engine.clone(), engine.clone(), engine.clone(), engine.clone(), engine.clone());
    monitor::start(
        engine.executor.clone(),
        monitor::Hooks {
            running: Box::new(move || e1.running()),
            interrupt_enabled: Box::new(move || e2.cfg.read().mouse_interrupt),
            corner_enabled: Box::new(move || e3.cfg.read().corner_failsafe),
            on_stop: Box::new(move |why| e4.stop(why)),
            on_takeover: Box::new(move || {
                if !e5.control.awaiting() {
                    e5.control.hold(1.5);
                }
            }),
        },
    );
}

fn make_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(app)?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("icon"))
        .tooltip("Breakpoint")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let engine = app.state::<Shared>();
            match event.id.as_ref() {
                "show" => show_bar(app, true),
                "settings" => {
                    // Off the main thread: building a window there can deadlock on Windows.
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move { show_settings(&app) });
                }
                "mic" => {
                    let muted = !engine.voice.muted.load(Ordering::SeqCst);
                    engine.voice.muted.store(muted, Ordering::SeqCst);
                    engine.emit("muted", serde_json::json!(muted));
                    refresh_tray(app);
                }
                "stop" => engine.stop("tray"),
                "autostart" => {
                    let al = app.autolaunch();
                    let on = al.is_enabled().unwrap_or(false);
                    let _ = if on { al.disable() } else { al.enable() };
                    refresh_tray(app);
                }
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_bar(tray.app_handle(), true);
            }
        })
        .build(app)?;
    Ok(())
}

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let muted = app.try_state::<Shared>().map(|e| e.voice.muted.load(Ordering::SeqCst)).unwrap_or(false);
    let auto = app.autolaunch().is_enabled().unwrap_or(false);
    Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "show", "Open Breakpoint", true, None::<&str>)?,
            &MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "mic", if muted { "Turn microphone on" } else { "Turn microphone off" }, true, None::<&str>)?,
            &MenuItem::with_id(app, "stop", "Stop the current task", true, None::<&str>)?,
            &CheckMenuItem::with_id(app, "autostart", "Start at login", true, auto, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit Breakpoint", true, None::<&str>)?,
        ],
    )
}

pub fn refresh_tray(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("main"), tray_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}
