//! The model clients, shared with the desktop app: the OpenAI-compatible and Anthropic clients are the
//! desktop's own files, compiled here too, so both apps speak to every provider the same way.

#[path = "../../../../src-tauri/src/llm/anthropic.rs"]
pub mod anthropic;
#[path = "../../../../src-tauri/src/llm/openai.rs"]
pub mod openai;
#[path = "../../../../src-tauri/src/llm/sse.rs"]
mod sse;

use crate::providers::{self, Kind};
use crate::store::Settings;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;

#[derive(Clone, Debug)]
pub enum Part {
    Text(String),
    /// A base64 JPEG.
    #[allow(dead_code)]
    Image(Arc<String>),
}

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Clone, Debug)]
pub enum Msg {
    User(Vec<Part>),
    Assistant { text: String, calls: Vec<ToolCall>, native: Vec<Value> },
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
    Usage(crate::pricing::Usage),
    #[allow(dead_code)]
    Done { finished: bool },
}

pub type Tx = mpsc::UnboundedSender<Event>;

#[derive(Clone)]
pub enum Backend {
    OpenAi(openai::Client),
    Anthropic(anthropic::Client),
}

impl Backend {
    pub fn from_settings(s: &Settings) -> anyhow::Result<Backend> {
        let info = providers::get(&s.provider);
        let model = s.effective_model();
        let key = crate::store::key(&s.provider);
        Ok(match info.kind {
            Kind::Anthropic => {
                let key = key.ok_or_else(|| anyhow::anyhow!("Add your Anthropic API key in Settings."))?;
                Backend::Anthropic(anthropic::Client::new(s.effective_base_url(), key, model))
            }
            Kind::OpenAi => {
                let base = s.effective_base_url();
                if base.is_empty() {
                    anyhow::bail!("Set a server URL for {} in Settings.", info.label);
                }
                if key.is_none() && !matches!(info.auth, providers::Auth::None) && info.id != "custom" {
                    anyhow::bail!("Add your {} API key in Settings.", info.label);
                }
                if model.is_empty() {
                    anyhow::bail!("Choose a model for {} in Settings.", info.label);
                }
                Backend::OpenAi(openai::Client::new(info.id, base, key, model))
            }
            _ => anyhow::bail!("{} works only on a computer. Pick another provider in Settings.", info.label),
        })
    }

    pub async fn stream(&self, system: &str, msgs: &[Msg], tools: &[ToolSpec], tx: Tx) -> anyhow::Result<()> {
        match self {
            Backend::OpenAi(c) => c.stream(system, msgs, tools, tx).await,
            Backend::Anthropic(c) => c.stream(system, msgs, tools, tx).await,
        }
    }
}

/// The models a provider offers.
pub async fn list_models(s: &Settings) -> anyhow::Result<Vec<String>> {
    let info = providers::get(&s.provider);
    let base = s.effective_base_url();
    let key = crate::store::key(&s.provider);
    let http = http();
    let v: Value = match info.kind {
        Kind::Anthropic => {
            let key = key.ok_or_else(|| anyhow::anyhow!("Add your Anthropic API key first."))?;
            check(
                http.get(format!("{base}/models?limit=100"))
                    .header("x-api-key", key)
                    .header("anthropic-version", anthropic::VERSION)
                    .send()
                    .await?,
            )
            .await?
            .json()
            .await?
        }
        _ => {
            let url = if info.id == "github" { "https://models.github.ai/catalog/models".to_string() } else { format!("{base}/models") };
            let mut req = http.get(url);
            if let Some(k) = key {
                req = req.bearer_auth(k);
            }
            check(req.send().await?).await?.json().await?
        }
    };
    let arr = v.get("data").or_else(|| v.get("models")).unwrap_or(&v);
    let mut ids: Vec<String> = arr
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("id").or_else(|| m.get("name")).and_then(Value::as_str))
                .map(|i| i.trim_start_matches("models/").to_string())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .user_agent(concat!("Breakpoint-Mobile/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

pub async fn check(resp: reqwest::Response) -> anyhow::Result<reqwest::Response> {
    if resp.status().is_success() {
        return Ok(resp);
    }
    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Err(error_from(status, &body))
}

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
