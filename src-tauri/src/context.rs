//! What the user was looking at when they asked: the active window, and any text they had selected.

use crate::input::{mod_key, Executor};
use std::time::Duration;

pub struct Active {
    pub title: String,
    pub app: String,
    pub pid: u64,
}

pub fn active_window() -> Option<Active> {
    let w = active_win_pos_rs::get_active_window().ok()?;
    Some(Active { title: w.title, app: w.app_name, pid: w.process_id })
}

pub fn describe(a: &Active) -> String {
    match (a.app.is_empty(), a.title.is_empty()) {
        (false, false) => format!("{} — {}", a.app, a.title),
        (false, true) => a.app.clone(),
        _ => a.title.clone(),
    }
}

/// The selected text in the app in front, read by copying it and putting the clipboard back.
pub fn grab_selection(executor: &Executor) -> Option<String> {
    let active = active_window()?;
    if active.pid == std::process::id() as u64 {
        return None;
    }
    let mut cb = arboard::Clipboard::new().ok()?;
    let old = cb.get_text().ok();
    let marker = format!("breakpoint-{}", uuid::Uuid::new_v4().simple());
    cb.set_text(marker.clone()).ok()?;
    let _ = executor.press(&[mod_key().to_string(), "c".to_string()]);
    let mut selection = None;
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(40));
        if let Ok(t) = cb.get_text() {
            if t != marker {
                selection = Some(t);
                break;
            }
        }
    }
    match old {
        Some(t) => {
            let _ = cb.set_text(t);
        }
        None => {
            let _ = cb.clear();
        }
    }
    selection.filter(|s| !s.trim().is_empty())
}
