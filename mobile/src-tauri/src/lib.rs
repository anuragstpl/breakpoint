//! Breakpoint for Android and iPhone: a remote for the paired computer, and an assistant that works the phone.

mod agent;
mod device;
mod llm;
#[path = "../../../src-tauri/src/pricing.rs"]
mod pricing;
#[path = "../../../src-tauri/src/providers.rs"]
#[allow(dead_code)]
mod providers;
mod remote;
mod store;
mod util;

use base64::Engine as _;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Providers that work from a phone: an API key or a server on the network (no desktop CLIs).
fn phone_providers() -> Vec<Value> {
    providers::all()
        .into_iter()
        .filter(|p| matches!(p.kind, providers::Kind::OpenAi | providers::Kind::Anthropic))
        .map(|p| {
            json!({
                "id": p.id, "label": p.label, "key_url": p.key_url, "default_model": p.default_model,
                "base_url": p.base_url, "needs_key": !matches!(p.auth, providers::Auth::None),
                "local": matches!(p.auth, providers::Auth::None) || p.id == "custom",
                "note": p.note, "has_key": store::has_key(p.id),
            })
        })
        .collect()
}

// Commands that reach the Android plugin are async: a plain command runs on the main thread, where a
// plugin call can never be answered.
#[tauri::command]
async fn get_state(app: AppHandle, remote: State<'_, Arc<remote::Remote>>) -> R<Value> {
    let s = store::settings();
    let device = device::status(&app).await;
    Ok(json!({
        "settings": s,
        "providers": phone_providers(),
        "device": device,
        "remote_connected": remote.connected.load(Ordering::SeqCst),
        "stt_keys": {"groq": store::has_key("groq"), "openai": store::has_key("openai")},
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

#[tauri::command]
fn save_settings(settings: store::Settings) -> R<()> {
    // The pairing is changed only by `pair` and `unpair`.
    let mut s = settings;
    s.pairing = store::settings().pairing;
    store::save(s).map_err(err)
}

#[tauri::command]
fn set_key(provider: String, key: String) -> R<()> {
    store::set_key(&provider, &key).map_err(err)
}

#[tauri::command]
async fn list_models() -> R<Vec<String>> {
    llm::list_models(&store::settings()).await.map_err(err)
}

#[tauri::command]
fn pair(app: AppHandle, remote: State<'_, Arc<remote::Remote>>, link: String) -> R<Value> {
    let p = store::parse_pairing(&link).map_err(err)?;
    let mut s = store::settings();
    s.pairing = Some(p.clone());
    s.target = "computer".into();
    store::save(s).map_err(err)?;
    remote.connect(app, p.clone());
    Ok(json!({"name": p.name}))
}

#[tauri::command]
fn unpair(remote: State<'_, Arc<remote::Remote>>) -> R<()> {
    remote.disconnect();
    let mut s = store::settings();
    s.pairing = None;
    s.target = "phone".into();
    store::save(s).map_err(err)
}

#[tauri::command]
fn reconnect(app: AppHandle, remote: State<'_, Arc<remote::Remote>>) {
    if let Some(p) = store::settings().pairing {
        remote.connect(app, p);
    }
}

/// A message for the paired computer: submit, stop, decide, mute or audio.
#[tauri::command]
fn remote_send(remote: State<'_, Arc<remote::Remote>>, message: Value) -> R<()> {
    remote.send(&message).map_err(err)
}

#[tauri::command]
fn run_task(app: AppHandle, agent: State<'_, Arc<agent::Agent>>, text: String) {
    let a = agent.inner().clone();
    tauri::async_runtime::spawn(agent::run(app, a, text));
}

#[tauri::command]
fn stop_task(agent: State<'_, Arc<agent::Agent>>) {
    agent.stop();
}

#[tauri::command]
fn decide(agent: State<'_, Arc<agent::Agent>>, allow: bool, note: Option<String>) -> bool {
    agent.decide(allow, note.filter(|n| !n.trim().is_empty()))
}

#[tauri::command]
async fn device_status(app: AppHandle) -> Value {
    device::status(&app).await
}

/// Open Android's accessibility settings, where the user turns Breakpoint on.
#[tauri::command]
async fn open_accessibility_settings(app: AppHandle) -> R<()> {
    tokio::task::spawn_blocking(move || app.state::<device::Device>().call("openAccessibilitySettings", json!({})).map(|_| ()))
        .await
        .map_err(err)?
        .map_err(err)
}

/// Open this app's page in Android's settings (for "Allow restricted settings").
#[tauri::command]
async fn open_app_settings(app: AppHandle) -> R<()> {
    tokio::task::spawn_blocking(move || app.state::<device::Device>().call("openAppSettings", json!({})).map(|_| ()))
        .await
        .map_err(err)?
        .map_err(err)
}

/// Speech to text on the phone: a 16 kHz WAV sent to Groq or OpenAI Whisper with the user's key.
#[tauri::command]
async fn transcribe(wav: String) -> R<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(wav).map_err(err)?;
    let s = store::settings();
    let (provider, base, model) = match s.stt_provider.as_str() {
        "openai" => ("openai", "https://api.openai.com/v1", "whisper-1"),
        _ => ("groq", "https://api.groq.com/openai/v1", "whisper-large-v3-turbo"),
    };
    let key = store::key(provider).ok_or_else(|| {
        format!(
            "Voice needs a {} key: add one in Settings → Voice, or use your keyboard's microphone.",
            if provider == "groq" { "Groq (free)" } else { "OpenAI" }
        )
    })?;
    let form = reqwest::multipart::Form::new()
        .text("model", model)
        .text("response_format", "json")
        .part("file", reqwest::multipart::Part::bytes(bytes).file_name("speech.wav").mime_str("audio/wav").map_err(err)?);
    let resp = llm::http().post(format!("{base}/audio/transcriptions")).bearer_auth(key).multipart(form).send().await.map_err(err)?;
    let v: Value = llm::check(resp).await.map_err(err)?.json().await.map_err(err)?;
    Ok(v["text"].as_str().unwrap_or("").trim().to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::new().level(log::LevelFilter::Info).build())
        .plugin(tauri_plugin_opener::init())
        .plugin(device::init());
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .setup(|app| {
            let dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("breakpoint-mobile"));
            store::init(dir);
            let remote = Arc::new(remote::Remote::default());
            app.manage(remote.clone());
            app.manage(Arc::new(agent::Agent::default()));
            if let Some(p) = store::settings().pairing {
                remote.connect(app.handle().clone(), p);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            save_settings,
            set_key,
            list_models,
            pair,
            unpair,
            reconnect,
            remote_send,
            run_task,
            stop_task,
            decide,
            device_status,
            open_accessibility_settings,
            open_app_settings,
            transcribe,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Breakpoint");
}
