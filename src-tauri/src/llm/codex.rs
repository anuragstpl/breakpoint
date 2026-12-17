//! A ChatGPT plan through a warm `codex app-server` (JSON-RPC over stdio). The server starts once; each
//! step is one turn on a thread that already holds the conversation, so only the newest messages and
//! screenshot are sent. Codex's own tools, MCP servers, plugins and skills are switched off: a screen
//! planner needs none of them, and they double the prompt.

use super::reply::{self, ReplyStream};
use super::{Event, Msg, Part, ToolSpec, Tx};
use parking_lot::Mutex as SyncMutex;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{mpsc, Mutex};

const STARTUP: Duration = Duration::from_secs(60);
const TURN: Duration = Duration::from_secs(150);
const INTERRUPT: Duration = Duration::from_secs(10);

const LEAN_FEATURES: [&str; 21] = [
    "apps", "plugins", "remote_plugin", "plugin_sharing", "skill_search", "skill_mcp_dependency_install", "hooks",
    "shell_tool", "unified_exec", "shell_snapshot", "multi_agent", "computer_use", "browser_use", "browser_use_external",
    "in_app_browser", "image_generation", "view_image", "goals", "sleep_tool", "tool_suggest", "memories",
];

struct Server {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::UnboundedReceiver<Option<Value>>,
    next_id: u64,
}

impl Server {
    async fn start() -> anyhow::Result<Server> {
        let exe = which::which("codex").map_err(|_| anyhow::anyhow!("Codex CLI is not installed: npm i -g @openai/codex, then codex login"))?;
        let flags = {
            let exe = exe.clone();
            tokio::task::spawn_blocking(move || lean_flags(&exe)).await.unwrap_or_default()
        };
        let mut cmd = tokio::process::Command::new(&exe);
        cmd.arg("app-server")
            .args(&flags)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        crate::util::no_window_tokio(&mut cmd);
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send(Some(v)).is_err() {
                        return;
                    }
                }
            }
            let _ = tx.send(None);
        });
        let mut s = Server { child, stdin, rx, next_id: 0 };
        s.call("initialize", json!({"clientInfo": {"name": "breakpoint", "version": env!("CARGO_PKG_VERSION")}}), STARTUP).await?;
        s.send(json!({"method": "initialized"})).await?;
        Ok(s)
    }

    async fn send(&mut self, v: Value) -> anyhow::Result<()> {
        let mut line = v.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await.map_err(|_| anyhow::anyhow!("codex app-server stopped"))?;
        self.stdin.flush().await?;
        Ok(())
    }

    async fn next(&mut self, timeout: Duration) -> anyhow::Result<Value> {
        match tokio::time::timeout(timeout, self.rx.recv()).await {
            Err(_) => anyhow::bail!("ChatGPT gave no answer in {} s", timeout.as_secs()),
            Ok(None) | Ok(Some(None)) => anyhow::bail!("codex app-server stopped; run `codex login` if you are signed out"),
            Ok(Some(Some(v))) => Ok(v),
        }
    }

    /// Requests from the server (approvals) get a decline: a planner never needs them.
    async fn answer_request(&mut self, msg: &Value) -> anyhow::Result<bool> {
        if msg.get("id").is_some() && msg.get("method").is_some() {
            let id = msg["id"].clone();
            self.send(json!({"id": id, "result": {"decision": "decline"}})).await?;
            return Ok(true);
        }
        Ok(false)
    }

    async fn call(&mut self, method: &str, params: Value, timeout: Duration) -> anyhow::Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"id": id, "method": method, "params": params})).await?;
        loop {
            let msg = self.next(timeout).await?;
            if self.answer_request(&msg).await? {
                continue;
            }
            if msg.get("id").and_then(Value::as_u64) == Some(id) && msg.get("method").is_none() {
                if let Some(e) = msg.get("error") {
                    anyhow::bail!("codex {method}: {}", e.get("message").and_then(Value::as_str).unwrap_or(&e.to_string()));
                }
                return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    fn kill(&mut self) {
        if let Some(pid) = self.child.id() {
            crate::util::kill_tree(pid);
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.kill();
    }
}

fn run_codex(exe: &std::path::Path, args: &[String]) -> String {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    crate::util::no_window(&mut cmd);
    match cmd.output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => String::new(),
    }
}

/// `codex app-server` switches: the lean features off where this Codex has them, and every MCP server off.
fn lean_flags(exe: &std::path::Path) -> Vec<String> {
    let known: std::collections::HashSet<String> = run_codex(exe, &["features".into(), "list".into()])
        .lines()
        .filter(|l| !l.contains("removed"))
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect();
    let mut flags: Vec<String> = Vec::new();
    for f in LEAN_FEATURES {
        if known.contains(f) {
            flags.push("--disable".into());
            flags.push(f.into());
        }
    }
    if known.contains("skip_host_skill_discovery") {
        flags.extend(["--enable".into(), "skip_host_skill_discovery".into()]);
    }
    flags.extend(["-c".into(), "skills.include_instructions=false".into()]);
    let mut list_args = flags.clone();
    list_args.extend(["mcp".into(), "list".into(), "--json".into()]);
    let servers: Vec<Value> = serde_json::from_str(&run_codex(exe, &list_args)).unwrap_or_default();
    let name_ok = regex::Regex::new(r"^[A-Za-z0-9_-]+$").unwrap();
    for s in servers {
        let name = s.get("name").and_then(Value::as_str).unwrap_or("");
        if s.get("enabled").and_then(Value::as_bool).unwrap_or(false) && name_ok.is_match(name) {
            flags.extend(["-c".into(), format!("mcp_servers.{name}.enabled=false")]);
        }
    }
    flags
}

#[derive(Default)]
struct State {
    server: Option<Server>,
    thread: Option<String>,
    thread_model: Option<String>,
    /// Messages the thread already holds.
    sent: usize,
    /// A turn that was still running when the agent hung up: interrupt it before the next.
    active: Option<(String, String)>,
}

#[derive(Default)]
pub struct Codex {
    state: Mutex<State>,
    model: SyncMutex<Option<String>>,
}

impl Codex {
    pub fn set_model(&self, model: Option<String>) {
        *self.model.lock() = model;
    }

    /// Start the server ahead of the first task; it takes a few seconds.
    pub async fn warm(&self) -> anyhow::Result<()> {
        let mut st = self.state.lock().await;
        if st.server.is_none() {
            st.server = Some(Server::start().await?);
        }
        Ok(())
    }

    pub async fn stream(&self, system: &str, msgs: &[Msg], tools: &[ToolSpec], tx: Tx) -> anyhow::Result<()> {
        let mut st = self.state.lock().await;
        let r = self.turn(&mut st, system, msgs, tools, &tx).await;
        if r.is_err() {
            *st = State::default(); // start clean on the next step
        }
        r
    }

    async fn turn(&self, st: &mut State, system: &str, msgs: &[Msg], tools: &[ToolSpec], tx: &Tx) -> anyhow::Result<()> {
        if st.server.is_none() {
            st.server = Some(Server::start().await?);
        }
        if let Some((thread, turn)) = st.active.take() {
            let srv = st.server.as_mut().unwrap();
            let quiet = async {
                srv.call("turn/interrupt", json!({"threadId": thread, "turnId": turn}), INTERRUPT).await?;
                loop {
                    let m = srv.next(INTERRUPT).await?;
                    if m.get("method").and_then(Value::as_str) == Some("turn/completed") {
                        return anyhow::Ok(());
                    }
                }
            };
            if quiet.await.is_err() {
                *st = State::default();
                st.server = Some(Server::start().await?);
            }
        }
        let model = self.model.lock().clone();
        if st.thread.is_none() || msgs.len() < st.sent || model != st.thread_model {
            let instructions = [reply::PLANNER, system, &reply::render_tools(tools), reply::RULES].join("\n\n");
            let srv = st.server.as_mut().unwrap();
            let started = srv
                .call(
                    "thread/start",
                    json!({
                        "ephemeral": true, "sandbox": "read-only", "approvalPolicy": "never", "model": model,
                        "cwd": std::env::temp_dir(), "baseInstructions": instructions,
                    }),
                    STARTUP,
                )
                .await?;
            st.thread = started.pointer("/thread/id").and_then(Value::as_str).map(String::from);
            st.thread_model = model;
            st.sent = 0;
        }
        let thread = st.thread.clone().ok_or_else(|| anyhow::anyhow!("codex did not start a conversation"))?;
        let new = &msgs[st.sent.min(msgs.len())..];
        let text = reply::render_lines(new).join("\n");
        let mut input = vec![json!({"type": "text", "text": if text.is_empty() { "Continue.".into() } else { text }})];
        if let Some(img) = new.iter().rev().find_map(|m| match m {
            Msg::User(p) => p.iter().rev().find_map(|p| if let Part::Image(b) = p { Some(b.clone()) } else { None }),
            _ => None,
        }) {
            input.push(json!({"type": "image", "url": format!("data:image/jpeg;base64,{img}")}));
        }
        st.sent = msgs.len() + 1; // the thread also holds the reply the agent records next

        let srv = st.server.as_mut().unwrap();
        let started = srv
            .call("turn/start", json!({"threadId": thread, "input": input, "outputSchema": reply::schema(), "effort": "low"}), TURN)
            .await?;
        let turn_id = started.pointer("/turn/id").and_then(Value::as_str).unwrap_or("").to_string();
        st.active = Some((thread.clone(), turn_id));

        let mut stream = ReplyStream::default();
        let mut said = false;
        let srv = st.server.as_mut().unwrap();
        loop {
            let msg = srv.next(TURN).await?;
            if srv.answer_request(&msg).await? {
                continue;
            }
            let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let mut piece = String::new();
            match method {
                "item/agentMessage/delta" => piece = params.get("delta").and_then(Value::as_str).unwrap_or("").to_string(),
                "item/completed" if params.pointer("/item/type").and_then(Value::as_str) == Some("agentMessage") => {
                    let full = params.pointer("/item/text").and_then(Value::as_str).unwrap_or("");
                    if full.len() > stream.text.len() && full.starts_with(&stream.text) {
                        piece = full[stream.text.len()..].to_string();
                    }
                }
                "turn/completed" => {
                    st.active = None;
                    if params.pointer("/turn/status").and_then(Value::as_str) == Some("failed") {
                        let m = params.pointer("/turn/error/message").and_then(Value::as_str).unwrap_or("the turn failed");
                        anyhow::bail!("ChatGPT: {m}");
                    }
                    break;
                }
                _ => {}
            }
            if !piece.is_empty() {
                for call in stream.feed(&piece) {
                    let _ = tx.send(Event::Call(call));
                }
                if let (false, Some(say)) = (said, &stream.say) {
                    said = true;
                    let _ = tx.send(Event::Text(say.clone()));
                }
            }
        }
        let parsed = reply::parse(&stream.text);
        if !said && !parsed.say.is_empty() {
            let _ = tx.send(Event::Text(parsed.say));
        }
        for c in parsed.calls.into_iter().skip(stream.calls) {
            let _ = tx.send(Event::Call(c));
        }
        let _ = tx.send(Event::Done { finished: parsed.done });
        Ok(())
    }
}

/// Whether the Codex CLI is signed in.
pub fn signed_in() -> Option<bool> {
    let exe = which::which("codex").ok()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["login", "status"]);
    crate::util::no_window(&mut cmd);
    let out = cmd.output().ok()?;
    Some(out.status.success())
}
