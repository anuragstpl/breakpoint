//! Anthropic's Messages API, streamed. Tool calls arrive as `tool_use` blocks whose input streams as
//! partial JSON; each is complete at its `content_block_stop`. Thinking blocks are kept, signature and
//! all, and sent back with the assistant turn, as tool use with thinking requires.

use super::{check, http, sse, Event, Msg, Part, ToolCall, ToolSpec, Tx};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const VERSION: &str = "2026-10-21";
const MAX_TOKENS: u32 = 8192;

#[derive(Clone)]
pub struct Client {
    base: String,
    key: String,
    model: String,
    http: reqwest::Client,
}

impl Client {
    pub fn new(base: String, key: String, model: String) -> Self {
        Self { base, key, model, http: http() }
    }

    pub fn messages(msgs: &[Msg]) -> Vec<Value> {
        let mut out: Vec<(String, Vec<Value>)> = Vec::new();
        let mut push = |role: &str, blocks: Vec<Value>| {
            if blocks.is_empty() {
                return;
            }
            match out.last_mut() {
                Some((r, b)) if r == role => b.extend(blocks), // the API wants roles to alternate
                _ => out.push((role.to_string(), blocks)),
            }
        };
        for m in msgs {
            match m {
                Msg::User(parts) => push(
                    "user",
                    parts
                        .iter()
                        .map(|p| match p {
                            Part::Text(t) => json!({"type": "text", "text": t}),
                            Part::Image(b64) => json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": b64.as_str()}}),
                        })
                        .collect(),
                ),
                Msg::Assistant { text, calls, native } => {
                    let mut blocks: Vec<Value> = native.clone();
                    if !text.trim().is_empty() {
                        blocks.push(json!({"type": "text", "text": text}));
                    }
                    for c in calls {
                        let input = super::parse_args(&c.arguments).unwrap_or_else(|_| json!({}));
                        blocks.push(json!({"type": "tool_use", "id": c.id, "name": c.name, "input": input}));
                    }
                    if blocks.is_empty() {
                        blocks.push(json!({"type": "text", "text": "(no reply)"}));
                    }
                    push("assistant", blocks);
                }
                Msg::Tool { id, text } => push("user", vec![json!({"type": "tool_result", "tool_use_id": id, "content": text})]),
            }
        }
        // Tool results must lead their user message.
        out.into_iter()
            .map(|(role, mut blocks)| {
                if role == "user" {
                    blocks.sort_by_key(|b| if b["type"] == "tool_result" { 0 } else { 1 });
                }
                json!({"role": role, "content": blocks})
            })
            .collect()
    }

    pub async fn stream(&self, system: &str, msgs: &[Msg], tools: &[ToolSpec], tx: Tx) -> anyhow::Result<()> {
        let tools: Vec<Value> = tools
            .iter()
            .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.parameters}))
            .collect();
        let mut messages = Self::messages(msgs);
        // Cache the long, unchanging start of the conversation between steps.
        if let Some(last) = messages.iter_mut().rev().find(|m| m["role"] == "user") {
            if let Some(arr) = last["content"].as_array_mut() {
                if let Some(b) = arr.iter_mut().rev().find(|b| b["type"] == "text" || b["type"] == "tool_result") {
                    b["cache_control"] = json!({"type": "ephemeral"});
                }
            }
        }
        let body = json!({
            "model": self.model,
            "max_tokens": MAX_TOKENS,
            "system": [{"type": "text", "text": system, "cache_control": {"type": "ephemeral"}}],
            "messages": messages,
            "tools": tools,
            "stream": true,
        });
        let send = |body: &Value| {
            self.http
                .post(format!("{}/messages", self.base))
                .header("x-api-key", &self.key)
                .header("anthropic-version", VERSION)
                .json(body)
                .send()
        };
        let mut resp = send(&body).await?;
        if resp.status().as_u16() == 400 {
            let text = resp.text().await.unwrap_or_default();
            if text.contains("thinking") && text.contains("signature") {
                // A thinking block no longer matches the history before it: send the turn without them.
                log::info!("anthropic: dropping thinking blocks and retrying ({})", crate::util::clip(&text, 160));
                let mut body = body;
                strip_thinking(&mut body);
                resp = send(&body).await?;
            } else {
                return Err(super::error_from(400, &text));
            }
        }
        let resp = check(resp).await?;

        struct Block {
            kind: String,
            id: String,
            name: String,
            json: String,
            start: Value,
            thinking: String,
            signature: String,
        }
        let mut blocks: HashMap<u64, Block> = HashMap::new();
        let mut error: Option<String> = None;
        let mut usage = crate::pricing::Usage::default();
        sse::each_data(resp, |data| {
            let v: Value = match serde_json::from_str(data) {
                Ok(v) => v,
                Err(_) => return Ok(true),
            };
            // message_start carries the prompt's counts; message_delta the output so far.
            if let Some(u) = v.pointer("/message/usage").or_else(|| v.get("usage")) {
                let n = |k: &str| u.get(k).and_then(Value::as_u64);
                usage.input = n("input_tokens").unwrap_or(usage.input);
                usage.cache_write = n("cache_creation_input_tokens").unwrap_or(usage.cache_write);
                usage.cache_read = n("cache_read_input_tokens").unwrap_or(usage.cache_read);
                usage.output = n("output_tokens").unwrap_or(usage.output);
            }
            let index = v.get("index").and_then(Value::as_u64).unwrap_or(0);
            match v.get("type").and_then(Value::as_str).unwrap_or("") {
                "content_block_start" => {
                    let cb = v.get("content_block").cloned().unwrap_or(Value::Null);
                    blocks.insert(
                        index,
                        Block {
                            kind: cb["type"].as_str().unwrap_or("").to_string(),
                            id: cb["id"].as_str().unwrap_or("").to_string(),
                            name: cb["name"].as_str().unwrap_or("").to_string(),
                            json: String::new(),
                            thinking: cb["thinking"].as_str().unwrap_or("").to_string(),
                            signature: cb["signature"].as_str().unwrap_or("").to_string(),
                            start: cb,
                        },
                    );
                }
                "content_block_delta" => {
                    let d = &v["delta"];
                    if let Some(b) = blocks.get_mut(&index) {
                        match d["type"].as_str().unwrap_or("") {
                            "text_delta" => {
                                if let Some(t) = d["text"].as_str() {
                                    let _ = tx.send(Event::Text(t.to_string()));
                                }
                            }
                            "input_json_delta" => b.json.push_str(d["partial_json"].as_str().unwrap_or("")),
                            "thinking_delta" => b.thinking.push_str(d["thinking"].as_str().unwrap_or("")),
                            "signature_delta" => b.signature.push_str(d["signature"].as_str().unwrap_or("")),
                            _ => {}
                        }
                    }
                }
                "content_block_stop" => {
                    if let Some(b) = blocks.remove(&index) {
                        match b.kind.as_str() {
                            "tool_use" => {
                                let _ = tx.send(Event::Call(ToolCall { id: b.id, name: b.name, arguments: if b.json.trim().is_empty() { "{}".into() } else { b.json } }));
                            }
                            "thinking" => {
                                let _ = tx.send(Event::Native(json!({"type": "thinking", "thinking": b.thinking, "signature": b.signature})));
                            }
                            "redacted_thinking" => {
                                let _ = tx.send(Event::Native(b.start));
                            }
                            _ => {}
                        }
                    }
                }
                "error" => {
                    error = Some(v.pointer("/error/message").and_then(Value::as_str).unwrap_or("Anthropic returned an error").to_string());
                    return Ok(false);
                }
                "message_stop" => return Ok(false),
                _ => {}
            }
            Ok(true)
        })
        .await?;
        if usage != crate::pricing::Usage::default() {
            let _ = tx.send(Event::Usage(usage));
        }
        if let Some(e) = error {
            anyhow::bail!(e);
        }
        let _ = tx.send(Event::Done { finished: false });
        Ok(())
    }
}

/// Remove every thinking block from a request body's messages.
fn strip_thinking(body: &mut Value) {
    if let Some(msgs) = body["messages"].as_array_mut() {
        for m in msgs {
            if let Some(blocks) = m["content"].as_array_mut() {
                blocks.retain(|b| !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking")));
                if blocks.is_empty() {
                    blocks.push(json!({"type": "text", "text": "(no reply)"}));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn merges_and_orders() {
        let msgs = vec![
            Msg::user_text("open notepad"),
            Msg::Assistant {
                text: "ok".into(),
                calls: vec![ToolCall { id: "t1".into(), name: "open".into(), arguments: r#"{"target":"notepad"}"#.into() }],
                native: vec![json!({"type":"thinking","thinking":"x","signature":"s"})],
            },
            Msg::Tool { id: "t1".into(), text: "Opened".into() },
            Msg::User(vec![Part::Text("Screen now".into()), Part::Image(Arc::new("AAA".into()))]),
        ];
        let m = Client::messages(&msgs);
        assert_eq!(m.len(), 3);
        assert_eq!(m[1]["content"][0]["type"], "thinking");
        let mut body = json!({"messages": m});
        strip_thinking(&mut body);
        assert!(body["messages"][1]["content"].as_array().unwrap().iter().all(|b| b["type"] != "thinking"));
        assert_eq!(m[1]["content"][2]["input"]["target"], "notepad");
        assert_eq!(m[2]["content"][0]["type"], "tool_result");
        assert_eq!(m[2]["content"][2]["type"], "image");
    }
}
