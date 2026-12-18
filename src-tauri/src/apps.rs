//! Finding and opening apps, files and links. A wrong app is worse than asking, so a name that matches
//! nothing is an error, never a guess. Only http, https and mailto links are opened: other URL schemes
//! reach arbitrary OS protocol handlers.

use parking_lot::RwLock;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct App {
    pub name: String,
    /// A path to open, or on Windows `shell:AppsFolder\<AppID>`.
    pub target: String,
}

static INDEX: OnceLock<RwLock<Vec<App>>> = OnceLock::new();

fn index() -> &'static RwLock<Vec<App>> {
    INDEX.get_or_init(|| RwLock::new(Vec::new()))
}

/// Build the app index in the background; it takes a second on Windows.
pub fn warm() {
    std::thread::spawn(|| {
        let apps = scan();
        log::info!("indexed {} apps", apps.len());
        *index().write() = apps;
    });
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Common names people say for apps whose real names differ.
fn alias(name: &str) -> Option<&'static str> {
    let n = norm(name);
    Some(match n.as_str() {
        "chrome" | "googlechrome" => "Google Chrome",
        "edge" | "msedge" => "Microsoft Edge",
        "firefox" => "Firefox",
        "vscode" | "code" | "visualstudiocode" => "Visual Studio Code",
        "word" | "msword" | "microsoftword" => "Word",
        "excel" | "microsoftexcel" => "Excel",
        "powerpoint" | "ppt" => "PowerPoint",
        "outlook" => "Outlook",
        "teams" | "msteams" => "Microsoft Teams",
        "whatsapp" => "WhatsApp",
        "spotify" => "Spotify",
        "terminal" if cfg!(target_os = "macos") => "Terminal",
        "settings" | "systemsettings" | "preferences" if cfg!(target_os = "macos") => "System Settings",
        "finder" | "files" if cfg!(target_os = "macos") => "Finder",
        _ => return None,
    })
}

/// Built-in Windows programs that are not in the Start menu index under the name people use.
#[cfg(windows)]
fn builtin(name: &str) -> Option<&'static str> {
    Some(match norm(name).as_str() {
        "notepad" => "notepad.exe",
        "calculator" | "calc" => "calc.exe",
        "paint" | "mspaint" => "mspaint.exe",
        "explorer" | "fileexplorer" | "files" | "myfiles" | "windowsexplorer" => "explorer.exe",
        "taskmanager" | "taskmgr" => "taskmgr.exe",
        "controlpanel" => "control.exe",
        "cmd" | "commandprompt" => "cmd.exe",
        "powershell" => "powershell.exe",
        "terminal" | "windowsterminal" => "wt.exe",
        "snippingtool" | "snip" => "snippingtool.exe",
        "settings" | "windowssettings" => "ms-settings:",
        "downloads" | "mydownloads" | "downloadsfolder" => "::downloads",
        "documents" | "mydocuments" => "::documents",
        "desktop" if false => "",
        _ => return None,
    })
}

pub fn find(name: &str) -> Option<App> {
    let wanted = alias(name).map(str::to_string).unwrap_or_else(|| name.to_string());
    let q = norm(&wanted);
    if q.is_empty() {
        return None;
    }
    let mut apps = index().read().clone();
    if apps.is_empty() {
        apps = scan();
        *index().write() = apps.clone();
    }
    // Exact, then starts with, then a whole word of the name; the shortest name wins each tier.
    let tiers: [&dyn Fn(&str, &str) -> bool; 3] = [
        &|n: &str, _| norm(n) == q,
        &|n: &str, _| norm(n).starts_with(&q),
        &|n: &str, raw: &str| {
            let words: Vec<String> = n.split(|c: char| !c.is_alphanumeric()).map(norm).collect();
            words.iter().any(|w| w == &q) || (raw.contains(' ') && norm(n).contains(&q) && q.len() >= 4)
        },
    ];
    for tier in tiers {
        let mut hits: Vec<&App> = apps.iter().filter(|a| tier(&a.name, &wanted)).collect();
        hits.sort_by_key(|a| (is_uninstaller(&a.name), a.name.len()));
        if let Some(hit) = hits.into_iter().find(|a| !is_uninstaller(&a.name)) {
            return Some(hit.clone());
        }
    }
    None
}

fn is_uninstaller(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("uninstall") || n.contains("readme") || n.contains("help") && n.contains("documentation")
}

pub fn list_names() -> Vec<String> {
    index().read().iter().map(|a| a.name.clone()).collect()
}

const SAFE_SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];

fn has_scheme(t: &str) -> bool {
    let re = regex::Regex::new(r"^[a-zA-Z][a-zA-Z0-9+.\-]*:").unwrap();
    let drive = regex::Regex::new(r"^[a-zA-Z]:[\\/]").unwrap();
    re.is_match(t) && !drive.is_match(t)
}

fn looks_like_domain(t: &str) -> bool {
    let re = regex::Regex::new(r"^(?:www\.)?[a-z0-9\-]+(?:\.[a-z0-9\-]+)*\.[a-z]{2,}(?:/\S*)?$").unwrap();
    re.is_match(&t.to_lowercase())
}

/// What `open` would launch, without launching it: for the safety review and tests.
pub fn resolve(target: &str) -> anyhow::Result<String> {
    let t = target.trim().trim_matches('"');
    if t.is_empty() {
        anyhow::bail!("nothing to open");
    }
    if has_scheme(t) {
        let lower = t.to_lowercase();
        if SAFE_SCHEMES.iter().any(|s| lower.starts_with(s)) || (cfg!(windows) && lower.starts_with("ms-settings:")) {
            return Ok(t.to_string());
        }
        anyhow::bail!("refusing to open the URL scheme {:?}", t.split(':').next().unwrap_or(""));
    }
    if Path::new(t).exists() {
        return Ok(t.to_string());
    }
    if !t.contains(' ') && looks_like_domain(t) {
        return Ok(format!("https://{t}"));
    }
    #[cfg(windows)]
    if let Some(b) = builtin(t) {
        if let Some(folder) = b.strip_prefix("::") {
            let dir = match folder {
                "downloads" => dirs::download_dir(),
                "documents" => dirs::document_dir(),
                _ => None,
            };
            if let Some(d) = dir {
                return Ok(d.to_string_lossy().to_string());
            }
        } else {
            return Ok(b.to_string());
        }
    }
    #[cfg(target_os = "macos")]
    {
        let n = norm(t);
        if n == "downloads" || n == "mydownloads" {
            if let Some(d) = dirs::download_dir() {
                return Ok(d.to_string_lossy().to_string());
            }
        }
    }
    match find(t) {
        Some(app) => Ok(app.target),
        None => anyhow::bail!("no app called {t:?} on this computer"),
    }
}

pub fn open(target: &str) -> anyhow::Result<String> {
    let what = resolve(target)?;
    #[cfg(windows)]
    let before: std::collections::HashSet<isize> = crate::focus::app_windows().into_iter().map(|(h, _)| h).collect();
    launch(&what)?;
    // Windows opens a launched app behind the window in front: bring it forward so the next
    // keystrokes reach it.
    #[cfg(windows)]
    {
        let lower = what.to_lowercase();
        let hint = if lower.starts_with("http") || lower.starts_with("mailto:") {
            "chrome edge firefox brave opera vivaldi arc outlook mail".to_string()
        } else {
            let stem = std::path::Path::new(&what).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
            format!("{target} {stem}")
        };
        crate::focus::focus_launched(&before, &hint, std::time::Duration::from_secs(4));
    }
    Ok(what)
}

/// Open a link of a kind `open` refuses on purpose, for code that has already checked it: a `tel:` link
/// for a call the user approved. On Windows Phone Link handles it; on macOS, FaceTime.
pub fn open_uri(uri: &str) -> anyhow::Result<()> {
    anyhow::ensure!(uri.starts_with("tel:"), "only tel: links");
    #[cfg(windows)]
    {
        let before: std::collections::HashSet<isize> = crate::focus::app_windows().into_iter().map(|(h, _)| h).collect();
        shell_open(uri).map_err(|_| anyhow::anyhow!("No app on this PC places calls. Set up Phone Link (Start → Phone Link) and pair your phone."))?;
        crate::focus::focus_launched(&before, "phone link", std::time::Duration::from_secs(4));
        Ok(())
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        std::process::Command::new("open").arg(uri).spawn()?;
        #[cfg(not(target_os = "macos"))]
        std::process::Command::new("xdg-open").arg(uri).spawn()?;
        Ok(())
    }
}

fn launch(what: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        if let Some(id) = what.strip_prefix("shell:AppsFolder\\") {
            let mut cmd = std::process::Command::new("explorer.exe");
            cmd.arg(format!("shell:AppsFolder\\{id}"));
            cmd.spawn()?;
            return Ok(());
        }
        shell_open(what)
    }
    #[cfg(target_os = "macos")]
    {
        let lower = what.to_lowercase();
        if SAFE_SCHEMES.iter().any(|s| lower.starts_with(s)) || Path::new(what).exists() {
            std::process::Command::new("open").arg(what).spawn()?;
        } else {
            std::process::Command::new("open").args(["-a", what]).spawn()?;
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        // An installed app's .desktop entry: start it (xdg-open would open the file in an editor).
        if what.ends_with(".desktop") {
            if std::process::Command::new("gio").args(["launch", what]).spawn().is_ok() {
                return Ok(());
            }
            let id = Path::new(what).file_stem().and_then(|s| s.to_str()).unwrap_or(what);
            std::process::Command::new("gtk-launch").arg(id).spawn()?;
            return Ok(());
        }
        std::process::Command::new("xdg-open").arg(what).spawn()?;
        Ok(())
    }
}

#[cfg(windows)]
fn shell_open(what: &str) -> anyhow::Result<()> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file = HSTRING::from(what);
    let verb = HSTRING::from("open");
    let r = unsafe { ShellExecuteW(None, &verb, &file, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if r.0 as isize <= 32 {
        anyhow::bail!("could not open {what:?} (code {})", r.0 as isize);
    }
    Ok(())
}

// --- index --------------------------------------------------------------------------------------------

fn scan() -> Vec<App> {
    let mut apps = Vec::new();
    #[cfg(windows)]
    {
        apps.extend(start_apps());
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Ok(a) = std::env::var("APPDATA") {
            roots.push(PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Ok(p) = std::env::var("ProgramData") {
            roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Some(d) = dirs::desktop_dir() {
            roots.push(d);
        }
        for root in roots {
            walk(&root, 0, &mut |path| {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if ext == "lnk" || ext == "url" {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        apps.push(App { name: stem.to_string(), target: path.to_string_lossy().to_string() });
                    }
                }
            });
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/System/Applications"),
            PathBuf::from("/System/Applications/Utilities"),
            PathBuf::from("/Applications/Utilities"),
        ];
        if let Some(h) = dirs::home_dir() {
            roots.push(h.join("Applications"));
        }
        for root in roots {
            if let Ok(rd) = std::fs::read_dir(&root) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("app") {
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                            apps.push(App { name: stem.to_string(), target: p.to_string_lossy().to_string() });
                        }
                    }
                }
            }
        }
        apps.push(App { name: "Finder".into(), target: "/System/Library/CoreServices/Finder.app".into() });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let mut roots = vec![
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            PathBuf::from("/var/lib/snapd/desktop/applications"),
        ];
        if let Some(d) = dirs::data_dir() {
            roots.insert(0, d.join("applications"));
            roots.push(d.join("flatpak/exports/share/applications"));
        }
        for root in roots {
            walk(&root, 0, &mut |path| {
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    return;
                }
                if let Some(name) = desktop_name(path) {
                    apps.push(App { name, target: path.to_string_lossy().to_string() });
                }
            });
        }
    }
    // One entry per name, the first found (Start apps first on Windows: they include Store apps).
    let mut seen = std::collections::HashSet::new();
    apps.retain(|a| seen.insert(norm(&a.name)));
    apps
}

/// The display name of a Linux .desktop entry, or None for hidden entries.
#[cfg(not(any(windows, target_os = "macos")))]
fn desktop_name(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let (mut in_entry, mut name) = (false, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if in_entry {
                break;
            }
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            name.get_or_insert_with(|| v.trim().to_string());
        } else if matches!(line, "NoDisplay=true" | "Hidden=true" | "Type=Link" | "Type=Directory") {
            return None;
        }
    }
    name.filter(|n| !n.is_empty())
}

#[allow(dead_code)]
fn walk(dir: &Path, depth: usize, f: &mut dyn FnMut(&Path)) {
    if depth > 4 {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, depth + 1, f);
            } else {
                f(&p);
            }
        }
    }
}

/// Every app in the Start menu, Store apps included, through `Get-StartApps`.
#[cfg(windows)]
fn start_apps() -> Vec<App> {
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ForEach-Object { $_.Name + \"`t\" + $_.AppID }",
    ]);
    crate::util::no_window(&mut cmd);
    let Ok(out) = cmd.output() else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (name, id) = l.split_once('\t')?;
            let (name, id) = (name.trim(), id.trim());
            if name.is_empty() || id.is_empty() {
                return None;
            }
            Some(App { name: name.to_string(), target: format!("shell:AppsFolder\\{id}") })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes() {
        assert!(resolve("javascript:alert(1)").is_err());
        assert!(resolve("file:///c:/x").is_err());
        assert_eq!(resolve("https://example.com").unwrap(), "https://example.com");
        assert_eq!(resolve("example.com").unwrap(), "https://example.com");
        assert_eq!(resolve("mailto:a@b.c").unwrap(), "mailto:a@b.c");
    }
}
