//! Commands the web UI calls.

use crate::config::{self, Config};
use crate::engine::{self, Shared};
use crate::llm::{self, Backend, Event, Msg};
use crate::providers::{self, Auth, Kind};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager, State};

type R<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct AppStateView {
    config: Config,
    providers: Vec<providers::ProviderInfo>,
    key_sources: HashMap<String, String>,
    running: bool,
    muted: bool,
    listening: bool,
    version: String,
    platform: String,
    history: Vec<engine::HistoryItem>,
    status: String,
    uia: bool,
    config_path: String,
}

#[tauri::command]
pub fn get_state(engine: State<Shared>) -> AppStateView {
    let key_sources = providers::all()
        .iter()
        .filter(|p| matches!(p.auth, Auth::Key | Auth::KeyOrOAuth | Auth::GitHub))
        .map(|p| (p.id.to_string(), crate::secrets::key_source(p.id).to_string()))
        .chain([("stt".to_string(), if crate::secrets::get("stt").is_some() { "keychain" } else { "none" }.to_string())])
        .chain([(crate::stt_speechify::KEY_NAME.to_string(), crate::stt_speechify::key_source().to_string())])
        .collect();
    AppStateView {
        config: engine.cfg.read().clone(),
        providers: providers::all(),
        key_sources,
        running: engine.running(),
        muted: engine.voice.muted.load(Ordering::SeqCst),
        listening: engine.voice.listening.load(Ordering::SeqCst),
        version: env!("CARGO_PKG_VERSION").into(),
        platform: std::env::consts::OS.into(),
        history: engine.history.lock().clone(),
        status: engine.last_status.lock().clone(),
        uia: engine.reader.is_some(),
        config_path: config::config_file().to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub fn save_config(app: AppHandle, engine: State<Shared>, mut config: Config) -> R<()> {
    let old = engine.cfg.read().clone();
    // The bar owns its placement and folded state; Settings may hold an older copy of them.
    config.bar_minimized = old.bar_minimized;
    if config.bar_position == "custom" || (old.bar_position == "custom" && config.bar_position == old.bar_position) {
        config.bar_position = old.bar_position.clone();
        config.bar_x = old.bar_x;
        config.bar_y = old.bar_y;
    } else {
        config.bar_x = None;
        config.bar_y = None;
    }
    let refit = old.bar_position != config.bar_position;
    let remote_changed = old.remote_enabled != config.remote_enabled || old.remote_port != config.remote_port;
    config::save(&config).map_err(err)?;
    *engine.cfg.write() = config.clone();
    *engine.executor.speed.lock() = config.mouse_speed.clamp(0.0, 2.0);
    engine.executor.paste.store(config.type_by_paste, Ordering::SeqCst);
    if remote_changed {
        crate::remote::apply(engine.inner());
    }
    *engine.voice.sensitivity.lock() = config.mic_sensitivity;
    engine.voice.push_mode.store(config.voice_mode == "push", Ordering::SeqCst);
    if old.voice_enabled != config.voice_enabled {
        engine.voice.muted.store(!config.voice_enabled, Ordering::SeqCst);
        engine.emit("muted", json!(!config.voice_enabled));
    }
    if old.hotkey != config.hotkey {
        crate::register_hotkey(&app, &old.hotkey, &config.hotkey).map_err(err)?;
    }
    if old.show_in_capture != config.show_in_capture {
        crate::apply_capture_exclusion(&app, !config.show_in_capture);
    }
    if old.provider != config.provider && config.provider == "chatgpt" {
        let c = engine.codex.clone();
        tauri::async_runtime::spawn(async move {
            let _ = c.warm().await;
        });
    }
    let _ = app.emit("config", &config);
    if refit {
        let _ = app.emit_to("bar", "refit", ());
    }
    Ok(())
}

/// Fold the bar into the orb, or back.
#[tauri::command]
pub fn set_bar_minimized(app: AppHandle, engine: State<Shared>, minimized: bool) -> R<()> {
    let cfg = {
        let mut c = engine.cfg.write();
        c.bar_minimized = minimized;
        c.clone()
    };
    config::save(&cfg).map_err(err)?;
    let _ = app.emit("config", &cfg);
    Ok(())
}

#[tauri::command]
pub fn set_key(provider: String, key: String) -> R<String> {
    crate::secrets::set(&provider, &key).map_err(err)?;
    if provider == crate::stt_speechify::KEY_NAME {
        return Ok(crate::stt_speechify::key_source().to_string());
    }
    Ok(crate::secrets::key_source(&provider).to_string())
}

#[tauri::command]
pub fn clear_key(provider: String) -> R<String> {
    crate::secrets::delete(&provider);
    if provider == crate::stt_speechify::KEY_NAME {
        return Ok(crate::stt_speechify::key_source().to_string());
    }
    Ok(crate::secrets::key_source(&provider).to_string())
}

#[tauri::command]
pub async fn list_models(engine: State<'_, Shared>, provider: String, base_url: String) -> R<Vec<String>> {
    let mut cfg = engine.cfg.read().clone();
    cfg.provider = provider;
    cfg.base_url = base_url;
    llm::list_models(&cfg).await.map_err(err)
}

/// Send one tiny request with the current settings; report the reply and how long it took.
#[tauri::command]
pub async fn test_model(engine: State<'_, Shared>, config: Config) -> R<Value> {
    let backend = Backend::from_config(&config, &engine.codex).map_err(err)?;
    let started = Instant::now();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let msgs = vec![Msg::user_text("Reply with just the word: ready")];
    let run = backend.stream("You are a connection test. Reply with one word.", &msgs, &[], tx);
    let out = tokio::time::timeout(std::time::Duration::from_secs(90), run).await.map_err(|_| "No answer in 90 s".to_string())?;
    out.map_err(err)?;
    let mut text = String::new();
    while let Ok(ev) = rx.try_recv() {
        if let Event::Text(t) = ev {
            text.push_str(&t);
        }
    }
    Ok(json!({"reply": text.trim(), "ms": started.elapsed().as_millis() as u64, "model": config.effective_model()}))
}

#[derive(Serialize)]
pub struct AccountStatus {
    installed: bool,
    path: Option<String>,
    signed_in: Option<bool>,
}

#[tauri::command]
pub async fn account_status(provider: String) -> AccountStatus {
    tokio::task::spawn_blocking(move || {
        let info = providers::get(&provider);
        let path = providers::find_exe(&info);
        let signed_in = match (info.kind, &path) {
            (_, None) => None,
            (Kind::Codex, Some(_)) => crate::llm::codex::signed_in(),
            (Kind::GeminiCli, Some(_)) => {
                let home = dirs::home_dir().map(|h| h.join(".gemini"));
                Some(home.map(|h| h.join("oauth_creds.json").exists() || h.join("google_accounts.json").exists()).unwrap_or(false))
            }
            _ if info.auth == Auth::GitHub => Some(crate::secrets::gh_token().is_some()),
            _ => None,
        };
        AccountStatus { installed: path.is_some(), path: path.map(|p| p.to_string_lossy().to_string()), signed_in }
    })
    .await
    .unwrap_or(AccountStatus { installed: false, path: None, signed_in: None })
}

/// Open a terminal that installs the provider's CLI or signs in to it.
#[tauri::command]
pub fn account_action(provider: String, action: String) -> R<()> {
    let info = providers::get(&provider);
    let command = match action.as_str() {
        "install" => info.install,
        _ => info.sign_in,
    };
    if command.is_empty() {
        return Err("Nothing to run for this provider.".into());
    }
    let command = command.trim_start_matches("Install GitHub CLI, then run: ");
    open_terminal(command).map_err(err)
}

fn open_terminal(command: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd").args(["/c", "start", "Breakpoint", "cmd", "/k", command]).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        let script = format!("tell application \"Terminal\" to do script \"{}\"\ntell application \"Terminal\" to activate", command.replace('"', "\\\""));
        std::process::Command::new("osascript").args(["-e", &script]).spawn()?;
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::process::Command::new("x-terminal-emulator").args(["-e", command]).spawn()?;
    }
    Ok(())
}

#[tauri::command]
pub async fn sign_in_openrouter(app: AppHandle) -> R<String> {
    let opener = app.clone();
    let key = llm::oauth::openrouter(move |url| {
        use tauri_plugin_opener::OpenerExt;
        let _ = opener.opener().open_url(url, None::<&str>);
    })
    .await
    .map_err(err)?;
    crate::secrets::set("openrouter", &key).map_err(err)?;
    Ok("keychain".into())
}

#[tauri::command]
pub async fn submit(engine: State<'_, Shared>, text: String) -> R<()> {
    let e = engine.inner().clone();
    tauri::async_runtime::spawn(async move { engine::submit(e, text, "typed").await });
    Ok(())
}

#[tauri::command]
pub fn stop(engine: State<Shared>) {
    engine.stop("Stop button");
}

#[tauri::command]
pub fn decide(engine: State<Shared>, allow: bool, note: Option<String>) -> bool {
    engine.control.decide(if allow { crate::agent::Decision::Allow } else { crate::agent::Decision::Deny(note) })
}

#[tauri::command]
pub fn toggle_mic(engine: State<Shared>) -> bool {
    let muted = !engine.voice.muted.load(Ordering::SeqCst);
    engine.voice.muted.store(muted, Ordering::SeqCst);
    engine.emit("muted", json!(muted));
    crate::refresh_tray(&engine.app);
    muted
}

#[tauri::command]
pub fn listen_now(engine: State<Shared>) {
    engine.voice.armed.store(true, Ordering::SeqCst);
    if engine.voice.muted.load(Ordering::SeqCst) {
        engine.voice.muted.store(false, Ordering::SeqCst);
        engine.emit("muted", json!(false));
    }
}

#[tauri::command]
pub async fn new_chat(engine: State<'_, Shared>) -> R<()> {
    engine.agent.lock().await.reset();
    engine.history.lock().clear();
    let _ = engine.app.emit("history", Vec::<engine::HistoryItem>::new());
    Ok(())
}

#[tauri::command]
pub fn bar_fit(app: AppHandle, engine: State<Shared>, width: f64, height: f64) {
    if let Some(bar) = app.get_webview_window("bar") {
        let cfg = engine.cfg.read().clone();
        crate::fit_bar(&bar, width, height, &cfg);
    }
}

/// Async on purpose: a sync command runs on the main thread, and creating a window there deadlocks on
/// Windows (the window appears but its page never loads).
#[tauri::command]
pub async fn open_settings(app: AppHandle) {
    crate::show_settings(&app);
}

#[tauri::command]
pub fn hide_bar(app: AppHandle) {
    #[cfg(windows)]
    crate::focus::restore();
    let _ = app.emit_to("bar", "collapse", ());
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn installed_apps() -> Vec<String> {
    let mut v = crate::apps::list_names();
    v.sort();
    v
}

#[derive(Serialize)]
pub struct SttModel {
    #[serde(flatten)]
    model: crate::stt_local::Model,
    downloaded: bool,
}

#[tauri::command]
pub fn stt_models() -> Vec<SttModel> {
    crate::stt_local::MODELS
        .iter()
        .map(|m| SttModel { model: *m, downloaded: crate::stt_local::downloaded(m.id) })
        .collect()
}

/// Download a Whisper model, emitting "stt-download" {id, done, total} as it goes.
#[tauri::command]
pub async fn stt_download(app: AppHandle, id: String) -> R<()> {
    let a = app.clone();
    let i = id.clone();
    crate::stt_local::download(&id, move |done, total| {
        let _ = a.emit("stt-download", json!({"id": i, "done": done, "total": total}));
    })
    .await
    .map_err(err)?;
    crate::stt_local::warm(&id);
    Ok(())
}

#[tauri::command]
pub fn stt_remove(id: String) -> R<()> {
    crate::stt_local::remove(&id).map_err(err)
}

/// Open the app that places calls (Phone Link on Windows, FaceTime on macOS), to pair a phone or check it.
#[tauri::command]
pub async fn open_phone_app() -> Result<(), String> {
    if !cfg!(any(windows, target_os = "macos")) {
        return Err("Linux has no standard calling app. Calls work if an installed app handles tel: links.".into());
    }
    let app = if cfg!(target_os = "macos") { "FaceTime" } else { "Phone Link" };
    tokio::task::spawn_blocking(move || crate::apps::open(app).map(|_| ()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Couldn't open {app}: {e}"))
}

/// The phone remote's pairing details for Settings: the QR code, the link inside it and who is connected.
#[tauri::command]
pub async fn remote_info(engine: State<'_, Shared>) -> R<Value> {
    let (on, port) = {
        let c = engine.cfg.read();
        (c.remote_enabled, c.remote_port)
    };
    let connected = crate::remote::CONNECTED.load(Ordering::SeqCst);
    if !on {
        return Ok(json!({"enabled": false, "connected": connected}));
    }
    let r = tokio::task::spawn_blocking(move || -> anyhow::Result<(String, String)> {
        let link = crate::remote::pairing_link(port)?;
        let svg = crate::remote::qr_svg(&link)?;
        Ok((link, svg))
    })
    .await
    .map_err(err)?;
    Ok(match r {
        Ok((link, svg)) => json!({
            "enabled": true, "link": link, "qr": svg, "connected": connected, "port": port,
            "address": crate::remote::lan_ip().map(|i| i.to_string()), "name": crate::remote::computer_name(),
        }),
        Err(e) => json!({"enabled": true, "error": e.to_string(), "connected": connected}),
    })
}

/// Turn the phone remote on or off.
#[tauri::command]
pub fn set_remote(engine: State<Shared>, enabled: bool) -> R<()> {
    let cfg = {
        let mut c = engine.cfg.write();
        c.remote_enabled = enabled;
        c.clone()
    };
    config::save(&cfg).map_err(err)?;
    crate::remote::apply(engine.inner());
    Ok(())
}

/// Forget every paired phone: a new pairing code.
#[tauri::command]
pub fn reset_remote() -> R<()> {
    crate::remote::reset_token().map(|_| ()).map_err(err)
}
