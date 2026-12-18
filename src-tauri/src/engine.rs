//! The app's brain: holds the settings and shared parts, and decides what each request becomes: an
//! instant command, a direct press of a named control, an answer to a pending review, a correction to
//! the running task, or a new task for the agent.

use crate::agent::{self, Agent, Control, Decision};
use crate::commands::{self, Recall, Step};
use crate::config::{self, Config};
use crate::input::Executor;
use crate::llm::{codex::Codex, Backend};
use crate::tools::ToolBox;
use crate::uia::Reader;
use crate::voice::Voice;
use parking_lot::{Mutex, RwLock};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const IDLE_RESET: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Serialize)]
pub struct HistoryItem {
    pub at: u64,
    pub request: String,
    pub answer: String,
    pub ok: bool,
    pub source: String,
}

pub struct Engine {
    pub app: AppHandle,
    pub cfg: RwLock<Config>,
    pub executor: Arc<Executor>,
    pub reader: Option<Reader>,
    pub control: Arc<Control>,
    pub agent: tokio::sync::Mutex<Agent>,
    pub codex: Arc<Codex>,
    pub recall: Mutex<Recall>,
    pub voice: Arc<Voice>,
    pub history: Mutex<Vec<HistoryItem>>,
    /// Context captured when the user summoned the bar, before it took the focus.
    pub summon: Mutex<Option<(Option<String>, Option<String>, Instant)>>,
    pub last_status: Mutex<String>,
    /// Every event shown in the bar, for the phone remote.
    pub events: tokio::sync::broadcast::Sender<Value>,
}

pub type Shared = Arc<Engine>;

impl Engine {
    pub fn new(app: AppHandle) -> Shared {
        let cfg = config::load();
        let executor = Arc::new(Executor::new(cfg.mouse_speed));
        executor.paste.store(cfg.type_by_paste, Ordering::SeqCst);
        let reader = if cfg!(windows) { Reader::start() } else { None };
        let voice = Voice::new(!cfg.voice_enabled, cfg.voice_mode == "push", cfg.mic_sensitivity);
        Arc::new(Engine {
            app,
            cfg: RwLock::new(cfg),
            executor,
            reader,
            control: Arc::new(Control::default()),
            agent: tokio::sync::Mutex::new(Agent::default()),
            codex: Arc::new(Codex::default()),
            recall: Mutex::new(Recall::default()),
            voice,
            history: Mutex::new(Vec::new()),
            summon: Mutex::new(None),
            last_status: Mutex::new(String::new()),
            events: tokio::sync::broadcast::channel(256).0,
        })
    }

    pub fn emit(&self, kind: &str, data: Value) {
        if kind == "status" {
            *self.last_status.lock() = data.as_str().unwrap_or("").to_string();
        }
        let ev = json!({"kind": kind, "data": data});
        if self.events.receiver_count() > 0 {
            let _ = self.events.send(ev.clone());
        }
        let _ = self.app.emit("agent", ev);
    }

    pub fn running(&self) -> bool {
        self.control.running.load(Ordering::SeqCst)
    }

    pub fn overlay(&self, mut cmd: Value) {
        let Some(win) = self.app.get_webview_window("overlay") else { return };
        let (Ok(pos), Ok(scale)) = (win.outer_position(), win.scale_factor()) else { return };
        let to_phys = if cfg!(target_os = "macos") { scale } else { 1.0 };
        let conv = |v: &Value, origin: i32| v.as_f64().map(|x| json!(((x * to_phys) - origin as f64) / scale));
        for (k, origin) in [("x", pos.x), ("x2", pos.x), ("y", pos.y), ("y2", pos.y)] {
            if let Some(v) = cmd.get(k).and_then(|v| conv(v, origin)) {
                cmd[k] = v;
            }
        }
        for k in ["w", "h"] {
            if let Some(v) = cmd.get(k).and_then(Value::as_f64) {
                cmd[k] = json!(v * to_phys / scale);
            }
        }
        let _ = win.emit_to("overlay", "overlay", cmd);
    }

    /// Cover the monitor the user works on with the overlay.
    pub fn place_overlay(&self) {
        let Some(win) = self.app.get_webview_window("overlay") else { return };
        if let Some((x, y, w, h)) = crate::screen::current_monitor_rect() {
            if cfg!(target_os = "macos") {
                let _ = win.set_position(tauri::LogicalPosition::new(x as f64, y as f64));
                let _ = win.set_size(tauri::LogicalSize::new(w as f64, h as f64));
            } else {
                let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
                let _ = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32));
            }
        }
    }

    pub fn stop(&self, why: &str) {
        if self.running() {
            log::info!("stop: {why}");
            self.control.stop();
            self.emit("status", json!(format!("Stopping ({why})")));
        }
    }

    fn remember(&self, request: &str, answer: &str, ok: bool, source: &str) {
        let mut h = self.history.lock();
        h.push(HistoryItem { at: crate::util::now_ms(), request: request.into(), answer: answer.into(), ok, source: source.into() });
        let n = h.len();
        if n > 100 {
            h.drain(..n - 100);
        }
        let _ = self.app.emit("history", h.clone());
    }

    fn reply(&self, request: &str, answer: &str, ok: bool, source: &str) {
        self.emit(if ok { "answer" } else { "error" }, json!(answer));
        self.remember(request, answer, ok, source);
        if ok && self.cfg.read().speak_replies && source == "voice" {
            let d = crate::voice::speak(answer);
            self.voice.suppress(d);
        }
    }
}

static YES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:yes|yeah|yep|yup|sure|ok(?:ay)?|allow(?: it)?|do it|go ahead|go for it|send it|confirm|approved?|fine)\b").unwrap());
static NO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:no|nope|nah|don'?t|do not|deny|cancel|stop|wait)\b[\s,.!-]*(?P<rest>.*)$").unwrap());
static STOP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:stop|cancel|abort|never ?mind|forget it|halt)(?: (?:it|that|now|please))?[.!]?$").unwrap());
/// When the last task ended: follow-ups within FOLLOW_UP need no wake word ("now search for …").
static LAST_TASK_END: Mutex<Option<Instant>> = Mutex::new(None);
const FOLLOW_UP: Duration = Duration::from_secs(120);

/// Sounds like a request rather than room talk: it has an action word ("No, I asked you to open Shorts").
fn looks_like_command(text: &str) -> bool {
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:open|search|find|go|play|close|click|type|scroll|show|start|launch|search|look|write|send|turn|switch|press|select|copy|paste|download|install|navigate|visit|check|stop|pause)\b").unwrap()
    });
    VERB.is_match(text.trim())
}

/// When the wake word was said on its own; the next sentence within WAKE_WINDOW counts as the request.
static WAKE_ARMED: Mutex<Option<Instant>> = Mutex::new(None);
const WAKE_WINDOW: Duration = Duration::from_secs(8);

static QUIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:quit|exit|close) (?:break[\s-]?point|the assistant)[.!]?$").unwrap());
static NEW_CHAT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:new (?:chat|conversation|task)|start over|forget (?:everything|that conversation))[.!]?$").unwrap());

/// Strip the wake word ("Breakpoint, open my downloads"); None when the sentence doesn't start with it.
/// Speech to text splits compound words ("break point", "break-point"), so a space or hyphen may
/// appear between any two letters.
fn strip_wake(text: &str, phrase: &str) -> Option<String> {
    let t = text.trim();
    let letters: Vec<String> = phrase.trim().chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| regex::escape(&c.to_string())).collect();
    if letters.is_empty() {
        return None;
    }
    let re = Regex::new(&format!(r"(?i)^(?:(?:hey|hi|hello|ok|okay)[\s,.!]+)?{}\b[\s,.!:]*", letters.join(r"[\s-]?"))).ok()?;
    let m = re.find(t)?;
    Some(t[m.end()..].trim().to_string())
}

/// Route a request. `source`: "voice", "typed" or "hotkey".
pub async fn submit(engine: Shared, text: String, source: &str) {
    let mut text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let cfg = engine.cfg.read().clone();
    if source == "voice" {
        let heard = text.clone();
        if cfg.wake_word && !engine.running() {
            match strip_wake(&text, &cfg.wake_phrase) {
                Some(rest) if !rest.is_empty() => text = rest,
                // Just the wake word, then a pause: speech to text often splits "Breakpoint … open Chrome"
                // into two sentences. Listen for the request that follows.
                Some(_) => {
                    *WAKE_ARMED.lock() = Some(Instant::now());
                    engine.emit("heard", json!("I'm listening…"));
                    return;
                }
                None if WAKE_ARMED.lock().take().is_some_and(|t| t.elapsed() < WAKE_WINDOW) => {}
                // A follow-up soon after a task ("now search for …"), if it sounds like a request: the
                // room's chatter shouldn't become tasks.
                None if looks_like_command(&text) && LAST_TASK_END.lock().is_some_and(|t| t.elapsed() < FOLLOW_UP) => {}
                None => {
                    if looks_like_command(&text) {
                        engine.emit("ignored", json!(cfg.wake_phrase));
                    }
                    return;
                }
            }
        } else if let Some(rest) = strip_wake(&text, &cfg.wake_phrase) {
            if !rest.is_empty() {
                text = rest;
            }
        }
        // Only what goes through: ignored talk mustn't keep the last answer up on the pill.
        engine.emit("heard", json!(heard));
    }
    if QUIT.is_match(&text) {
        engine.emit("answer", json!("Goodbye."));
        engine.app.exit(0);
        return;
    }
    if NEW_CHAT.is_match(&text) && !engine.running() {
        engine.agent.lock().await.reset();
        engine.emit("answer", json!("Started a new conversation."));
        return;
    }

    if engine.running() {
        if engine.control.awaiting() {
            if YES.is_match(&text) {
                engine.control.decide(Decision::Allow);
                return;
            }
            if let Some(c) = NO.captures(&text) {
                let rest = c.name("rest").map(|m| m.as_str().trim().to_string()).filter(|s| !s.is_empty());
                engine.control.decide(Decision::Deny(rest));
                return;
            }
            // Anything else while reviewing: a different instruction.
            engine.control.steer(&text);
            engine.control.decide(Decision::Deny(Some(text.clone())));
            return;
        }
        if STOP.is_match(&text) {
            engine.stop("asked to stop");
            return;
        }
        engine.control.steer(&text);
        engine.emit("steer", json!(text));
        return;
    }

    engine.emit("user", json!({"text": text, "source": source}));

    // 1. Phone calls: "call Mom", "dial 98765 43210".
    if let Some(who) = crate::phone::parse_call(&text) {
        if call(&engine, &text, &who, source).await {
            return;
        }
    }

    // 2. Everyday commands: no model.
    let can_open = |name: &str| crate::apps::resolve(name).is_ok();
    let cmd = engine.recall.lock().parse(&text, &can_open);
    if let Some(cmd) = cmd {
        restore_focus(&engine, source);
        let ex = engine.executor.clone();
        let steps = cmd.steps.clone();
        let r = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            for s in steps {
                match s {
                    Step::Press(k) => ex.press(&k)?,
                    Step::Type(t) => ex.type_text(&t)?,
                    Step::Scroll(n) => ex.scroll(n, None)?,
                    Step::Open(t) => {
                        crate::apps::open(&t)?;
                    }
                }
            }
            Ok(())
        })
        .await;
        match r {
            Ok(Ok(())) => engine.reply(&text, &cmd.done, true, source),
            Ok(Err(e)) => engine.reply(&text, &e.to_string(), false, source),
            Err(e) => engine.reply(&text, &e.to_string(), false, source),
        }
        return;
    }

    // 2. "click Save": press one named control directly.
    if cfg.use_ui_automation {
        if let Some(done) = press_named(&engine, &text, source).await {
            engine.reply(&text, &done, true, source);
            return;
        }
    }

    // 3. The agent.
    run_task(engine, text, source.to_string()).await;
}

/// Place a call through the user's phone after they approve it. False hands the request to the agent:
/// a name that isn't in Breakpoint's contacts may still be in Phone Link's.
async fn call(engine: &Shared, text: &str, who: &str, source: &str) -> bool {
    use crate::phone::{resolve, Callee, CALLER_APP};
    let (label, number) = match resolve(who, &crate::phone::contacts()) {
        Callee::Number(n) => (n.clone(), n),
        Callee::Contact(c) => (format!("{} ({})", c.name, c.number), c.number),
        Callee::Ambiguous(list) => {
            let names: Vec<String> = list.iter().map(|c| c.name.clone()).collect();
            engine.reply(text, &format!("Which one: {}? Say the full name.", names.join(", ")), false, source);
            return true;
        }
        Callee::Unknown(_) => return false,
    };
    // Ask first, like any action that reaches another person. "running" lets a spoken yes/no answer it.
    engine.control.running.store(true, Ordering::SeqCst);
    engine.emit("running", json!(true));
    let rx = engine.control.ask();
    engine.emit("confirm", json!({"text": format!("Call {label}"), "name": "phone_call"}));
    engine.emit("status", json!("Waiting for your OK"));
    let decision = rx.await.unwrap_or(Decision::Deny(None));
    engine.emit("confirm_done", json!(null));
    engine.control.running.store(false, Ordering::SeqCst);
    engine.emit("running", json!(false));
    match decision {
        Decision::Allow => match tokio::task::spawn_blocking(move || crate::phone::dial(&number)).await {
            Ok(Ok(())) => engine.reply(text, &format!("Calling {label} through {CALLER_APP}."), true, source),
            Ok(Err(e)) => engine.reply(text, &e.to_string(), false, source),
            Err(e) => engine.reply(text, &e.to_string(), false, source),
        },
        Decision::Deny(_) => engine.reply(text, "Okay, I won't call.", true, source),
    }
    true
}

async fn press_named(engine: &Shared, text: &str, source: &str) -> Option<String> {
    let (name, kind) = commands::control_request(text)?;
    let reader = engine.reader.clone()?;
    restore_focus(engine, source);
    let screen = crate::screen::current_monitor_rect().map(|(x, y, w, h)| (x, y, x + w, y + h))?;
    let els = tokio::task::spawn_blocking(move || reader.read(screen)).await.ok()?;
    let want = name.to_lowercase();
    let hits: Vec<(usize, &crate::uia::Element)> = els
        .iter()
        .enumerate()
        .filter(|(_, e)| e.enabled && e.name.to_lowercase() == want)
        .filter(|(_, e)| match kind.as_deref() {
            Some("menu") => matches!(e.role.as_str(), "menuitem" | "menu" | "button"),
            Some("tab") => e.role == "tab",
            Some("link") => e.role == "link",
            Some("button") => e.role == "button",
            Some("checkbox") => e.role == "checkbox",
            _ => !e.is_field(),
        })
        .collect();
    if hits.len() != 1 || crate::safety::risky_control(&hits[0].1.name) {
        return None; // none, several, or one that sends/pays/deletes: the model decides
    }
    let (i, el) = (hits[0].0, hits[0].1.clone());
    let reader = engine.reader.clone()?;
    let ex = engine.executor.clone();
    engine.overlay(json!({"op": "pulse", "x": el.center().0, "y": el.center().1}));
    let ok = tokio::task::spawn_blocking(move || match reader.press(i) {
        Ok(Some(_)) => true,
        _ => {
            let (x, y) = el.center();
            ex.click(x, y, "left", 1).is_ok()
        }
    })
    .await
    .ok()?;
    ok.then(|| format!("Pressed {}.", name))
}

/// Give the keyboard back to the app the user was in, after typing in the bar.
fn restore_focus(engine: &Shared, source: &str) {
    if source != "typed" {
        return;
    }
    if let Some(bar) = engine.app.get_webview_window("bar") {
        let _ = engine.app.emit_to("bar", "blur-input", ());
        #[cfg(windows)]
        {
            let _ = bar;
            crate::focus::restore();
        }
        #[cfg(not(windows))]
        {
            let _ = bar.hide();
            // macOS: hand focus back to the previous app (Linux has no app-level hide).
            #[cfg(target_os = "macos")]
            let _ = engine.app.hide();
            let b = bar.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                let _ = b.show();
            });
        }
    }
    std::thread::sleep(Duration::from_millis(120));
}

pub async fn run_task(engine: Shared, text: String, source: String) {
    if engine.control.running.swap(true, Ordering::SeqCst) {
        engine.control.steer(&text);
        return;
    }
    engine.emit("running", json!(true));
    engine.place_overlay();
    engine.overlay(json!({"op": "clear"}));
    restore_focus(&engine, &source);

    let cfg = engine.cfg.read().clone();
    let result = async {
        let backend = Backend::from_config(&cfg, &engine.codex)?;
        // The context: captured at summon (hotkey), else now.
        let (window, selection) = {
            let s = engine.summon.lock().take();
            match s {
                Some((w, sel, at)) if at.elapsed() < Duration::from_secs(120) => (w, sel),
                _ => (crate::context::active_window().filter(|a| a.pid != std::process::id() as u64).map(|a| crate::context::describe(&a)), None),
            }
        };
        let mut agent = engine.agent.lock().await;
        if agent.last_used.elapsed() > IDLE_RESET {
            agent.reset();
        }
        let ov_engine = engine.clone();
        let overlay: crate::tools::OverlayFn = Arc::new(move |cmd: Value| ov_engine.overlay(cmd));
        let mut tb = ToolBox {
            executor: engine.executor.clone(),
            reader: if cfg.use_ui_automation { engine.reader.clone() } else { None },
            overlay,
            max_width: cfg.screenshot_width(),
            grid: cfg.grid,
            last: None,
            elements: Vec::new(),
        };
        let settings = agent::Settings {
            provider: cfg.provider.clone(),
            price: crate::pricing::price(&cfg.provider, &cfg.effective_model()),
            max_steps: cfg.max_steps.clamp(1, 200),
            keep_screenshots: cfg.kept_screenshots(),
            settle: Duration::from_secs_f32(cfg.settle_seconds.clamp(0.3, 10.0)),
            confirm_all: cfg.confirm_all_actions,
            system: agent::system_prompt(&cfg.instructions, tb.reader.is_some()),
        };
        let em = engine.clone();
        let emit: agent::Emit = Arc::new(move |k: &str, v: Value| em.emit(k, v));
        agent
            .run(&text, agent::Context { window, selection }, backend, &mut tb, &settings, engine.control.clone(), emit)
            .await
    }
    .await;

    engine.control.running.store(false, Ordering::SeqCst);
    engine.emit("running", json!(false));
    *LAST_TASK_END.lock() = Some(Instant::now());
    match result {
        Ok(answer) => engine.reply(&text, &answer, answer != "Stopped.", &source),
        Err(e) => {
            log::warn!("task failed: {e:#}");
            let cfg_now = engine.cfg.read().clone();
            let mut msg = friendly(&format!("{e}"), &cfg_now);
            if format!("{e}").starts_with("404") {
                msg.push_str(&model_suggestions(&cfg_now).await);
            }
            engine.reply(&text, &msg, false, &source);
        }
    }
    let e2 = engine.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        if !e2.running() {
            e2.overlay(json!({"op": "fade"}));
        }
    });
}

/// The hotkey: stop a running task, else summon the bar and listen for the next sentence.
pub fn on_hotkey(engine: &Shared) {
    if engine.running() {
        engine.stop("hotkey");
        return;
    }
    #[cfg(windows)]
    crate::focus::remember();
    let window = crate::context::active_window()
        .filter(|a| a.pid != std::process::id() as u64)
        .map(|a| crate::context::describe(&a));
    let grab = engine.cfg.read().grab_selection;
    let ex = engine.executor.clone();
    let e2 = engine.clone();
    std::thread::spawn(move || {
        let selection = if grab { crate::context::grab_selection(&ex) } else { None };
        *e2.summon.lock() = Some((window, selection.clone(), Instant::now()));
        if let Some(s) = selection {
            e2.emit("selection", json!(crate::util::clip(&s, 200)));
        }
    });
    engine.voice.armed.store(true, Ordering::SeqCst);
    crate::show_bar(&engine.app, true);
    engine.emit("summoned", json!(null));
}

/// A short, plain message for an error shown in the bar. The full text goes to the log.
pub fn friendly(raw: &str, cfg: &Config) -> String {
    let provider = crate::providers::get(&cfg.provider).label;
    let lower = raw.to_lowercase();
    let status: Option<u16> = raw.split_whitespace().next().and_then(|w| w.parse().ok()).filter(|s| (100..600).contains(s));
    match status {
        Some(401 | 403) => format!("{provider} didn't accept the API key. Check it in Settings → Model."),
        Some(404) => format!("The model “{}” isn't available on {provider}.", cfg.effective_model()),
        Some(429) => format!("{provider}'s rate limit or quota was reached. Wait a minute, or check your plan."),
        Some(413) => "That was too much for the model at once. Start a new chat (＋) and try again.".into(),
        Some(500..=599) => format!("{provider} is busy or having trouble right now. Try again in a moment."),
        Some(400) if lower.contains("credit") || lower.contains("billing") || lower.contains("balance") => {
            format!("Your {provider} account is out of credit. Add credit or use another provider in Settings → Model.")
        }
        Some(400 | 402 | 422) => format!("{provider} couldn't process that request. Try again, or start a new chat (＋)."),
        _ if lower.contains("overloaded") => format!("{provider} is overloaded right now. Try again in a moment."),
        _ if lower.contains("error sending request") || lower.contains("dns") || lower.contains("connect") || lower.contains("timed out") => {
            "Couldn't reach the model service. Check your internet connection.".into()
        }
        // Our own messages are already written for people; keep them, but never a wall of text.
        _ => crate::util::clip(raw.trim(), 220),
    }
}

/// The speech-to-text service in use, for messages: "Groq", "OpenAI", "Speechify"…
fn stt_label(cfg: &Config) -> String {
    if speechify_wanted(cfg) {
        return "Speechify".into();
    }
    match stt_target(cfg) {
        Ok((base, _, _)) if base.contains("groq.com") => "Groq".into(),
        Ok((base, _, _)) if base.contains("openai.com") => "OpenAI".into(),
        _ => "The speech-to-text service".into(),
    }
}

/// A speech-to-text failure in plain words. It names the speech service, not the AI model.
pub fn friendly_stt(raw: &str, cfg: &Config) -> String {
    let svc = stt_label(cfg);
    let status: Option<u16> = raw.split_whitespace().next().and_then(|w| w.parse().ok()).filter(|s| (100..600).contains(s));
    let lower = raw.to_lowercase();
    match status {
        Some(401 | 403) => format!("{svc} didn't accept the key for speech. Check it in Settings → Voice."),
        Some(429) if lower.contains("per day") || lower.contains("rpd") || lower.contains("quota") => format!(
            "{svc}'s daily speech limit is used up, so voice is paused. Type instead, or pick another service in Settings → Voice."
        ),
        Some(429) => format!("{svc}'s speech limit was reached for now. Wait a minute, or type instead."),
        Some(500..=599) => format!("{svc} couldn't transcribe right now. Try again in a moment, or type instead."),
        Some(_) => format!("{svc} couldn't transcribe that. Try again, or type instead."),
        _ if lower.contains("error sending request") || lower.contains("dns") || lower.contains("connect") || lower.contains("timed out") => {
            format!("Couldn't reach {svc} for speech. Check your internet connection.")
        }
        _ => crate::util::clip(raw.trim(), 220),
    }
}

/// After "model not found": a few models the provider does offer, so the user can pick one.
async fn model_suggestions(cfg: &Config) -> String {
    match tokio::time::timeout(Duration::from_secs(8), crate::llm::list_models(cfg)).await {
        Ok(Ok(ids)) if !ids.is_empty() => {
            let mut picks: Vec<&String> = ids
                .iter()
                .filter(|m| {
                    let m = m.to_lowercase();
                    ["vision", "-vl", "vl-", "qwen3", "llama-4", "gpt-4", "gpt-5", "gemini", "claude", "pixtral", "llava", "scout", "maverick", "deepseek-flash"]
                        .iter()
                        .any(|k| m.contains(k))
                        && !["whisper", "tts", "guard", "embed"].iter().any(|k| m.contains(k))
                })
                .take(6)
                .collect();
            if picks.is_empty() {
                picks = ids.iter().take(6).collect();
            }
            format!(
                " Models this provider offers include: {}. Pick one (it must accept images) in Settings → Model.",
                picks.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            )
        }
        _ => " Pick another model in Settings → Model.".to_string(),
    }
}

/// The Whisper model to run on this computer, if speech to text should happen locally.
pub fn local_stt(cfg: &Config) -> anyhow::Result<Option<String>> {
    match cfg.stt_provider.as_str() {
        "local" => crate::stt_local::available(&cfg.stt_local_model)
            .map(Some)
            .ok_or_else(|| anyhow::anyhow!("Download a Whisper model in Settings → Voice to use voice on this computer.")),
        // Automatic: a fast online service when there is a key for one, otherwise Whisper on this computer.
        "auto" | "" if stt_target(cfg).is_ok() || crate::stt_speechify::key().is_some() => Ok(None),
        "auto" | "" => Ok(crate::stt_local::available(&cfg.stt_local_model)),
        _ => Ok(None),
    }
}

/// Speech to text: Whisper on this computer, or an OpenAI-compatible `/audio/transcriptions` endpoint.
pub async fn transcribe(engine: &Shared, wav: Vec<u8>) -> anyhow::Result<String> {
    let cfg = engine.cfg.read().clone();
    let text = transcribe_raw(&cfg, wav).await?;
    Ok(if cfg.stt_provider == "speechify" { text } else { apply_mappings(&text, &cfg.mappings()) })
}

/// Speechify applies spoken shortcuts itself; for other services, replace them here (whole words only).
fn apply_mappings(text: &str, mappings: &[(String, String)]) -> String {
    let mut out = text.to_string();
    for (phrase, value) in mappings {
        if let Ok(re) = regex::Regex::new(&format!(r"(?i)\b{}\b", regex::escape(phrase))) {
            out = re.replace_all(&out, regex::NoExpand(value)).to_string();
        }
    }
    out
}

fn speechify_wanted(cfg: &Config) -> bool {
    cfg.stt_provider == "speechify"
        || (matches!(cfg.stt_provider.as_str(), "auto" | "") && stt_target(cfg).is_err() && crate::stt_speechify::key().is_some())
}

async fn transcribe_raw(cfg: &Config, wav: Vec<u8>) -> anyhow::Result<String> {
    if speechify_wanted(cfg) {
        let mut dictionary = cfg.vocabulary();
        dictionary.insert(0, cfg.wake_phrase.clone());
        let started = std::time::Instant::now();
        let text = crate::stt_speechify::transcribe(
            &wav,
            crate::stt_speechify::Context { model: &cfg.stt_model, dictionary, mappings: cfg.mappings() },
        )
        .await?;
        log::info!("speechify: {:?} in {} ms", crate::util::clip(&text, 80), started.elapsed().as_millis());
        return Ok(text);
    }
    let vocab = cfg.vocabulary().join(", ");
    let hint = format!("{}, open, click, scroll, type.{}", cfg.wake_phrase, if vocab.is_empty() { String::new() } else { format!(" {vocab}.") });
    if let Some(model) = local_stt(cfg)? {
        let lang = cfg.stt_language.clone();
        let started = std::time::Instant::now();
        let text = tokio::task::spawn_blocking(move || crate::stt_local::transcribe(&model, &wav, &lang, &hint)).await??;
        log::info!("local whisper: {:?} in {} ms", crate::util::clip(&text, 80), started.elapsed().as_millis());
        return Ok(text);
    }
    let (base, key, model) = stt_target(cfg)?;
    let mut form = reqwest::multipart::Form::new()
        .part("file", reqwest::multipart::Part::bytes(wav).file_name("speech.wav").mime_str("audio/wav")?)
        .text("model", model)
        .text("response_format", "json")
        .text("prompt", hint);
    if !cfg.stt_language.trim().is_empty() {
        form = form.text("language", cfg.stt_language.trim().to_string());
    }
    let mut req = crate::llm::http().post(format!("{base}/audio/transcriptions")).multipart(form).timeout(Duration::from_secs(30));
    if let Some(k) = key {
        req = req.bearer_auth(k);
    }
    let v: Value = crate::llm::check(req.send().await?).await?.json().await?;
    Ok(v.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string())
}

/// Which speech-to-text service to use: (base URL, key, model).
pub fn stt_target(cfg: &Config) -> anyhow::Result<(String, Option<String>, String)> {
    let openai = || crate::secrets::key_for("openai");
    let groq = || crate::secrets::key_for("groq");
    let model = |default: &str| if cfg.stt_model.trim().is_empty() { default.to_string() } else { cfg.stt_model.trim().to_string() };
    let pick = match cfg.stt_provider.as_str() {
        "openai" => openai().map(|k| ("https://api.openai.com/v1".to_string(), Some(k), model("whisper-1"))),
        "groq" => groq().map(|k| ("https://api.groq.com/openai/v1".to_string(), Some(k), model("whisper-large-v3-turbo"))),
        "custom" => {
            let base = cfg.stt_base_url.trim().trim_end_matches('/').to_string();
            if base.is_empty() { None } else { Some((base, crate::secrets::get("stt"), model("whisper-1"))) }
        }
        _ => {
            if cfg.provider == "groq" {
                groq().map(|k| ("https://api.groq.com/openai/v1".to_string(), Some(k), model("whisper-large-v3-turbo")))
            } else {
                None
            }
            .or_else(|| groq().map(|k| ("https://api.groq.com/openai/v1".to_string(), Some(k), model("whisper-large-v3-turbo"))))
            .or_else(|| openai().map(|k| ("https://api.openai.com/v1".to_string(), Some(k), model("whisper-1"))))
        }
    };
    pick.ok_or_else(|| anyhow::anyhow!("Voice needs speech to text: add a Groq, OpenAI or Speechify key, or download a free Whisper model, in Settings → Voice."))
}

pub fn start_voice(engine: &Shared) {
    let e1 = engine.clone();
    let e2 = engine.clone();
    let e3 = engine.clone();
    engine.voice.start(
        Arc::new(move |level, speaking| {
            let _ = e1.app.emit("level", json!({"level": level, "speaking": speaking}));
        }),
        Arc::new(move |wav| {
            let e = e2.clone();
            tauri::async_runtime::spawn(async move {
                e.emit("transcribing", json!(true));
                let r = transcribe(&e, wav).await;
                e.emit("transcribing", json!(false));
                match r {
                    Ok(t) if is_noise(&t) => {}
                    Ok(t) => submit(e.clone(), t, "voice").await,
                    Err(err) => {
                        log::warn!("speech to text failed: {err:#}");
                        let cfg_now = e.cfg.read().clone();
                        e.emit("error", json!(friendly_stt(&err.to_string(), &cfg_now)));
                    }
                }
            });
        }),
        Arc::new(move |state| {
            e3.emit("voice", json!(state));
        }),
    );
}

/// Whisper hallucinates short stock phrases on silence and noise.
fn is_noise(t: &str) -> bool {
    let n: String = t.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let n = n.trim();
    n.is_empty()
        || n.len() < 2
        || matches!(n, "you" | "thank you" | "thanks for watching" | "thank you for watching" | "bye" | "uh" | "um" | "hmm" | "so")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake() {
        assert_eq!(strip_wake("Breakpoint, open my downloads", "Breakpoint").as_deref(), Some("open my downloads"));
        assert_eq!(strip_wake("hey break point scroll down", "Breakpoint").as_deref(), Some("scroll down"));
        assert_eq!(strip_wake("Break-point. Mute the volume", "Breakpoint").as_deref(), Some("Mute the volume"));
        assert!(strip_wake("open my downloads", "Breakpoint").is_none());
        assert!(strip_wake("breakpoints are set in the editor", "Breakpoint").is_none());
        assert_eq!(strip_wake("Hi, Breakpoint. Open Microsoft Edge.", "Breakpoint").as_deref(), Some("Open Microsoft Edge."));
        assert_eq!(strip_wake("hello breakpoint open edge", "Breakpoint").as_deref(), Some("open edge"));
        assert!(looks_like_command("Search on YouTube for Hindi songs."));
        assert!(!looks_like_command("Papa, what is it?"));
        assert_eq!(strip_wake("Dive, open it", "Dive").as_deref(), Some("open it"));
        assert!(strip_wake("diversity matters", "Dive").is_none());
    }

    #[test]
    fn answers() {
        assert!(YES.is_match("yes please"));
        assert!(NO.is_match("no, send it to Alex"));
        assert_eq!(&NO.captures("no, send it to Alex").unwrap()["rest"], "send it to Alex");
        assert!(STOP.is_match("stop"));
        assert!(!STOP.is_match("stop the music and open spotify"));
        assert!(is_noise("Thank you."));
        assert!(!is_noise("open chrome"));
    }

    #[test]
    fn friendly_errors() {
        let cfg = Config { provider: "anthropic".into(), ..Config::default() };
        let raw = "400 messages.3.content.0: Invalid `signature` in `thinking` block. The block is bound to a different conversation.";
        let f = friendly(raw, &cfg);
        assert!(!f.contains("signature") && f.contains("Anthropic"), "{f}");
        assert!(friendly("401 invalid x-api-key Check the API key in Settings.", &cfg).contains("API key"));
        assert!(friendly("529 Overloaded", &cfg).contains("busy"));
        assert_eq!(friendly("Add your Speechify key in Settings → Voice.", &cfg), "Add your Speechify key in Settings → Voice.");
        let groq = "429 Rate limit reached for model `whisper-large-v3-turbo` on requests per day (RPD): Limit 100, Used 100.";
        let s = friendly_stt(groq, &cfg);
        assert!(s.contains("daily speech limit") && !s.contains("Anthropic") && !s.contains("whisper"), "{s}");
    }

    #[test]
    fn maps_spoken_shortcuts() {
        let m = vec![("my email".to_string(), "sam@acme.com".to_string()), ("cal".to_string(), "$1 link".to_string())];
        assert_eq!(apply_mappings("Send My Email to Priya", &m), "Send sam@acme.com to Priya");
        assert_eq!(apply_mappings("open calendar", &m), "open calendar");
        assert_eq!(apply_mappings("cal please", &m), "$1 link please");
    }
}
