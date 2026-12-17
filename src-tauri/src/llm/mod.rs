//! One conversation format for every model backend, and a streamed reply as events.
//!
//! Backends: OpenAI Chat Completions (most providers and local servers), Anthropic's native Messages
//! API, a ChatGPT plan through a warm `codex app-server`, and one-shot CLIs (Gemini CLI, OpenCode).
//! Each streams its reply as `Event`s; a tool call is sent the moment it is complete, so the agent can
//! act on it while the model writes the next one.

pub mod anthropic;
pub mod cli;
pub mod codex;
pub mod oauth;
pub mod openai;
pub mod reply;
mod sse;

use crate::config::Config;
use crate::providers::{self, Auth, Kind};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;

#[derive(Clone, Debug)]
pub enum Part {
    Text(String),
    /// A base64 JPEG.
    Image(Arc<String>),
}

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// JSON object text, as the model wrote it.
    pub arguments: String,
}

#[derive(Clone, Debug)]
pub enum Msg {
    User(Vec<Part>),
    Assistant {
        text: String,
        calls: Vec<ToolCall>,
        /// Provider-specific blocks to send back unchanged, e.g. Anthropic thinking with its signature.
        native: Vec<Value>,
    },
    Tool { id: String, text: String },
}

impl Msg {
    pub fn user_text(t: impl Into<String>) -> Self {
        Msg::User(vec![Part::Text(t.into())])
    }
}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug)]
pub enum Event {
    Text(String),
    Call(ToolCall),
    Native(Value),
    /// Token counts of this reply, for the cost shown in the bar.
    Usage(crate::pricing::Usage),
    /// The reply is over. `finished`: the model said its calls complete the task (account bridges).
    Done { finished: bool },
}

pub type Tx = mpsc::UnboundedSender<Event>;

#[derive(Clone)]
pub enum Backend {
    OpenAi(openai::Client),
    Anthropic(anthropic::Client),
    Codex(Arc<codex::Codex>),
    Cli(cli::Cli),
}

impl Backend {
    /// Build the backend the settings name. `codex` is the warm ChatGPT server, kept between tasks.
    pub fn from_config(cfg: &Config, codex: &Arc<codex::Codex>) -> anyhow::Result<Backend> {
        let info = providers::get(&cfg.provider);
        let model = cfg.effective_model();
        Ok(match info.kind {
            Kind::OpenAi => {
                let base = cfg.effective_base_url();
                if base.is_empty() {
                    anyhow::bail!("Set a server URL for the custom provider in Settings.");
                }
                let key = crate::secrets::key_for(&cfg.provider);
                if key.is_none() && matches!(info.auth, Auth::Key | Auth::KeyOrOAuth | Auth::GitHub) && info.id != "custom" {
                    anyhow::bail!("No API key for {}. Add one in Settings.", info.label);
                }
                if model.is_empty() {
                    anyhow::bail!("Choose a model for {} in Settings.", info.label);
                }
                Backend::OpenAi(openai::Client::new(info.id, base, key, model))
            }
            Kind::Anthropic => {
                let key = crate::secrets::key_for(&cfg.provider)
                    .ok_or_else(|| anyhow::anyhow!("No API key for Anthropic. Add one in Settings."))?;
                Backend::Anthropic(anthropic::Client::new(cfg.effective_base_url(), key, model))
            }
            Kind::Codex => {
                codex.set_model((!model.is_empty()).then_some(model));
                Backend::Codex(codex.clone())
            }
            Kind::GeminiCli | Kind::OpenCode => Backend::Cli(cli::Cli::new(info, (!model.is_empty()).then_some(model))?),
        })
    }

    pub async fn stream(&self, system: &str, msgs: &[Msg], tools: &[ToolSpec], tx: Tx) -> anyhow::Result<()> {
        match self {
            Backend::OpenAi(c) => c.stream(system, msgs, tools, tx).await,
            Backend::Anthropic(c) => c.stream(system, msgs, tools, tx).await,
            Backend::Codex(c) => c.stream(system, msgs, tools, tx).await,
            Backend::Cli(c) => c.stream(system, msgs, tools, tx).await,
        }
    }
}

/// The models a provider offers, for the settings page.
pub async fn list_models(cfg: &Config) -> anyhow::Result<Vec<String>> {
    let info = providers::get(&cfg.provider);
    let base = cfg.effective_base_url();
    let key = crate::secrets::key_for(&cfg.provider);
    let http = http();
    let mut ids: Vec<String> = match info.kind {
        Kind::Anthropic => {
            let key = key.ok_or_else(|| anyhow::anyhow!("Add your Anthropic API key first."))?;
            let v: Value = check(
                http.get(format!("{base}/models?limit=100"))
                    .header("x-api-key", key)
                    .header("anthropic-version", anthropic::VERSION)
                    .send()
                    .await?,
            )
            .await?
            .json()
            .await?;
            ids_of(&v)
        }
        Kind::OpenAi => {
            let url = if info.id == "github" { "https://models.github.ai/catalog/models".to_string() } else { format!("{base}/models") };
            let mut req = http.get(url);
            if let Some(k) = key {
                req = req.bearer_auth(k);
            }
            let v: Value = check(req.send().await?).await?.json().await?;
            let mut ids = ids_of(&v);
            if info.id == "gemini" {
                ids = ids.into_iter().map(|i| i.trim_start_matches("models/").to_string()).collect();
            }
            ids
        }
        Kind::Codex => vec!["gpt-5.5".into(), "gpt-5.5-mini".into(), "gpt-5".into(), "gpt-5-codex".into()],
        Kind::GeminiCli => vec!["gemini-2.5-pro".into(), "gemini-2.5-flash".into()],
        Kind::OpenCode => cli::opencode_models().await.unwrap_or_default(),
    };
    ids.sort();
    ids.dedup();
    Ok(ids)
}

fn ids_of(v: &Value) -> Vec<String> {
    let arr = v.get("data").or_else(|| v.get("models")).unwrap_or(v);
    arr.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("id").or_else(|| m.get("name")).and_then(Value::as_str).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .user_agent(concat!("Breakpoint/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// An HTTP error as a short readable message, with the provider's own error text when it has one.
pub async fn check(resp: reqwest::Response) -> anyhow::Result<reqwest::Response> {
    if resp.status().is_success() {
        return Ok(resp);
    }
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Err(error_from(status, &body))
}

/// An HTTP error body as "<status> <provider message> <hint>".
pub fn error_from(status: u16, body: &str) -> anyhow::Error {
    let msg = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.pointer("/message"))
                .or_else(|| v.pointer("/error"))
                .and_then(|m| m.as_str().map(String::from))
        })
        .unwrap_or_else(|| crate::util::clip(body.trim(), 300));
    let hint = match status {
        401 | 403 => " Check the API key in Settings.",
        404 => " Check the model name and server URL.",
        429 => " Rate limit or quota reached.",
        _ => "",
    };
    anyhow::anyhow!("{} {}{}", status, msg, hint)
}

/// Parse tool arguments; a model that wrote nothing gets `{}`.
pub fn parse_args(raw: &str) -> anyhow::Result<Value> {
    if raw.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    let v: Value = serde_json::from_str(raw)?;
    if !v.is_object() {
        anyhow::bail!("arguments must be a JSON object");
    }
    Ok(v)
}

pub fn new_call_id() -> String {
    format!("call_{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}
