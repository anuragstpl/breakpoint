//! OpenAI Chat Completions with streaming tool calls. Spoken by OpenAI, Gemini, OpenRouter, xAI, Groq,
//! Mistral, Together, Fireworks, GitHub Models, Ollama, LM Studio and most self-hosted servers.

use super::{check, http, sse, Event, Msg, Part, ToolCall, ToolSpec, Tx};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct Client {
    provider: String,
    base: String,
    key: Option<String>,
    model: String,
    http: reqwest::Client,
}

impl Client {
    pub fn new(provider: &str, base: String, key: Option<String>, model: String) -> Self {
        Self { provider: provider.into(), base, key, model, http: http() }
    }

    pub fn body(&self, system: &str, msgs: &[Msg], tools: &[ToolSpec]) -> Value {
        let mut out = vec![json!({"role": "system", "content": system})];
        for m in msgs {
            out.push(match m {
                Msg::User(parts) => {
                    if parts.iter().all(|p| matches!(p, Part::Text(_))) {
                        let text: Vec<&str> = parts.iter().filter_map(|p| if let Part::Text(t) = p { Some(t.as_str()) } else { None }).collect();
                        json!({"role": "user", "content": text.join("\n")})
                    } else {
                        let content: Vec<Value> = parts
                            .iter()
                            .map(|p| match p {
                                Part::Text(t) => json!({"type": "text", "text": t}),
                                Part::Image(b64) => json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{b64}")}}),
                            })
                            .collect();
                        json!({"role": "user", "content": content})
                    }
                }
                Msg::Assistant { text, calls, .. } => {
                    let mut a = json!({"role": "assistant", "content": if text.is_empty() && !calls.is_empty() { Value::Null } else { json!(text) }});
                    if !calls.is_empty() {
                        a["tool_calls"] = calls
                            .iter()
                            .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": if c.arguments.trim().is_empty() { "{}" } else { &c.arguments }}}))
                            .collect();
                    }
                    a
                }
                Msg::Tool { id, text } => json!({"role": "tool", "tool_call_id": id, "content": text}),
            });
        }
        let tools: Vec<Value> = tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.parameters}}))
            .collect();
        let mut body = json!({"model": self.model, "messages": out, "tools": tools, "stream": true});
        if USAGE_IN_STREAM.contains(&self.provider.as_str()) {
            body["stream_options"] = json!({"include_usage": true});
        }
        if self.provider == "deepseek" {
            // DeepSeek thinks by default, and with tools it then wants every earlier turn's reasoning sent
            // back (400 otherwise). Screen steps are short decisions: answer directly, which is faster too.
            body["thinking"] = json!({"type": "disabled"});
        }
        body
    }

    pub async fn stream(&self, system: &str, msgs: &[Msg], tools: &[ToolSpec], tx: Tx) -> anyhow::Result<()> {
        let mut req = self.http.post(format!("{}/chat/completions", self.base)).json(&self.body(system, msgs, tools));
        if let Some(k) = &self.key {
            req = req.bearer_auth(k);
        }
        if self.provider == "openrouter" {
            req = req.header("HTTP-Referer", "https://github.com/breakpoint/breakpoint").header("X-Title", "Breakpoint");
        }
        let resp = check(req.send().await?).await?;

        // index -> (id, name, arguments); a call is complete once a later one starts or the stream ends.
        let mut parts: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        let mut sent = 0usize;
        let flush = |parts: &BTreeMap<usize, (String, String, String)>, upto: Option<usize>, sent: &mut usize, tx: &Tx| {
            let keys: Vec<usize> = parts.keys().copied().collect();
            for (n, key) in keys.iter().enumerate() {
                if n < *sent {
                    continue;
                }
                if let Some(limit) = upto {
                    if *key >= limit {
                        break;
                    }
                }
                let (id, name, args) = &parts[key];
                let _ = tx.send(Event::Call(ToolCall {
                    id: if id.is_empty() { super::new_call_id() } else { id.clone() },
                    name: name.clone(),
                    arguments: args.clone(),
                }));
                *sent = n + 1;
            }
        };
        let mut error: Option<String> = None;
        let mut usage: Option<crate::pricing::Usage> = None;
        sse::each_data(resp, |data| {
            if data.trim() == "[DONE]" {
                return Ok(false);
            }
            let v: Value = match serde_json::from_str(data) {
                Ok(v) => v,
                Err(_) => return Ok(true),
            };
            if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                usage = Some(read_usage(u));
            }
            if let Some(e) = v.get("error") {
                error = Some(e.get("message").and_then(Value::as_str).unwrap_or("the model returned an error").to_string());
                return Ok(false);
            }
            let Some(choice) = v.pointer("/choices/0") else { return Ok(true) };
            let delta = choice.get("delta").or_else(|| choice.get("message")).cloned().unwrap_or(Value::Null);
            if let Some(t) = delta.get("content").and_then(Value::as_str) {
                if !t.is_empty() {
                    let _ = tx.send(Event::Text(t.to_string()));
                }
            }
            if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for (pos, piece) in calls.iter().enumerate() {
                    let index = piece.get("index").and_then(Value::as_u64).map(|i| i as usize).unwrap_or_else(|| {
                        // Some servers leave the index out and send each call whole.
                        if piece.get("id").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false) { parts.len() + pos } else { parts.len().saturating_sub(1) }
                    });
                    if !parts.contains_key(&index) {
                        flush(&parts, Some(index), &mut sent, &tx);
                        parts.insert(index, Default::default());
                    }
                    let entry = parts.get_mut(&index).unwrap();
                    if let Some(id) = piece.get("id").and_then(Value::as_str) {
                        if entry.0.is_empty() {
                            entry.0 = id.to_string();
                        }
                    }
                    if let Some(f) = piece.get("function") {
                        if let Some(n) = f.get("name").and_then(Value::as_str) {
                            if entry.1.is_empty() {
                                entry.1 = n.to_string();
                            }
                        }
                        match f.get("arguments") {
                            Some(Value::String(a)) => entry.2.push_str(a),
                            Some(obj @ Value::Object(_)) => entry.2 = obj.to_string(), // Ollama sends objects
                            _ => {}
                        }
                    }
                }
            }
            Ok(true)
        })
        .await?;
        if let Some(e) = error {
            anyhow::bail!(e);
        }
        flush(&parts, None, &mut sent, &tx);
        if let Some(u) = usage {
            let _ = tx.send(Event::Usage(u));
        }
        let _ = tx.send(Event::Done { finished: false });
        Ok(())
    }
}

/// Providers that send token counts in the stream only when asked (`stream_options.include_usage`).
/// Others either always send them or reject the field.
const USAGE_IN_STREAM: &[&str] = &["openai", "groq", "deepseek", "openrouter", "xai", "together", "fireworks", "gemini", "ollama", "lmstudio"];

/// OpenAI-style usage: cached prompt tokens are part of prompt_tokens. OpenRouter adds its own `cost`.
fn read_usage(u: &Value) -> crate::pricing::Usage {
    let n = |p: &str| u.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    let prompt = n("/prompt_tokens");
    let cached = n("/prompt_tokens_details/cached_tokens").max(n("/prompt_cache_hit_tokens"));
    crate::pricing::Usage {
        input: prompt.saturating_sub(cached),
        cache_write: 0,
        cache_read: cached,
        output: n("/completion_tokens"),
        cost: u.get("cost").and_then(Value::as_f64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_shapes() {
        let c = Client::new("openai", "http://x".into(), None, "m".into());
        let msgs = vec![
            Msg::User(vec![Part::Text("hi".into()), Part::Image(std::sync::Arc::new("AAA".into()))]),
            Msg::Assistant { text: String::new(), calls: vec![ToolCall { id: "c1".into(), name: "click".into(), arguments: "".into() }], native: vec![] },
            Msg::Tool { id: "c1".into(), text: "ok".into() },
        ];
        let b = c.body("sys", &msgs, &[]);
        assert_eq!(b["messages"][1]["content"][1]["type"], "image_url");
        assert_eq!(b["messages"][2]["tool_calls"][0]["function"]["arguments"], "{}");
        assert!(b["messages"][2]["content"].is_null());
        assert_eq!(b["messages"][3]["role"], "tool");
        assert!(b.get("thinking").is_none());
        let d = Client::new("deepseek", "http://x".into(), None, "deepseek-flash".into()).body("sys", &msgs, &[]);
        assert_eq!(d["thinking"]["type"], "disabled");
    }
}
