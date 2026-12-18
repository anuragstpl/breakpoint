//! The phone's own controls. On Android a Kotlin plugin (`DevicePlugin`) talks to Breakpoint's
//! accessibility service, which reads the screen and taps, types and scrolls for the agent. iOS doesn't let
//! apps control other apps, so there the agent works through links: calls, messages, maps and Shortcuts.

use serde_json::{json, Value};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Wry};

pub struct Device {
    #[cfg(target_os = "android")]
    handle: tauri::plugin::PluginHandle<Wry>,
}

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("device")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            {
                let handle = api.register_android_plugin("app.breakpoint.mobile", "DevicePlugin")?;
                app.manage(Device { handle });
            }
            #[cfg(not(target_os = "android"))]
            {
                let _ = api;
                app.manage(Device {});
            }
            Ok(())
        })
        .build()
}

impl Device {
    /// Call the Android plugin. Blocks until it answers: call from a blocking thread.
    pub fn call(&self, method: &str, payload: Value) -> anyhow::Result<Value> {
        #[cfg(target_os = "android")]
        {
            return self.handle.run_mobile_plugin::<Value>(method, payload).map_err(|e| anyhow::anyhow!(plugin_error(&e.to_string())));
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (method, payload);
            anyhow::bail!("Controlling the screen works only on Android.")
        }
    }

    /// Whether this phone can be controlled: Android with Breakpoint's accessibility service turned on.
    pub fn status(&self) -> Value {
        if !cfg!(target_os = "android") {
            return json!({"platform": std::env::consts::OS, "control": false, "accessibility": false});
        }
        match self.call("status", json!({})) {
            Ok(v) => json!({"platform": "android", "control": v["accessibility"].as_bool().unwrap_or(false), "accessibility": v["accessibility"]}),
            Err(e) => json!({"platform": "android", "control": false, "accessibility": false, "error": e.to_string()}),
        }
    }
}

/// `Device::status` off the main thread: an Android plugin call made from the main thread waits for the
/// main thread, and never returns.
pub async fn status(app: &tauri::AppHandle) -> Value {
    let app = app.clone();
    tokio::task::spawn_blocking(move || app.state::<Device>().status()).await.unwrap_or_else(|_| json!({"control": false}))
}

#[cfg(target_os = "android")]
fn plugin_error(e: &str) -> String {
    // The plugin's own message, without the bridge's wrapping.
    e.trim_start_matches("PluginInvoke(").trim_end_matches(')').to_string()
}
