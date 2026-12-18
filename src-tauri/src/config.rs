//! User settings, stored as JSON in the app config folder. API keys never go here: see `secrets`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    // --- model ---
    pub provider: String,
    pub model: String,
    /// Used in the "fastest" speed tier when set; otherwise the main model.
    pub fast_model: String,
    /// Overrides the provider's base URL (custom / self-hosted servers).
    pub base_url: String,
    /// "default" or "fastest" (smaller screenshots, fast model, fewer kept images).
    pub speed: String,

    // --- loop ---
    pub max_steps: u32,
    pub screenshot_max_width: u32,
    pub grid: bool,
    pub settle_seconds: f32,
    pub keep_screenshots: usize,
    pub use_ui_automation: bool,
    /// Type text by pasting it; off types key by key (for apps that block paste).
    pub type_by_paste: bool,

    // --- control and safety ---
    pub hotkey: String,
    pub mouse_speed: f32,
    pub confirm_all_actions: bool,
    pub mouse_interrupt: bool,
    pub grab_selection: bool,
    pub corner_failsafe: bool,
    pub instructions: String,

    // --- voice ---
    pub voice_enabled: bool,
    /// "always" (hands-free, acts when you pause) or "push" (only after the hotkey).
    pub voice_mode: String,
    pub wake_word: bool,
    pub wake_phrase: String,
    /// "auto" (Whisper on this computer if a model is downloaded, else a Groq / OpenAI key), "local",
    /// "openai", "groq", "custom".
    pub stt_provider: String,
    /// Whisper model for on-device speech to text (see stt_local::MODELS).
    pub stt_local_model: String,
    /// Names and terms to spell right, comma or newline separated.
    pub stt_vocabulary: String,
    /// People to call by name, one per line: `Mom = +91 98765 43210`.
    pub phone_contacts: String,
    /// The phone app can control this computer over the home network.
    pub remote_enabled: bool,
    pub remote_port: u16,
    /// Spoken shortcuts, one per line: "my email = sam@acme.com".
    pub stt_mappings: String,
    pub stt_model: String,
    pub stt_base_url: String,
    pub stt_language: String,
    pub mic_sensitivity: f32,
    pub speak_replies: bool,

    // --- look ---
    pub theme: String,
    pub accent: String,
    pub caption_background: String,
    pub caption_color: String,
    /// "top", "bottom", or "custom" (where the user dragged it: bar_x is its centre, bar_y its top edge).
    pub bar_position: String,
    pub bar_x: Option<f64>,
    pub bar_y: Option<f64>,
    /// Keep the bar a small pill that shows messages inline instead of unfolding over other windows.
    pub bar_compact: bool,
    /// Folded down to the orb.
    pub bar_minimized: bool,
    /// Fold the pill into the 3D ball while nothing is happening; it opens when you speak or it works.
    pub bar_auto_ball: bool,
    /// How the ball looks: globe, wave, eye, rings, liquid or pixel.
    pub bar_ball_style: String,
    pub show_in_capture: bool,

    pub onboarded: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: "openai".into(),
            model: String::new(),
            fast_model: String::new(),
            base_url: String::new(),
            speed: "default".into(),
            max_steps: 30,
            screenshot_max_width: 1280,
            grid: true,
            settle_seconds: 1.5,
            keep_screenshots: 2,
            use_ui_automation: true,
            type_by_paste: true,
            hotkey: if cfg!(target_os = "macos") { "Control+Alt+Space".into() } else { "Control+Alt+Space".into() },
            mouse_speed: 0.15,
            confirm_all_actions: false,
            mouse_interrupt: true,
            grab_selection: true,
            corner_failsafe: true,
            instructions: String::new(),
            voice_enabled: true,
            voice_mode: "always".into(),
            wake_word: false,
            wake_phrase: "Breakpoint".into(),
            stt_provider: "auto".into(),
            stt_local_model: crate::stt_local::DEFAULT_MODEL.into(),
            stt_vocabulary: String::new(),
            phone_contacts: String::new(),
            remote_enabled: false,
            remote_port: crate::remote::DEFAULT_PORT,
            stt_mappings: String::new(),
            stt_model: String::new(),
            stt_base_url: String::new(),
            stt_language: String::new(),
            mic_sensitivity: 0.5,
            speak_replies: false,
            theme: "system".into(),
            accent: "#7c5cff".into(),
            caption_background: "rgba(16, 16, 28, 0.88)".into(),
            caption_color: "#ffffff".into(),
            bar_position: "top".into(),
            bar_x: None,
            bar_y: None,
            bar_compact: false,
            bar_minimized: false,
            bar_auto_ball: true,
            bar_ball_style: "globe".into(),
            show_in_capture: false,
            onboarded: false,
        }
    }
}

impl Config {
    pub fn fastest(&self) -> bool {
        self.speed == "fastest"
    }

    /// The model to use for this run, after presets and the speed tier.
    pub fn effective_model(&self) -> String {
        let info = crate::providers::get(&self.provider);
        if self.fastest() {
            if !self.fast_model.trim().is_empty() {
                return self.fast_model.trim().to_string();
            }
            if !info.fast_model.is_empty() && self.model.trim().is_empty() {
                return info.fast_model.to_string();
            }
        }
        if !self.model.trim().is_empty() {
            return self.model.trim().to_string();
        }
        info.default_model.to_string()
    }

    pub fn effective_base_url(&self) -> String {
        if !self.base_url.trim().is_empty() {
            return self.base_url.trim().trim_end_matches('/').to_string();
        }
        crate::providers::get(&self.provider).base_url.trim_end_matches('/').to_string()
    }

    pub fn screenshot_width(&self) -> u32 {
        let w = self.screenshot_max_width.clamp(640, 2560);
        if self.fastest() { w.min(1024) } else { w }
    }

    pub fn vocabulary(&self) -> Vec<String> {
        self.stt_vocabulary.split([',', '\n']).map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).take(100).collect()
    }

    /// "phrase = text" lines (also accepts "=>" and "->").
    pub fn mappings(&self) -> Vec<(String, String)> {
        self.stt_mappings
            .lines()
            .filter_map(|l| {
                let (p, m) = l.split_once("=>").or_else(|| l.split_once("->")).or_else(|| l.split_once('='))?;
                let (p, m) = (p.trim(), m.trim());
                (!p.is_empty() && !m.is_empty()).then(|| (p.to_string(), m.to_string()))
            })
            .take(100)
            .collect()
    }

    pub fn kept_screenshots(&self) -> usize {
        if self.fastest() { 1 } else { self.keep_screenshots.clamp(1, 6) }
    }
}

/// An environment variable, also under the app's old name (WINDIVE_*).
pub fn env(name: &str) -> Option<String> {
    std::env::var(format!("BREAKPOINT_{name}"))
        .or_else(|_| std::env::var(format!("WINDIVE_{name}")))
        .ok()
        .filter(|v| !v.trim().is_empty())
}

/// The app was called WinDive before; its folders and keychain entries used that name.
pub const OLD_NAME: &str = "WinDive";

pub fn config_dir() -> PathBuf {
    if let Some(home) = env("HOME") {
        return PathBuf::from(home);
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Breakpoint")
}

/// First start after the rename: bring the old settings over (the old folder is left as it was).
fn migrate_settings() {
    if env("HOME").is_some() || config_file().exists() {
        return;
    }
    let Some(old) = dirs::config_dir().map(|d| d.join(OLD_NAME).join("config.json")) else { return };
    let Ok(text) = std::fs::read_to_string(&old) else { return };
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    if v.get("wake_phrase").and_then(|w| w.as_str()) == Some("Dive") {
        v["wake_phrase"] = "Breakpoint".into(); // the old default follows the new name
    }
    if std::fs::create_dir_all(config_dir()).is_ok() {
        match std::fs::write(config_file(), serde_json::to_string_pretty(&v).unwrap_or(text)) {
            Ok(()) => log::info!("moved settings from {}", old.display()),
            Err(e) => log::warn!("couldn't move old settings: {e}"),
        }
    }
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.json")
}

pub fn load() -> Config {
    migrate_settings();
    let path = config_file();
    let mut cfg: Config = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if let Some(p) = env("PROVIDER") {
        cfg.provider = p;
    }
    if let Some(m) = env("MODEL") {
        cfg.model = m;
    }
    if let Some(b) = env("BASE_URL") {
        cfg.base_url = b;
    }
    cfg
}

pub fn save(cfg: &Config) -> anyhow::Result<()> {
    let path = config_file();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(cfg)? + "\n")?;
    Ok(())
}
