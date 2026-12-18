//! Settings and API keys, in the app's private storage. On Android and iOS only this app can read it; the
//! system encrypts it at rest while the phone is locked.

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pairing {
    pub host: String,
    pub port: u16,
    pub token: String,
    /// SHA-256 of the computer's certificate, hex.
    pub fingerprint: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub provider: String,
    pub model: String,
    pub base_url: String,
    /// Speech to text for requests to this phone: "groq", "openai" or "computer" (the paired computer's).
    pub stt_provider: String,
    pub review_all: bool,
    pub ball: String,
    pub max_steps: u32,
    /// "phone" or "computer": who the next request goes to.
    pub target: String,
    pub pairing: Option<Pairing>,
    pub onboarded: bool,
    pub instructions: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            provider: "anthropic".into(),
            model: String::new(),
            base_url: String::new(),
            stt_provider: "groq".into(),
            review_all: false,
            ball: "globe".into(),
            max_steps: 30,
            target: "phone".into(),
            pairing: None,
            onboarded: false,
            instructions: String::new(),
        }
    }
}

impl Settings {
    pub fn effective_model(&self) -> String {
        if !self.model.trim().is_empty() {
            return self.model.trim().to_string();
        }
        crate::providers::get(&self.provider).default_model.to_string()
    }

    pub fn effective_base_url(&self) -> String {
        let b = if self.base_url.trim().is_empty() { crate::providers::get(&self.provider).base_url } else { self.base_url.trim() };
        b.trim_end_matches('/').to_string()
    }
}

static DIR: OnceLock<PathBuf> = OnceLock::new();
static SETTINGS: OnceLock<RwLock<Settings>> = OnceLock::new();
static KEYS: OnceLock<RwLock<BTreeMap<String, String>>> = OnceLock::new();

pub fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let s: Settings = std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let k: BTreeMap<String, String> = std::fs::read(dir.join("keys.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let _ = DIR.set(dir);
    let _ = SETTINGS.set(RwLock::new(s));
    let _ = KEYS.set(RwLock::new(k));
}

fn dir() -> PathBuf {
    DIR.get().cloned().unwrap_or_else(std::env::temp_dir)
}

fn write(name: &str, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp = dir().join(format!("{name}.tmp"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, dir().join(name))?;
    Ok(())
}

pub fn settings() -> Settings {
    SETTINGS.get().map(|s| s.read().clone()).unwrap_or_default()
}

pub fn save(s: Settings) -> anyhow::Result<()> {
    write("settings.json", &serde_json::to_vec_pretty(&s)?)?;
    if let Some(lock) = SETTINGS.get() {
        *lock.write() = s;
    }
    Ok(())
}

pub fn key(name: &str) -> Option<String> {
    KEYS.get()?.read().get(name).cloned().filter(|k| !k.trim().is_empty())
}

pub fn has_key(name: &str) -> bool {
    key(name).is_some()
}

pub fn set_key(name: &str, value: &str) -> anyhow::Result<()> {
    let Some(lock) = KEYS.get() else { anyhow::bail!("storage not ready") };
    let mut k = lock.write();
    if value.trim().is_empty() {
        k.remove(name);
    } else {
        k.insert(name.to_string(), value.trim().to_string());
    }
    write("keys.json", &serde_json::to_vec(&*k)?)
}

/// Read a pairing link from the computer's QR code: `breakpoint://pair?h=…&p=…&t=…&f=…&n=…`.
pub fn parse_pairing(link: &str) -> anyhow::Result<Pairing> {
    let u = url::Url::parse(link.trim()).map_err(|_| anyhow::anyhow!("That isn't a Breakpoint pairing code."))?;
    if u.scheme() != "breakpoint" {
        anyhow::bail!("That isn't a Breakpoint pairing code.");
    }
    let q: BTreeMap<String, String> = u.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let get = |k: &str| q.get(k).cloned().filter(|v| !v.is_empty());
    let p = Pairing {
        host: get("h").ok_or_else(|| anyhow::anyhow!("The pairing code has no address."))?,
        port: get("p").and_then(|p| p.parse().ok()).unwrap_or(47821),
        token: get("t").ok_or_else(|| anyhow::anyhow!("The pairing code has no token."))?,
        fingerprint: get("f").filter(|f| f.len() == 64 && f.chars().all(|c| c.is_ascii_hexdigit())).ok_or_else(|| anyhow::anyhow!("The pairing code is damaged."))?,
        name: get("n").unwrap_or_else(|| "My computer".into()),
    };
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pairing() {
        let f = "a".repeat(64);
        let p = parse_pairing(&format!("breakpoint://pair?h=192.168.1.5&p=47821&t=tok&f={f}&n=Desk%20PC")).unwrap();
        assert_eq!(p.host, "192.168.1.5");
        assert_eq!(p.port, 47821);
        assert_eq!(p.name, "Desk PC");
        assert!(parse_pairing("https://example.com").is_err());
        assert!(parse_pairing("breakpoint://pair?h=1.2.3.4&t=x&f=short").is_err());
    }
}
