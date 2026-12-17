//! Mouse and keyboard. Every action goes through `Executor`, which records where the agent last put the
//! cursor and until when it is busy, so the monitor can tell the user's own input from the agent's.

use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub struct Executor {
    lock: Mutex<()>,
    /// Type text by pasting it (fast and reliable); false types key by key.
    pub paste: std::sync::atomic::AtomicBool,
    /// Seconds a cursor move takes; 0 is instant.
    pub speed: Mutex<f32>,
    last_pos: Mutex<Option<(i32, i32)>>,
    busy_until_ms: AtomicU64,
    epoch: Instant,
}

fn enigo() -> anyhow::Result<Enigo> {
    Enigo::new(&Settings::default()).map_err(|e| anyhow::anyhow!("input unavailable: {e:?}"))
}

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> anyhow::Result<T> {
    r.map_err(|e| anyhow::anyhow!("{e:?}"))
}

impl Executor {
    pub fn new(speed: f32) -> Self {
        Self {
            lock: Mutex::new(()),
            paste: std::sync::atomic::AtomicBool::new(true),
            speed: Mutex::new(speed),
            last_pos: Mutex::new(None),
            busy_until_ms: AtomicU64::new(0),
            epoch: Instant::now(),
        }
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn mark(&self, pos: Option<(i32, i32)>, extra: f32) {
        if let Some(p) = pos {
            *self.last_pos.lock() = Some(p);
        }
        let until = self.now_ms() + (extra * 1000.0) as u64;
        self.busy_until_ms.fetch_max(until, Ordering::SeqCst);
    }

    pub fn busy(&self) -> bool {
        self.now_ms() < self.busy_until_ms.load(Ordering::SeqCst)
    }

    pub fn last_pos(&self) -> Option<(i32, i32)> {
        *self.last_pos.lock()
    }

    fn glide(&self, e: &mut Enigo, x: i32, y: i32) -> anyhow::Result<()> {
        let speed = *self.speed.lock();
        let (sx, sy) = e.location().unwrap_or((x, y));
        let dist = (((x - sx).pow(2) + (y - sy).pow(2)) as f64).sqrt();
        if speed <= 0.01 || dist < 4.0 {
            ok(e.move_mouse(x, y, Coordinate::Abs))?;
            return Ok(());
        }
        let total = Duration::from_secs_f32(speed);
        let steps = ((speed * 90.0) as u32).clamp(4, 60);
        let start = Instant::now();
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let k = 1.0 - (1.0 - t).powi(3); // ease out
            let px = sx as f64 + (x - sx) as f64 * k;
            let py = sy as f64 + (y - sy) as f64 * k;
            ok(e.move_mouse(px.round() as i32, py.round() as i32, Coordinate::Abs))?;
            *self.last_pos.lock() = Some((px.round() as i32, py.round() as i32));
            let due = total.mul_f64(t);
            if let Some(wait) = due.checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
        }
        ok(e.move_mouse(x, y, Coordinate::Abs))?;
        Ok(())
    }

    pub fn move_to(&self, x: i32, y: i32) -> anyhow::Result<()> {
        let _g = self.lock.lock();
        self.mark(Some((x, y)), *self.speed.lock() + 0.3);
        let mut e = enigo()?;
        self.glide(&mut e, x, y)?;
        self.mark(Some((x, y)), 0.25);
        Ok(())
    }

    pub fn click(&self, x: i32, y: i32, button: &str, clicks: u32) -> anyhow::Result<()> {
        let _g = self.lock.lock();
        self.mark(Some((x, y)), *self.speed.lock() + 0.6);
        let mut e = enigo()?;
        self.glide(&mut e, x, y)?;
        let b = match button {
            "right" => Button::Right,
            "middle" => Button::Middle,
            _ => Button::Left,
        };
        for i in 0..clicks.max(1) {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(60));
            }
            ok(e.button(b, Direction::Click))?;
        }
        self.mark(Some((x, y)), 0.3);
        Ok(())
    }

    pub fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> anyhow::Result<()> {
        let _g = self.lock.lock();
        let speed = (*self.speed.lock()).max(0.3);
        self.mark(Some((x1, y1)), speed * 2.0 + 1.0);
        let mut e = enigo()?;
        self.glide(&mut e, x1, y1)?;
        ok(e.button(Button::Left, Direction::Press))?;
        std::thread::sleep(Duration::from_millis(80));
        let old = *self.speed.lock();
        *self.speed.lock() = speed;
        let moved = self.glide(&mut e, x2, y2);
        *self.speed.lock() = old;
        std::thread::sleep(Duration::from_millis(80));
        ok(e.button(Button::Left, Direction::Release))?;
        moved?;
        self.mark(Some((x2, y2)), 0.3);
        Ok(())
    }

    /// Positive scrolls up, negative down, about 5 per page.
    pub fn scroll(&self, amount: i32, at: Option<(i32, i32)>) -> anyhow::Result<()> {
        let _g = self.lock.lock();
        self.mark(at, *self.speed.lock() + 0.8);
        let mut e = enigo()?;
        if let Some((x, y)) = at {
            self.glide(&mut e, x, y)?;
        }
        // enigo: positive lengths scroll down.
        let clicks = amount.clamp(-50, 50);
        let step = if clicks > 0 { -1 } else { 1 };
        for _ in 0..clicks.abs() {
            ok(e.scroll(step, Axis::Vertical))?;
            std::thread::sleep(Duration::from_millis(12));
        }
        self.mark(at, 0.3);
        Ok(())
    }

    pub fn type_text(&self, text: &str) -> anyhow::Result<()> {
        let _g = self.lock.lock();
        self.mark(None, 0.6 + text.chars().count() as f32 * 0.012);
        let mut e = enigo()?;
        // Type line by line so a newline is a real Enter press in every app.
        let mut first = true;
        for line in text.split('\n') {
            if !first {
                ok(e.key(Key::Return, Direction::Click))?;
            }
            first = false;
            let line = line.trim_end_matches('\r');
            if line.chars().count() > 2 && self.paste.load(Ordering::SeqCst) {
                if paste_line(&mut e, line).is_ok() {
                    continue;
                }
            }
            if !line.is_empty() {
                type_line(&mut e, line)?;
            }
        }
        self.mark(None, 0.3);
        Ok(())
    }

    pub fn press(&self, keys: &[String]) -> anyhow::Result<()> {
        let _g = self.lock.lock();
        self.mark(None, 0.5);
        let names = normalize_keys(keys);
        let parsed: Vec<Key> = names.iter().map(|k| to_key(k)).collect::<anyhow::Result<_>>()?;
        let mut e = enigo()?;
        if parsed.len() == 1 {
            ok(e.key(parsed[0], Direction::Click))?;
        } else {
            let (mods, last) = parsed.split_at(parsed.len() - 1);
            for m in mods {
                ok(e.key(*m, Direction::Press))?;
            }
            std::thread::sleep(Duration::from_millis(20));
            let r = e.key(last[0], Direction::Click);
            std::thread::sleep(Duration::from_millis(20));
            for m in mods.iter().rev() {
                let _ = e.key(*m, Direction::Release);
            }
            ok(r)?;
        }
        self.mark(None, 0.3);
        Ok(())
    }

}

/// Paste a line through the clipboard, then put back what the clipboard held.
fn paste_line(e: &mut Enigo, line: &str) -> anyhow::Result<()> {
    let mut cb = arboard::Clipboard::new()?;
    let old = cb.get_text().ok();
    cb.set_text(line.to_string())?;
    std::thread::sleep(Duration::from_millis(30));
    let m = to_key(mod_key())?;
    ok(e.key(m, Direction::Press))?;
    let r = e.key(char_key('v'), Direction::Click);
    let _ = e.key(m, Direction::Release);
    ok(r)?;
    // The app reads the clipboard when it handles the paste; wait before restoring it.
    std::thread::sleep(Duration::from_millis(250));
    match old {
        Some(t) => {
            let _ = cb.set_text(t);
        }
        None => {
            let _ = cb.clear();
        }
    }
    Ok(())
}

/// Type one line of text. On Windows, as KEYEVENTF_UNICODE input: independent of the keyboard layout,
/// and any character works (enigo's own text path garbles characters on some layouts).
fn type_line(e: &mut Enigo, line: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let _ = e;
        type_unicode(line)
    }
    #[cfg(not(windows))]
    {
        ok(e.text(line))
    }
}

#[cfg(windows)]
pub fn type_unicode(text: &str) -> anyhow::Result<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY,
    };
    let key = |unit: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let chars: Vec<char> = text.chars().collect();
    // Small batches: some apps drop input that arrives all at once.
    // One character at a time, paced: apps such as Windows 11 Notepad garble faster injected input
    // (measured: 10 ms per character drops and repeats characters, 25 ms does not).
    for chunk in chars.chunks(1) {
        let mut inputs = Vec::with_capacity(chunk.len() * 4);
        for c in chunk {
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf).iter() {
                inputs.push(key(*unit, false));
                inputs.push(key(*unit, true));
            }
        }
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            anyhow::bail!("typing was blocked (another program may be capturing input)");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

pub fn mod_key() -> &'static str {
    if cfg!(target_os = "macos") { "command" } else { "ctrl" }
}

pub fn normalize_keys(keys: &[String]) -> Vec<String> {
    keys.iter()
        .flat_map(|k| {
            // Accept "ctrl+l" as well as ["ctrl", "l"].
            let k = k.trim();
            if k.len() > 1 && k.contains('+') && !k.ends_with('+') {
                k.split('+').map(|s| s.to_string()).collect::<Vec<_>>()
            } else {
                vec![k.to_string()]
            }
        })
        .map(|k| {
            let k = k.trim().to_lowercase().replace([' ', '_'], "");
            let k = match k.as_str() {
                "mod" | "primary" | "cmdorctrl" | "commandorcontrol" => mod_key().to_string(),
                "control" => "ctrl".into(),
                "cmd" | "meta" | "super" | "windows" | "start" if cfg!(target_os = "macos") => "command".into(),
                "cmd" | "meta" | "super" | "windows" | "start" | "command" => "win".into(),
                "option" | "opt" => "alt".into(),
                "return" => "enter".into(),
                "escape" => "esc".into(),
                "del" => "delete".into(),
                "pgup" => "pageup".into(),
                "pgdn" => "pagedown".into(),
                "arrowup" | "uparrow" => "up".into(),
                "arrowdown" | "downarrow" => "down".into(),
                "arrowleft" | "leftarrow" => "left".into(),
                "arrowright" | "rightarrow" => "right".into(),
                "plus" | "add" => "=".into(),
                "minus" | "subtract" => "-".into(),
                "spacebar" => "space".into(),
                other => other.to_string(),
            };
            k
        })
        .collect()
}

fn to_key(name: &str) -> anyhow::Result<Key> {
    Ok(match name {
        "ctrl" => Key::Control,
        "alt" => Key::Alt,
        "shift" => Key::Shift,
        "win" | "command" => Key::Meta,
        "enter" => Key::Return,
        "esc" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "capslock" => Key::CapsLock,
        "volumeup" => Key::VolumeUp,
        "volumedown" => Key::VolumeDown,
        "volumemute" | "mute" => Key::VolumeMute,
        "playpause" | "play" => Key::MediaPlayPause,
        "nexttrack" => Key::MediaNextTrack,
        "prevtrack" => Key::MediaPrevTrack,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        #[cfg(windows)]
        "printscreen" | "prtsc" => Key::PrintScr,
        #[cfg(windows)]
        "insert" => Key::Insert,
        other => {
            let mut chars = other.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => char_key(c),
                _ => anyhow::bail!("unknown key {other:?}"),
            }
        }
    })
}

/// A character key for a shortcut. On Windows, the key that types it on the current layout.
fn char_key(c: char) -> Key {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW;
        let mut buf = [0u16; 2];
        if c.encode_utf16(&mut buf).len() == 1 {
            let r = unsafe { VkKeyScanW(buf[0]) };
            if r != -1 {
                return Key::Other((r as u16 & 0xff) as u32);
            }
        }
    }
    Key::Unicode(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        let k = normalize_keys(&["Ctrl+Shift+T".into()]);
        assert_eq!(k, vec!["ctrl", "shift", "t"]);
        assert_eq!(normalize_keys(&["Return".into()]), vec!["enter"]);
        assert_eq!(normalize_keys(&["+".into()]), vec!["+"]);
        assert!(to_key("ctrl").is_ok());
        assert!(to_key("nosuchkey").is_err());
    }
}
