//! The controls on screen, read through Windows UI Automation.
//!
//! Next to each screenshot the model gets a numbered list of the foreground window's buttons, fields,
//! links and so on (`#4 button "Send" @812,640`) and can press one by its number instead of guessing
//! pixels. One cross-process call (ElementFromHandleBuildCache with a subtree cache request) brings back
//! the whole tree with every property needed.
//!
//! Privacy: only the foreground window's own process is read, nothing of a password field, and only
//! controls inside the captured screen.
//!
//! COM objects stay on one worker thread; the rest of the app talks to it through a channel.

use serde::Serialize;
use std::sync::mpsc;

pub const MAX_ELEMENTS: usize = 150;

#[derive(Clone, Debug, Serialize)]
pub struct Element {
    pub role: String,
    pub name: String,
    pub enabled: bool,
    /// left, top, right, bottom in screen pixels
    pub rect: (i32, i32, i32, i32),
}

impl Element {
    pub fn center(&self) -> (i32, i32) {
        ((self.rect.0 + self.rect.2) / 2, (self.rect.1 + self.rect.3) / 2)
    }

    pub fn describe(&self) -> String {
        if self.name.is_empty() {
            self.role.clone()
        } else {
            format!("{} \"{}\"", self.role, self.name)
        }
    }

    pub fn is_field(&self) -> bool {
        matches!(self.role.as_str(), "field" | "combobox" | "document")
    }
}

/// The list as the model reads it, with centres in screenshot pixels.
pub fn lines(elements: &[Element], shot: &crate::screen::Shot) -> String {
    elements
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (cx, cy) = e.center();
            let (x, y) = shot.to_image(cx, cy);
            let off = if e.enabled { "" } else { " (disabled)" };
            format!("#{} {}{} @{},{}", i + 1, e.describe(), off, x, y)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

enum Req {
    Read((i32, i32, i32, i32), mpsc::Sender<Vec<Element>>),
    Check(usize, mpsc::Sender<anyhow::Result<()>>),
    Press(usize, mpsc::Sender<anyhow::Result<Option<String>>>),
    Focus(usize, mpsc::Sender<anyhow::Result<()>>),
}

#[derive(Clone)]
pub struct Reader {
    tx: mpsc::Sender<Req>,
}

impl Reader {
    /// None where UI Automation is not available.
    pub fn start() -> Option<Reader> {
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel::<Req>();
            let (ready_tx, ready_rx) = mpsc::channel::<bool>();
            std::thread::Builder::new()
                .name("uia".into())
                .spawn(move || win::worker(rx, ready_tx))
                .ok()?;
            if ready_rx.recv().unwrap_or(false) {
                return Some(Reader { tx });
            }
            None
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn read(&self, screen: (i32, i32, i32, i32)) -> Vec<Element> {
        let (tx, rx) = mpsc::channel();
        if self.tx.send(Req::Read(screen, tx)).is_err() {
            return vec![];
        }
        rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or_default()
    }

    /// Err when the element changed or vanished since the list was made.
    pub fn check(&self, index: usize) -> anyhow::Result<()> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Req::Check(index, tx))?;
        rx.recv_timeout(std::time::Duration::from_secs(3))?
    }

    /// Press through the element's own pattern; Ok(None) when it has none and must be clicked.
    pub fn press(&self, index: usize) -> anyhow::Result<Option<String>> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Req::Press(index, tx))?;
        rx.recv_timeout(std::time::Duration::from_secs(5))?
    }

    pub fn focus(&self, index: usize) -> anyhow::Result<()> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Req::Focus(index, tx))?;
        rx.recv_timeout(std::time::Duration::from_secs(3))?
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::Interface;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    const MAX_NODES: usize = 3000;
    const MAX_DEPTH: usize = 40;
    const MAX_TEXT: usize = 60;

    fn role(control_type: i32) -> Option<&'static str> {
        Some(match control_type {
            50000 | 50031 => "button",
            50004 => "field",
            50030 => "document",
            50005 => "link",
            50019 => "tab",
            50011 => "menuitem",
            50010 => "menu",
            50029 => "cell",
            50007 | 50024 => "row",
            50002 => "checkbox",
            50013 => "radio",
            50003 => "combobox",
            50015 | 50016 => "slider",
            50023 => "treeitem",
            _ => return None,
        })
    }

    fn text(s: &str) -> String {
        let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
        joined.chars().take(MAX_TEXT).collect()
    }

    struct Live {
        el: IUIAutomationElement,
        name: String,
        rect: (i32, i32, i32, i32),
    }

    pub fn worker(rx: mpsc::Receiver<Req>, ready: mpsc::Sender<bool>) {
        let automation: IUIAutomation = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            match CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
                Ok(a) => a,
                Err(e) => {
                    log::warn!("UI Automation unavailable: {e}");
                    let _ = ready.send(false);
                    return;
                }
            }
        };
        let _ = ready.send(true);
        let mut live: Vec<Live> = Vec::new();
        while let Ok(req) = rx.recv() {
            match req {
                Req::Read(screen, reply) => {
                    let (els, l) = read(&automation, screen).unwrap_or_else(|e| {
                        log::debug!("could not read the controls: {e}");
                        (vec![], vec![])
                    });
                    live = l;
                    let _ = reply.send(els);
                }
                Req::Check(i, reply) => {
                    let _ = reply.send(check(live.get(i)));
                }
                Req::Press(i, reply) => {
                    let r = match live.get(i) {
                        Some(l) => press(&l.el),
                        None => Err(anyhow::anyhow!("no such control")),
                    };
                    let _ = reply.send(r);
                }
                Req::Focus(i, reply) => {
                    let r = match live.get(i) {
                        Some(l) => unsafe { l.el.SetFocus().map_err(|e| anyhow::anyhow!("{e}")) },
                        None => Err(anyhow::anyhow!("no such control")),
                    };
                    let _ = reply.send(r);
                }
            }
        }
    }

    fn rect_of(r: RECT) -> (i32, i32, i32, i32) {
        (r.left, r.top, r.right, r.bottom)
    }

    fn read(a: &IUIAutomation, screen: (i32, i32, i32, i32)) -> anyhow::Result<(Vec<Element>, Vec<Live>)> {
        unsafe {
            let hwnd: HWND = GetForegroundWindow();
            if hwnd.0.is_null() {
                return Ok((vec![], vec![]));
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() {
                return Ok((vec![], vec![])); // our own bar
            }
            let req = a.CreateCacheRequest()?;
            for p in [
                UIA_BoundingRectanglePropertyId,
                UIA_ProcessIdPropertyId,
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_IsOffscreenPropertyId,
            ] {
                req.AddProperty(p)?;
            }
            req.SetTreeScope(TreeScope_Subtree)?;
            req.SetAutomationElementMode(AutomationElementMode_Full)?;
            req.SetTreeFilter(&a.ControlViewCondition()?)?;
            let root = a.ElementFromHandleBuildCache(hwnd, &req)?;

            let mut out = Vec::new();
            let mut live = Vec::new();
            let mut nodes = 0usize;
            let mut stack: Vec<(IUIAutomationElement, usize)> = vec![(root, 0)];
            while let Some((el, depth)) = stack.pop() {
                nodes += 1;
                if nodes > MAX_NODES || out.len() >= MAX_ELEMENTS {
                    break;
                }
                let password = el.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(false);
                if password {
                    continue; // nothing of a password field, nor inside one
                }
                let el_pid = el.CachedProcessId().unwrap_or(0) as u32;
                let ctype = el.CachedControlType().map(|c| c.0).unwrap_or(0);
                if el_pid == pid {
                    if let Some(role) = role(ctype) {
                        let name = el.CachedName().map(|b| text(&b.to_string())).unwrap_or_default();
                        let rect = el.CachedBoundingRectangle().map(rect_of).unwrap_or((0, 0, 0, 0));
                        let offscreen = el.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
                        let visible = rect.2 > rect.0 + 1
                            && rect.3 > rect.1 + 1
                            && rect.0 < screen.2
                            && rect.2 > screen.0
                            && rect.1 < screen.3
                            && rect.3 > screen.1;
                        let named = !name.is_empty() || matches!(role, "field" | "combobox" | "document");
                        if visible && !offscreen && named {
                            let enabled = el.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(true);
                            out.push(Element { role: role.into(), name: name.clone(), enabled, rect });
                            live.push(Live { el: el.clone(), name, rect });
                        }
                    }
                }
                if depth >= MAX_DEPTH {
                    continue;
                }
                if let Ok(children) = el.GetCachedChildren() {
                    let n = children.Length().unwrap_or(0);
                    // Reverse so the first child is read first: the list follows reading order.
                    for i in (0..n).rev() {
                        if let Ok(c) = children.GetElement(i) {
                            stack.push((c, depth + 1));
                        }
                    }
                }
            }
            Ok((out, live))
        }
    }

    fn check(l: Option<&Live>) -> anyhow::Result<()> {
        let l = l.ok_or_else(|| anyhow::anyhow!("no such control"))?;
        unsafe {
            let rect = rect_of(l.el.CurrentBoundingRectangle()?);
            let name = text(&l.el.CurrentName()?.to_string());
            let moved = (rect.0 - l.rect.0).abs() > 4 || (rect.1 - l.rect.1).abs() > 4;
            if name != l.name || moved {
                anyhow::bail!("stale");
            }
        }
        Ok(())
    }

    fn press(el: &IUIAutomationElement) -> anyhow::Result<Option<String>> {
        unsafe {
            if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                p.Invoke()?;
                return Ok(Some("invoke".into()));
            }
            if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                p.Toggle()?;
                return Ok(Some("toggle".into()));
            }
            if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                p.Select()?;
                return Ok(Some("select".into()));
            }
            if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) {
                p.Expand()?;
                return Ok(Some("expand".into()));
            }
            if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId) {
                if p.DoDefaultAction().is_ok() {
                    return Ok(Some("default action".into()));
                }
            }
            let _ = el.cast::<IUIAutomationElement>();
            Ok(None)
        }
    }
}
