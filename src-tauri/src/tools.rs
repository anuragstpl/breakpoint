//! The tools the model can call, and `ToolBox`, which runs them on the real screen.

use crate::input::Executor;
use crate::llm::ToolSpec;
use crate::screen::{self, Shot};
use crate::uia::{self, Element, Reader};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A change this big (a menu, a dialog, a new page) is the screen reacting.
const BIG_CHANGE: f64 = 0.005;
/// After a big change, the screen has settled once it holds this long.
const QUIET: Duration = Duration::from_millis(150);
/// With no big change by now, the action changed little: look.
pub const NO_CHANGE: Duration = Duration::from_millis(350);
/// An app can take this long to show a window.
pub const APP_START: Duration = Duration::from_secs(3);

pub type OverlayFn = Arc<dyn Fn(Value) + Send + Sync>;

pub struct ToolResult {
    pub text: String,
    pub acted: bool,
    pub shot: Option<Shot>,
    pub ok: bool,
    pub slow: bool,
}

impl ToolResult {
    fn ok(text: impl Into<String>) -> Self {
        Self { text: text.into(), acted: false, shot: None, ok: true, slow: false }
    }
    fn acted(text: impl Into<String>) -> Self {
        Self { acted: true, ..Self::ok(text) }
    }
    pub fn fail(text: impl Into<String>) -> Self {
        Self { ok: false, ..Self::ok(text) }
    }
}

fn f(name: &str, description: &str, props: Value, required: &[&str]) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: description.into(),
        parameters: json!({"type": "object", "properties": props, "required": required}),
    }
}

pub fn schemas(with_elements: bool) -> Vec<ToolSpec> {
    let x = json!({"type": "number", "description": "x in screenshot pixels"});
    let y = json!({"type": "number", "description": "y in screenshot pixels"});
    let sensitive = json!({"type": "boolean", "description": "true if this sends, posts, buys, deletes, submits or is otherwise hard to undo; the user reviews it first"});
    let reason = json!({"type": "string", "description": "one short phrase: why"});
    let element = json!({"type": "integer", "description": "the control's number in the newest list"});
    let mut list = vec![
        f("click", "Left-click a point.", json!({"x": x, "y": y, "sensitive": sensitive, "reason": reason}), &["x", "y"]),
        f("double_click", "Double-click a point.", json!({"x": x, "y": y, "sensitive": sensitive}), &["x", "y"]),
        f("right_click", "Right-click a point.", json!({"x": x, "y": y}), &["x", "y"]),
        f("hover", "Move the pointer to a point without clicking, e.g. to open a hover menu.", json!({"x": x, "y": y}), &["x", "y"]),
        f("drag", "Drag with the left button from one point to another.", json!({"x": x, "y": y, "x2": x, "y2": y, "sensitive": sensitive}), &["x", "y", "x2", "y2"]),
        f("type_text", "Type text into the focused field, or into the listed field `element`. Newlines press Enter.",
          json!({"text": {"type": "string"}, "element": element, "sensitive": sensitive, "reason": reason}), &["text"]),
        f("press_keys", "Press a key or a shortcut, e.g. [\"enter\"], [\"ctrl\",\"l\"], [\"mod\",\"s\"] (mod = cmd on macOS, ctrl elsewhere).",
          json!({"keys": {"type": "array", "items": {"type": "string"}}, "sensitive": sensitive, "reason": reason}), &["keys"]),
        f("scroll", "Scroll at a point. Positive amount scrolls up, negative scrolls down (about 5 per page).",
          json!({"amount": {"type": "integer"}, "x": x, "y": y}), &["amount"]),
        f("open", "Open an app by its name (\"chrome\", \"word\"), a file or folder path, or a web URL. To open an app, give its name, never a URL: a URL opens in the default browser.",
          json!({"target": {"type": "string"}, "sensitive": sensitive}), &["target"]),
        f("phone_call", "Call someone through the user's phone (Phone Link on Windows, iPhone via FaceTime on macOS). `who` is a phone number, or a name from the user's Breakpoint contacts. The user approves every call first.",
          json!({"who": {"type": "string", "description": "a phone number such as +91 98765 43210, or a contact's name"}}), &["who"]),
        f("set_clipboard", "Put text on the clipboard, e.g. to paste a long text with mod+v.", json!({"text": {"type": "string"}}), &["text"]),
        f("wait", "Wait for the screen to update, e.g. a page load.", json!({"seconds": {"type": "number"}}), &["seconds"]),
        f("screenshot", "Look at the screen again without acting.", json!({}), &[]),
        f("point", "Show the user where something is with a pointer on screen, without clicking. Use it to teach.",
          json!({"x": x, "y": y, "label": {"type": "string"}}), &["x", "y"]),
        f("annotate", "Draw on the overlay: a circle or box around a region (x,y is its centre), an arrow from x,y to x2,y2, a freehand underline, or a text label.",
          json!({
              "shape": {"type": "string", "enum": ["circle", "box", "arrow", "underline", "text"]},
              "x": x, "y": y,
              "w": {"type": "number", "description": "width (circle, box, underline)"},
              "h": {"type": "number", "description": "height (circle, box)"},
              "x2": {"type": "number", "description": "arrow head x"},
              "y2": {"type": "number", "description": "arrow head y"},
              "text": {"type": "string"},
              "color": {"type": "string", "description": "CSS color, default the accent colour"}
          }), &["shape", "x", "y"]),
        f("say", "Show a short caption on screen for the user (and speak it when voice replies are on).", json!({"text": {"type": "string"}}), &["text"]),
        f("clear_annotations", "Remove everything drawn on the overlay.", json!({}), &[]),
        f("style_captions", "Change how on-screen captions look when the user asks, e.g. a yellow background or bigger text.",
          json!({
              "background": {"type": "string", "description": "CSS color, e.g. #ffd400 or 'navy'"},
              "color": {"type": "string", "description": "text CSS color"},
              "size": {"type": "number", "description": "font size in px, 12-48"}
          }), &[]),
    ];
    if with_elements {
        list.insert(
            0,
            f("press", "Press a control from the newest list by its number: a button, link, tab, menu item, checkbox or row. A field gets the keyboard focus.",
              json!({"element": element, "sensitive": sensitive, "reason": reason}), &["element"]),
        );
    }
    list
}

pub struct ToolBox {
    pub executor: Arc<Executor>,
    pub reader: Option<Reader>,
    pub overlay: OverlayFn,
    pub max_width: u32,
    pub grid: bool,
    pub last: Option<Shot>,
    pub elements: Vec<Element>,
}

impl ToolBox {
    pub fn look(&mut self) -> anyhow::Result<Shot> {
        let shot = screen::capture(self.max_width, self.grid)?;
        self.last = Some(shot.clone());
        Ok(shot)
    }

    /// Read the controls on `shot`; the list the model reads, or "" without one.
    pub fn observe(&mut self, shot: &Shot) -> String {
        self.elements.clear();
        let Some(reader) = &self.reader else { return String::new() };
        self.elements = reader.read(shot.screen_rect());
        uia::lines(&self.elements, shot)
    }

    pub fn element(&self, args: &Value) -> Option<(usize, &Element)> {
        let n = args.get("element").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim_start_matches('#').parse().ok())))?;
        if n >= 1 && (n as usize) <= self.elements.len() {
            Some((n as usize - 1, &self.elements[n as usize - 1]))
        } else {
            None
        }
    }

    /// Look once the screen has reacted: QUIET after it stops changing, or after `wait_for_change` with
    /// no big change at all, and never later than `longest`.
    pub fn settle(&mut self, longest: Duration, wait_for_change: Duration, stop: &dyn Fn() -> bool) -> anyhow::Result<Shot> {
        let start = Instant::now();
        let mut before = self.last.as_ref().map(|s| s.thumb.clone());
        let mut changed_at: Option<Instant> = None;
        loop {
            if stop() {
                break;
            }
            let thumb = match screen::thumbnail() {
                Ok(t) => t,
                Err(_) => break,
            };
            let now = Instant::now();
            if let Some(b) = &before {
                if screen::changed_share(b, &thumb) >= BIG_CHANGE {
                    changed_at = Some(now);
                }
            }
            before = Some(thumb);
            let settled = match changed_at {
                None => now - start >= wait_for_change,
                Some(t) => now - t >= QUIET,
            };
            if settled || now - start >= longest {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        self.look()
    }

    fn shot(&mut self) -> anyhow::Result<&Shot> {
        if self.last.is_none() {
            self.look()?;
        }
        Ok(self.last.as_ref().unwrap())
    }

    fn pt(&mut self, args: &Value, kx: &str, ky: &str) -> anyhow::Result<(i32, i32)> {
        let x = num(args, kx)?;
        let y = num(args, ky)?;
        Ok(self.shot()?.to_screen(x, y))
    }

    /// Point at where an action would land, so the user sees it while deciding.
    pub fn show_target(&mut self, args: &Value, label: &str) {
        let at = match self.element(args) {
            Some((_, e)) => Some(e.center()),
            None => self.pt(args, "x", "y").ok(),
        };
        if let Some((x, y)) = at {
            (self.overlay)(json!({"op": "point", "x": x, "y": y, "label": label, "review": true}));
        }
    }

    pub fn call(&mut self, name: &str, args: &Value) -> anyhow::Result<ToolResult> {
        let ov = self.overlay.clone();
        let ex = self.executor.clone();
        let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        Ok(match name {
            "click" | "double_click" | "right_click" => {
                let (x, y) = self.pt(args, "x", "y")?;
                ov(json!({"op": "pulse", "x": x, "y": y}));
                match name {
                    "click" => ex.click(x, y, "left", 1)?,
                    "double_click" => ex.click(x, y, "left", 2)?,
                    _ => ex.click(x, y, "right", 1)?,
                }
                ToolResult::acted(format!("{name} at ({}, {}).", num(args, "x")?, num(args, "y")?))
            }
            "hover" => {
                let (x, y) = self.pt(args, "x", "y")?;
                ex.move_to(x, y)?;
                ToolResult::acted("Moved the pointer.")
            }
            "press" => {
                let Some((i, el)) = self.element(args).map(|(i, e)| (i, e.clone())) else {
                    return Ok(ToolResult::fail(format!("There is no control #{} in the newest list.", args.get("element").unwrap_or(&Value::Null))));
                };
                let reader = self.reader.clone().ok_or_else(|| anyhow::anyhow!("no control list"))?;
                if reader.check(i).is_err() {
                    return Ok(ToolResult { acted: true, ..ToolResult::fail(format!("Not pressed: #{} changed since the list was made. Use the new list.", i + 1)) });
                }
                let (x, y) = el.center();
                ov(json!({"op": "pulse", "x": x, "y": y}));
                let how = if el.is_field() {
                    reader.focus(i).ok().map(|_| "focus".to_string())
                } else {
                    reader.press(i).ok().flatten()
                };
                let how = match how {
                    Some(h) => {
                        ov(json!({"op": "cursor", "x": x, "y": y}));
                        h
                    }
                    None => {
                        ex.click(x, y, "left", 1)?;
                        "click".into()
                    }
                };
                ToolResult::acted(format!("Pressed #{} {} ({how}).", i + 1, el.describe()))
            }
            "drag" => {
                let (x1, y1) = self.pt(args, "x", "y")?;
                let (x2, y2) = self.pt(args, "x2", "y2")?;
                ex.drag(x1, y1, x2, y2)?;
                ToolResult::acted("Dragged.")
            }
            "type_text" => {
                let text = s("text");
                if args.get("element").is_some() {
                    let Some((i, _)) = self.element(args) else {
                        return Ok(ToolResult::fail("There is no such field in the newest list."));
                    };
                    let reader = self.reader.clone().ok_or_else(|| anyhow::anyhow!("no control list"))?;
                    if reader.check(i).is_err() {
                        return Ok(ToolResult { acted: true, ..ToolResult::fail(format!("Not typed: #{} changed since the list was made. Use the new list.", i + 1)) });
                    }
                    if reader.focus(i).is_err() {
                        let (x, y) = self.elements[i].center();
                        ex.click(x, y, "left", 1)?;
                    }
                }
                ex.type_text(&text)?;
                ToolResult::acted(format!("Typed {} characters.", text.chars().count()))
            }
            "press_keys" => {
                let keys: Vec<String> = match args.get("keys") {
                    Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
                    Some(Value::String(s)) => vec![s.clone()],
                    _ => vec![],
                };
                if keys.is_empty() {
                    return Ok(ToolResult::fail("No keys given."));
                }
                ex.press(&keys)?;
                ToolResult::acted(format!("Pressed {}.", keys.join("+")))
            }
            "scroll" => {
                let amount = args.get("amount").and_then(Value::as_f64).unwrap_or(-5.0).round() as i32;
                let at = if args.get("x").is_some() && args.get("y").is_some() { Some(self.pt(args, "x", "y")?) } else { None };
                ex.scroll(amount, at)?;
                ToolResult::acted("Scrolled.")
            }
            "open" => {
                let what = crate::apps::open(&s("target"))?;
                // Say what came up: an app may reopen earlier documents rather than a blank one.
                let front = active_win_pos_rs::get_active_window()
                    .ok()
                    .map(|w| w.title)
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| format!(" The window in front is now \"{}\".", crate::util::clip(&t, 120)))
                    .unwrap_or_default();
                ToolResult { slow: true, ..ToolResult::acted(format!("Opened {what}.{front}")) }
            }
            "phone_call" => {
                use crate::phone::{resolve, Callee};
                let who = s("who");
                let (label, number) = match resolve(&who, &crate::phone::contacts()) {
                    Callee::Number(n) => (n.clone(), n),
                    Callee::Contact(c) => (format!("{} ({})", c.name, c.number), c.number),
                    Callee::Ambiguous(list) => {
                        let names: Vec<String> = list.iter().map(|c| format!("{} ({})", c.name, c.number)).collect();
                        return Ok(ToolResult::fail(format!("Several contacts match \"{who}\": {}. Ask the user which one.", names.join(", "))));
                    }
                    Callee::Unknown(_) => {
                        return Ok(ToolResult::fail(format!(
                            "\"{who}\" is not a phone number or one of Breakpoint's contacts. Open {} and look for the contact there (its Calls page has a contact search), or ask the user for the number.",
                            crate::phone::CALLER_APP
                        )));
                    }
                };
                crate::phone::dial(&number)?;
                ToolResult { slow: true, ..ToolResult::acted(format!("Started a call to {label} in {}. The phone rings the other person now; the user talks through the PC or the phone.", crate::phone::CALLER_APP)) }
            }
            "set_clipboard" => {
                arboard::Clipboard::new()?.set_text(s("text"))?;
                ToolResult::ok("Copied to the clipboard.")
            }
            "wait" => {
                let secs = args.get("seconds").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 10.0);
                std::thread::sleep(Duration::from_secs_f64(secs));
                ToolResult::acted("Waited.")
            }
            "screenshot" => {
                let shot = self.look()?;
                ToolResult { shot: Some(shot), ..ToolResult::ok("Here is the screen.") }
            }
            "point" => {
                let (x, y) = self.pt(args, "x", "y")?;
                ov(json!({"op": "point", "x": x, "y": y, "label": s("label")}));
                ToolResult::ok("Pointer shown.")
            }
            "annotate" => {
                let (x, y) = self.pt(args, "x", "y")?;
                let mut g = json!({"op": "annotate", "shape": s("shape"), "x": x, "y": y, "text": s("text"), "color": s("color")});
                let shot = self.shot()?.clone();
                if let Some(w) = args.get("w").and_then(Value::as_f64) {
                    g["w"] = json!(shot.len(w));
                }
                if let Some(h) = args.get("h").and_then(Value::as_f64) {
                    g["h"] = json!(shot.len(h));
                }
                if args.get("x2").is_some() && args.get("y2").is_some() {
                    let (x2, y2) = self.pt(args, "x2", "y2")?;
                    g["x2"] = json!(x2);
                    g["y2"] = json!(y2);
                }
                ov(g);
                ToolResult::ok("Drawn.")
            }
            "say" => {
                ov(json!({"op": "say", "text": s("text")}));
                ToolResult::ok("Shown.")
            }
            "clear_annotations" => {
                ov(json!({"op": "clear"}));
                ToolResult::ok("Cleared.")
            }
            "style_captions" => {
                ov(json!({"op": "style", "background": args.get("background"), "color": args.get("color"), "size": args.get("size")}));
                ToolResult::ok("Caption style updated.")
            }
            other => ToolResult::fail(format!("Unknown tool {other:?}.")),
        })
    }
}

fn num(args: &Value, k: &str) -> anyhow::Result<f64> {
    args.get(k)
        .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
        .ok_or_else(|| anyhow::anyhow!("missing number {k:?}"))
}
