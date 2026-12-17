//! Windows only: give the keyboard back to the app the user was in, bring a newly launched app to the
//! front, and keep Breakpoint's own windows out of screenshots so the model never sees them.
//!
//! Windows' foreground lock stops a background process from raising windows, so a launched app would
//! open behind the one in front and the next keystrokes would go to the wrong app. `bring_to_front`
//! attaches to the foreground thread's input (and, if that is not enough, taps a key) to be allowed.

#![cfg(windows)]

use std::collections::HashSet;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow,
    SetWindowDisplayAffinity, ShowWindow, GWL_EXSTYLE, GW_OWNER, SW_RESTORE, WINDOW_DISPLAY_AFFINITY, WS_EX_TOOLWINDOW,
};

static PREVIOUS: AtomicIsize = AtomicIsize::new(0);

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut _)
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

/// Note the window in front, unless it is one of ours.
pub fn remember() {
    let h = unsafe { GetForegroundWindow() };
    if !h.0.is_null() && pid_of(h) != std::process::id() {
        PREVIOUS.store(h.0 as isize, Ordering::SeqCst);
    }
}

pub fn restore() {
    let raw = PREVIOUS.load(Ordering::SeqCst);
    if raw != 0 && unsafe { IsWindow(hwnd(raw)).as_bool() } {
        bring_to_front(raw);
    }
}

/// WDA_EXCLUDEFROMCAPTURE: the window shows on the monitor but not in screen captures.
pub fn exclude_from_capture(raw_hwnd: isize, exclude: bool) {
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd(raw_hwnd), WINDOW_DISPLAY_AFFINITY(if exclude { 0x11 } else { 0 }));
    }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn bring_to_front(raw: isize) {
    let target = hwnd(raw);
    unsafe {
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
        if GetForegroundWindow() != target {
            // A key tap counts as user input from this process, which lifts the foreground lock.
            keybd_event(VK_MENU.0 as u8, 0, Default::default(), 0);
            keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
            let _ = SetForegroundWindow(target);
        }
    }
}

/// Visible, titled, top-level app windows that are not ours.
pub fn app_windows() -> Vec<(isize, String)> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let out = &mut *(lp.0 as *mut Vec<(isize, String)>);
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
            return true.into();
        }
        if GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false) {
            return true.into();
        }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return true.into();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return true.into();
        }
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf);
        out.push((h.0 as isize, String::from_utf16_lossy(&buf[..n.max(0) as usize])));
        true.into()
    }
    let mut out: Vec<(isize, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// After launching an app: wait for its window and bring it to the front. A new window wins; failing
/// that (an app that opens a tab in its running window), a window whose title names the app.
pub fn focus_launched(before: &HashSet<isize>, hint: &str, timeout: Duration) -> bool {
    let start = Instant::now();
    let hint = hint.to_lowercase();
    let words: Vec<&str> = hint.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 3).collect();
    while start.elapsed() < timeout {
        std::thread::sleep(Duration::from_millis(100));
        let windows = app_windows();
        if let Some((h, _)) = windows.iter().find(|(h, _)| !before.contains(h)) {
            std::thread::sleep(Duration::from_millis(150)); // let it finish appearing
            bring_to_front(*h);
            return true;
        }
        if start.elapsed() > timeout / 2 && !words.is_empty() {
            if let Some((h, _)) = windows.iter().find(|(_, t)| {
                let t = t.to_lowercase();
                words.iter().any(|w| t.contains(w))
            }) {
                if foreground() != *h {
                    bring_to_front(*h);
                }
                return true;
            }
        }
    }
    false
}
