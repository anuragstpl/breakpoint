//! API keys live in the OS keychain (Windows Credential Manager, macOS Keychain). Environment variables win.

use crate::providers::{self, Auth};

const SERVICE: &str = "Breakpoint";

fn entry(name: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, name).ok()
}

pub fn set(name: &str, value: &str) -> anyhow::Result<()> {
    let e = entry(name).ok_or_else(|| anyhow::anyhow!("keychain unavailable"))?;
    if value.trim().is_empty() {
        let _ = e.delete_credential();
    } else {
        e.set_password(value.trim())?;
    }
    Ok(())
}

pub fn get(name: &str) -> Option<String> {
    entry(name).and_then(|e| e.get_password().ok()).filter(|s| !s.is_empty()).or_else(|| migrate(name))
}

/// A key saved under the app's old name: move it to the new entry.
fn migrate(name: &str) -> Option<String> {
    let old = keyring::Entry::new(crate::config::OLD_NAME, name).ok()?;
    let value = old.get_password().ok().filter(|s| !s.is_empty())?;
    if set(name, &value).is_ok() {
        let _ = old.delete_credential();
        log::info!("moved the {name} key to Breakpoint's keychain entry");
    }
    Some(value)
}

pub fn delete(name: &str) {
    if let Some(e) = entry(name) {
        let _ = e.delete_credential();
    }
    if let Ok(old) = keyring::Entry::new(crate::config::OLD_NAME, name) {
        let _ = old.delete_credential();
    }
}

/// The key for a provider: BREAKPOINT_API_KEY, the provider's own variable, the keychain, then (GitHub) `gh`.
pub fn key_for(provider: &str) -> Option<String> {
    let info = providers::get(provider);
    if let Some(k) = crate::config::env("API_KEY") {
        return Some(k);
    }
    if !info.env_key.is_empty() {
        if let Ok(k) = std::env::var(info.env_key) {
            if !k.is_empty() {
                return Some(k);
            }
        }
    }
    if let Some(k) = get(provider) {
        return Some(k);
    }
    if info.auth == Auth::GitHub {
        return gh_token();
    }
    None
}

/// Where the key came from, for the settings page. Never returns the key itself.
pub fn key_source(provider: &str) -> &'static str {
    let info = providers::get(provider);
    if crate::config::env("API_KEY").is_some() {
        return "env";
    }
    if !info.env_key.is_empty() && std::env::var(info.env_key).map(|k| !k.is_empty()).unwrap_or(false) {
        return "env";
    }
    if get(provider).is_some() {
        return "keychain";
    }
    if info.auth == Auth::GitHub && gh_token().is_some() {
        return "gh";
    }
    "none"
}

/// The token of the GitHub CLI's signed-in account.
pub fn gh_token() -> Option<String> {
    let exe = which::which("gh").ok()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["auth", "token"]);
    crate::util::no_window(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!token.is_empty()).then_some(token)
}
