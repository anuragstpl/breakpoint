//! Watches the keyboard and mouse while a task runs: Esc twice stops it, the user's own mouse or keys
//! pause it until they are done, and slamming the cursor into a screen corner is an emergency stop.

use crate::input::Executor;
use device_query::{DeviceQuery, DeviceState, Keycode};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Hooks {
    pub running: Box<dyn Fn() -> bool + Send>,
    pub interrupt_enabled: Box<dyn Fn() -> bool + Send>,
    pub corner_enabled: Box<dyn Fn() -> bool + Send>,
    pub on_stop: Box<dyn Fn(&str) + Send>,
    pub on_takeover: Box<dyn Fn() + Send>,
}

const POLL: Duration = Duration::from_millis(30);
const DOUBLE_ESC: Duration = Duration::from_millis(650);
const USER_MOVE: i32 = 40;
const CORNER: i32 = 3;

pub fn start(executor: Arc<Executor>, hooks: Hooks) {
    std::thread::Builder::new()
        .name("monitor".into())
        .spawn(move || {
            let state = DeviceState::new();
            let mut prev_keys: Vec<Keycode> = Vec::new();
            let mut last_esc: Option<Instant> = None;
            let mut prev_mouse = state.get_mouse().coords;
            let mut screen: Option<(i32, i32, i32, i32)> = None;
            let mut screen_at = Instant::now() - Duration::from_secs(10);
            loop {
                std::thread::sleep(POLL);
                let running = (hooks.running)();
                let keys = state.get_keys();
                let mouse = state.get_mouse().coords;
                let new_keys: Vec<&Keycode> = keys.iter().filter(|k| !prev_keys.contains(k)).collect();

                if running {
                    if new_keys.contains(&&Keycode::Escape) {
                        if last_esc.map(|t| t.elapsed() < DOUBLE_ESC).unwrap_or(false) {
                            (hooks.on_stop)("Esc twice");
                            last_esc = None;
                        } else {
                            last_esc = Some(Instant::now());
                        }
                    }
                    let busy = executor.busy();
                    if !busy && (hooks.interrupt_enabled)() {
                        let moved = (mouse.0 - prev_mouse.0).abs() + (mouse.1 - prev_mouse.1).abs() > 3;
                        let far = executor
                            .last_pos()
                            .map(|(x, y)| (mouse.0 - x).abs() > USER_MOVE || (mouse.1 - y).abs() > USER_MOVE)
                            .unwrap_or(true);
                        let typed = new_keys.iter().any(|k| **k != Keycode::Escape);
                        if (moved && far) || typed {
                            (hooks.on_takeover)();
                        }
                    }
                    if !busy && (hooks.corner_enabled)() {
                        if screen_at.elapsed() > Duration::from_secs(2) {
                            screen = crate::screen::current_monitor_rect();
                            screen_at = Instant::now();
                        }
                        if let Some((l, t, w, h)) = screen {
                            let (x, y) = mouse;
                            let near_x = x <= l + CORNER || x >= l + w - 1 - CORNER;
                            let near_y = y <= t + CORNER || y >= t + h - 1 - CORNER;
                            if near_x && near_y {
                                (hooks.on_stop)("cursor in a screen corner");
                            }
                        }
                    }
                } else {
                    last_esc = None;
                }
                prev_keys = keys;
                prev_mouse = mouse;
            }
        })
        .expect("monitor thread");
}
