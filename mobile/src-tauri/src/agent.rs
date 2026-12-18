//! The assistant that works this phone. It sees the screen as a list of numbered controls (Android's
//! accessibility tree: text, cheap and exact, so any model works) and taps, types and scrolls through
//! Breakpoint's accessibility service. Everywhere, including iPhone, it can open links: calls, texts,
//! e-mail, maps, web pages and Shortcuts.
//!
//! Events go to the UI as `phone` events with the same kinds the desktop bar uses.

use crate::device::Device;
use crate::llm::{Backend, Event, Msg, ToolCall, ToolSpec};
use crate::pricing::{self, Tally};
use crate::store;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

#[derive(Default)]
pub struct Agent {
    pub running: AtomicBool,
    stop: AtomicBool,
    pending: Mutex<Option<oneshot::Sender<(bool, Option<String>)>>>,
}

/// Steps that act on the outside world: these wait for the user's OK.
static RISKY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(send|pay|buy|purchase|order|checkout|delete|remove|erase|post|publish|share|transfer|confirm|submit|book|subscribe|call|dial|uninstall|reset|sign out|log out|accept|place order)\b").unwrap()
});

fn emit(app: &AppHandle, kind: &str, data: Value) {
    let _ = app.emit("phone", json!({"kind": kind, "data": data}));
}

impl Agent {
    pub fn stop(&self) {
        if self.running.load(Ordering::SeqCst) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(tx) = self.pending.lock().take() {
                let _ = tx.send((false, Some("The user pressed Stop.".into())));
            }
        }
    }

    pub fn decide(&self, allow: bool, note: Option<String>) -> bool {
        match self.pending.lock().take() {
            Some(tx) => tx.send((allow, note)).is_ok(),
            None => false,
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    async fn ask(&self, app: &AppHandle, text: String) -> (bool, Option<String>) {
        let (tx, rx) = oneshot::channel();
        *self.pending.lock() = Some(tx);
        emit(app, "confirm", json!({"text": text}));
        let r = rx.await.unwrap_or((false, None));
        emit(app, "confirm_done", json!(r.0));
        r
    }
}

pub async fn run(app: AppHandle, agent: Arc<Agent>, request: String) {
    if agent.running.swap(true, Ordering::SeqCst) {
        emit(&app, "error", json!("Already working on something. Stop it first."));
        return;
    }
    agent.stop.store(false, Ordering::SeqCst);
    emit(&app, "user", json!({"text": request}));
    emit(&app, "running", json!(true));
    let r = work(&app, &agent, &request).await;
    match r {
        Ok(answer) => emit(&app, "answer", json!(answer)),
        Err(e) if agent.stopped() => emit(&app, "answer", json!(format!("Stopped. {}", short(&e.to_string())).trim())),
        Err(e) => emit(&app, "error", json!(short(&format!("{e:#}")))),
    }
    agent.running.store(false, Ordering::SeqCst);
    emit(&app, "running", json!(false));
}

fn short(e: &str) -> String {
    crate::util::clip(e.lines().next().unwrap_or(e), 400)
}

async fn work(app: &AppHandle, agent: &Agent, request: &str) -> anyhow::Result<String> {
    let s = store::settings();
    let backend = Backend::from_settings(&s)?;
    let price = pricing::price(&s.provider, &s.effective_model());
    let mut tally = Tally::new(&s.provider);
    let device = app.state::<Device>();
    let control = device.status()["control"].as_bool().unwrap_or(false);
    let tools = tools(control);
    let system = system_prompt(control, &s.instructions);

    let mut first = request.to_string();
    if control {
        if let Ok(screen) = read_screen(app).await {
            first.push_str("\n\nThe phone's screen now:\n");
            first.push_str(&screen);
        }
    }
    let mut msgs = vec![Msg::user_text(first)];

    for step in 1..=s.max_steps.max(3) {
        if agent.stopped() {
            anyhow::bail!("");
        }
        emit(app, "step", json!(step));
        emit(app, "status", json!(if step == 1 { "Thinking…" } else { "Working…" }));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let b = backend.clone();
        let (sys, m, t) = (system.clone(), msgs.clone(), tools.clone());
        let task = tokio::spawn(async move { b.stream(&sys, &m, &t, tx).await });
        let (mut text, mut calls, mut native) = (String::new(), Vec::<ToolCall>::new(), Vec::new());
        while let Some(ev) = rx.recv().await {
            match ev {
                Event::Text(t) => {
                    text.push_str(&t);
                    emit(app, "partial", json!(text));
                }
                Event::Call(c) => calls.push(c),
                Event::Native(v) => native.push(v),
                Event::Usage(u) => {
                    tally.add(&u, price);
                    emit(app, "usage", json!(tally));
                }
                Event::Done { .. } => {}
            }
            if agent.stopped() {
                task.abort();
                anyhow::bail!("");
            }
        }
        task.await??;
        msgs.push(Msg::Assistant { text: text.clone(), calls: calls.clone(), native });
        if calls.is_empty() {
            return Ok(if text.trim().is_empty() { "Done.".into() } else { text.trim().to_string() });
        }
        if !text.trim().is_empty() {
            emit(app, "assistant", json!(text.trim()));
        }
        for c in calls {
            if agent.stopped() {
                anyhow::bail!("");
            }
            let result = match crate::llm::parse_args(&c.arguments) {
                Ok(args) => act(app, agent, &s, &c.name, &args).await,
                Err(e) => format!("Couldn't read the arguments: {e}"),
            };
            msgs.push(Msg::Tool { id: c.id.clone(), text: result });
        }
    }
    Ok("I stopped after the most steps allowed for one request. Ask again to carry on.".into())
}

/// Run one tool call; the result is text for the model.
async fn act(app: &AppHandle, agent: &Agent, s: &store::Settings, name: &str, a: &Value) -> String {
    let str_arg = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let element = a.get("element").and_then(Value::as_i64);
    let label = |id: Option<i64>| id.and_then(|i| LAST.lock().iter().find(|e| e.0 == i).map(|e| e.1.clone())).unwrap_or_default();

    // What the user sees for this step, and whether it waits for their OK.
    let (shown, risky) = match name {
        "open_link" => {
            let url = str_arg("url");
            (describe_link(&url), false)
        }
        "tap" | "long_press" => {
            let l = label(element);
            let what = if l.is_empty() { "the screen".to_string() } else { format!("“{}”", crate::util::clip(&l, 60)) };
            (format!("{} {what}", if name == "tap" { "Tap" } else { "Long-press" }), RISKY.is_match(&l))
        }
        "type_text" => (format!("Type “{}”", crate::util::clip(&str_arg("text"), 60)), a.get("submit").and_then(Value::as_bool).unwrap_or(false)),
        "scroll" => (format!("Scroll {}", str_arg("direction")), false),
        "press" => (format!("Press {}", str_arg("key").replace('_', " ")), false),
        "open_app" => (format!("Open {}", str_arg("name")), false),
        "read_screen" => ("Look at the screen".into(), false),
        "wait" => ("Wait".into(), false),
        other => (other.to_string(), false),
    };
    let quiet = matches!(name, "read_screen" | "wait");
    if !quiet {
        emit(app, "tool", json!({"name": name, "text": shown}));
    }
    if !quiet && (risky || s.review_all) {
        let (ok, note) = agent.ask(app, format!("{shown}?")).await;
        if !ok {
            return match note {
                Some(n) => format!("The user said no: {n}"),
                None => "The user said no. Don't do it; ask what they want instead, or finish.".into(),
            };
        }
    }

    let r: anyhow::Result<String> = async {
        match name {
            "open_link" => {
                let url = str_arg("url");
                check_link(&url)?;
                app.opener().open_url(url.clone(), None::<&str>).map_err(|e| anyhow::anyhow!("Couldn't open it: {e}"))?;
                Ok(format!("Opened {url}."))
            }
            "read_screen" => Ok(String::new()),
            "wait" => {
                let secs = a.get("seconds").and_then(Value::as_f64).unwrap_or(2.0).clamp(0.5, 10.0);
                tokio::time::sleep(Duration::from_secs_f64(secs)).await;
                Ok(format!("Waited {secs} s."))
            }
            "tap" | "long_press" | "type_text" | "scroll" | "press" | "open_app" => {
                let mut payload = a.clone();
                payload["kind"] = json!(name);
                device(app, "act", payload).await.map(|v| v["message"].as_str().unwrap_or("Done.").to_string())
            }
            _ => anyhow::bail!("There is no tool called {name}."),
        }
    }
    .await;
    let mut out = match r {
        Ok(t) => t,
        Err(e) => return format!("Failed: {e}"),
    };
    // Show the model what changed.
    if app.state::<Device>().status()["control"].as_bool().unwrap_or(false) {
        let settle = match name {
            "open_app" | "open_link" => 1500,
            "read_screen" | "wait" => 0,
            _ => 700,
        };
        tokio::time::sleep(Duration::from_millis(settle)).await;
        match read_screen(app).await {
            Ok(screen) => {
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                out.push_str("The screen now:\n");
                out.push_str(&screen);
            }
            Err(e) if name == "read_screen" => out = format!("Couldn't read the screen: {e}"),
            Err(_) => {}
        }
    } else if name == "read_screen" {
        out = "Can't read the screen: Breakpoint's accessibility service is off.".into();
    }
    out
}

async fn device(app: &AppHandle, method: &str, payload: Value) -> anyhow::Result<Value> {
    let app = app.clone();
    let method = method.to_string();
    tokio::task::spawn_blocking(move || app.state::<Device>().call(&method, payload)).await?
}

/// The labels of the elements from the last screen read, to say what a tap will hit.
static LAST: Mutex<Vec<(i64, String)>> = Mutex::new(Vec::new());

async fn read_screen(app: &AppHandle) -> anyhow::Result<String> {
    let v = device(app, "screen", json!({})).await?;
    let (text, labels) = format_screen(&v);
    *LAST.lock() = labels;
    Ok(text)
}

/// The accessibility tree as numbered lines the model can point at.
fn format_screen(v: &Value) -> (String, Vec<(i64, String)>) {
    let mut out = format!(
        "App: {}  Screen {}×{}\n",
        v["app"].as_str().unwrap_or("?"),
        v["w"].as_i64().unwrap_or(0),
        v["h"].as_i64().unwrap_or(0)
    );
    let mut labels = Vec::new();
    for e in v["elements"].as_array().into_iter().flatten().take(180) {
        let id = e["id"].as_i64().unwrap_or(-1);
        let s = |k: &str| e[k].as_str().unwrap_or("").trim().to_string();
        let (text, desc, hint) = (s("text"), s("desc"), s("hint"));
        let label = [text.as_str(), desc.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
        let mut flags = Vec::new();
        for (k, f) in [("click", "tap"), ("edit", "edit"), ("scroll", "scroll"), ("focus", "focused"), ("selected", "selected")] {
            if e[k].as_bool() == Some(true) {
                flags.push(f.to_string());
            }
        }
        if let Some(c) = e["check"].as_bool() {
            flags.push(if c { "on".into() } else { "off".into() });
        }
        let mut line = format!("[{id}] {}", e["cls"].as_str().unwrap_or("View"));
        if !label.is_empty() {
            line.push_str(&format!(" \"{}\"", crate::util::clip(&label, 120)));
        }
        if !hint.is_empty() && hint != text {
            line.push_str(&format!(" hint \"{}\"", crate::util::clip(&hint, 60)));
        }
        if !flags.is_empty() {
            line.push_str(&format!(" ({})", flags.join(", ")));
        }
        out.push_str(&line);
        out.push('\n');
        labels.push((id, if label.is_empty() { hint } else { label }));
    }
    if labels.is_empty() {
        out.push_str("(Nothing readable on screen. The app may draw its own controls: try scrolling, pressing back or opening the app again.)\n");
    }
    (out, labels)
}

fn describe_link(url: &str) -> String {
    let lower = url.to_lowercase();
    let rest = |p: &str| url[p.len()..].split('?').next().unwrap_or("").to_string();
    if lower.starts_with("tel:") {
        format!("Call {}", rest("tel:"))
    } else if lower.starts_with("sms:") || lower.starts_with("smsto:") {
        format!("Write a text to {}", rest(if lower.starts_with("sms:") { "sms:" } else { "smsto:" }))
    } else if lower.starts_with("mailto:") {
        format!("Write an e-mail to {}", rest("mailto:"))
    } else if lower.starts_with("shortcuts:") {
        "Run a Shortcut".into()
    } else if lower.starts_with("geo:") || lower.contains("maps.") {
        "Open the map".into()
    } else {
        format!("Open {}", crate::util::clip(url, 80))
    }
}

/// Links the assistant may open. No `file:`, `content:`, `intent:` or `javascript:`.
fn check_link(url: &str) -> anyhow::Result<()> {
    let scheme = url.split(':').next().unwrap_or("").to_lowercase();
    let ok = matches!(
        scheme.as_str(),
        "https" | "http" | "tel" | "sms" | "smsto" | "mailto" | "geo" | "maps" | "comgooglemaps" | "shortcuts" | "whatsapp" | "tg" | "spotify" | "youtube" | "vnd.youtube" | "market" | "itms-apps" | "facetime" | "facetime-audio" | "upi"
    );
    if ok {
        Ok(())
    } else {
        anyhow::bail!("Breakpoint doesn't open {scheme}: links.")
    }
}

fn spec(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec { name: name.into(), description: description.into(), parameters }
}

fn tools(control: bool) -> Vec<ToolSpec> {
    let ios = cfg!(target_os = "ios");
    let mut t = vec![spec(
        "open_link",
        &format!(
            "Open a link on the phone. tel:+15551234567 opens the dialer with the number{}; sms:+15551234567?body=Hello writes a text; \
             mailto:a@b.com?subject=Hi&body=… writes an e-mail; https://… opens a web page; geo:0,0?q=coffee+near+me opens maps; \
             https://wa.me/15551234567?text=Hi opens WhatsApp; https://www.youtube.com/results?search_query=… searches YouTube.{}",
            if ios { " and asks the user to call" } else { "" },
            if ios { " shortcuts://run-shortcut?name=NAME&input=text&text=… runs one of the user's Shortcuts." } else { "" }
        ),
        json!({"type": "object", "properties": {"url": {"type": "string"}}, "required": ["url"]}),
    )];
    if control {
        let el = json!({"type": "integer", "description": "The [number] of an element from the screen list."});
        t.extend([
            spec("read_screen", "Read the screen again: the app in front and its controls, numbered.", json!({"type": "object", "properties": {}})),
            spec(
                "tap",
                "Tap an element by its number, or a point in screen pixels when the element isn't listed.",
                json!({"type": "object", "properties": {"element": el, "x": {"type": "number"}, "y": {"type": "number"}}}),
            ),
            spec("long_press", "Press and hold an element.", json!({"type": "object", "properties": {"element": el}, "required": ["element"]})),
            spec(
                "type_text",
                "Put text into a text field (the given element, or the focused field). It replaces what's there. submit: press the keyboard's enter/search/send key after.",
                json!({"type": "object", "properties": {"text": {"type": "string"}, "element": el, "submit": {"type": "boolean"}}, "required": ["text"]}),
            ),
            spec(
                "scroll",
                "Scroll the screen or a scrollable element. down shows what's below.",
                json!({"type": "object", "properties": {"direction": {"type": "string", "enum": ["up", "down", "left", "right"]}, "element": el}, "required": ["direction"]}),
            ),
            spec(
                "press",
                "Press a system button.",
                json!({"type": "object", "properties": {"key": {"type": "string", "enum": ["back", "home", "recents", "notifications", "quick_settings"]}}, "required": ["key"]}),
            ),
            spec("open_app", "Open an installed app by name.", json!({"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]})),
            spec("wait", "Wait for something to load.", json!({"type": "object", "properties": {"seconds": {"type": "number"}}})),
        ]);
    }
    t
}

fn system_prompt(control: bool, extra: &str) -> String {
    let os = if cfg!(target_os = "ios") { "an iPhone" } else if cfg!(target_os = "android") { "an Android phone" } else { "a phone" };
    let mut p = format!(
        "You are Breakpoint, an assistant that gets things done on the user's phone ({os}). Today is {}.\n\
         Do what the user asks with the tools, step by step, then answer in one or two short sentences saying what you did. \
         Answer questions you can answer yourself directly, without tools. Keep the user's words: don't rewrite messages they dictate.\n",
        today()
    );
    if control {
        p.push_str(
            "You see the screen as a numbered list of controls; act on them by number. After each action you get the new screen. \
             Open apps with open_app rather than hunting on the home screen. If a list is long, scroll. If a step didn't work, look \
             at the new screen and try another way; don't repeat the same action more than twice. Never type passwords, card \
             numbers or one-time codes: ask the user to do that part. Sending, paying, deleting and calling ask the user first.\n",
        );
    } else if cfg!(target_os = "android") {
        p.push_str(
            "You can't see or tap the screen right now: the user hasn't turned on Breakpoint in Settings → Accessibility. You can \
             still open links (calls, texts, e-mail, maps, web pages, WhatsApp). If the task needs taps, say how to turn it on.\n",
        );
    } else {
        p.push_str(
            "iPhone apps can't control other apps, so work through links: calls, texts, e-mail, maps, web pages, WhatsApp, and \
             the user's Shortcuts (shortcuts://run-shortcut?name=…) for anything else. If a task can't be done with a link, say \
             so briefly and suggest a Shortcut.\n",
        );
    }
    if !extra.trim().is_empty() {
        p.push_str("\nThe user's own instructions:\n");
        p.push_str(extra.trim());
        p.push('\n');
    }
    p
}

fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_screen() {
        let v = json!({"app": "com.whatsapp", "w": 1080, "h": 2400, "elements": [
            {"id": 1, "cls": "Button", "desc": "Send", "click": true},
            {"id": 2, "cls": "EditText", "text": "", "hint": "Message", "edit": true, "focus": true},
        ]});
        let (text, labels) = format_screen(&v);
        assert!(text.contains("[1] Button \"Send\" (tap)"));
        assert!(text.contains("[2] EditText hint \"Message\" (edit, focused)"));
        assert_eq!(labels[0].1, "Send");
        assert!(RISKY.is_match("Send"));
        assert!(!RISKY.is_match("Settings"));
    }

    #[test]
    fn links() {
        assert!(check_link("tel:+911234").is_ok());
        assert!(check_link("intent://x#Intent;end").is_err());
        assert!(check_link("javascript:alert(1)").is_err());
        assert_eq!(describe_link("tel:+91 98765"), "Call +91 98765");
        assert_eq!(today().len(), 10);
    }
}
