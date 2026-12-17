//! Speech to text with Speechify's dictation WebSocket: send context, stream 16 kHz PCM, close, and read
//! `dictation.done`. The key comes from SPEECHIFY_API_KEY or the keychain entry "speechify".

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Error as WsError, Message};

pub const KEY_NAME: &str = "speechify";
pub const DEFAULT_MODEL: &str = "homer-1.0";

pub fn key() -> Option<String> {
    std::env::var("SPEECHIFY_API_KEY").ok().filter(|k| !k.trim().is_empty()).or_else(|| crate::secrets::get(KEY_NAME))
}

pub fn key_source() -> &'static str {
    if std::env::var("SPEECHIFY_API_KEY").map(|k| !k.trim().is_empty()).unwrap_or(false) {
        "env"
    } else if crate::secrets::get(KEY_NAME).is_some() {
        "keychain"
    } else {
        "none"
    }
}

pub struct Context<'a> {
    pub model: &'a str,
    pub dictionary: Vec<String>,
    pub mappings: Vec<(String, String)>,
}

/// Transcribe one utterance (16 kHz mono 16-bit WAV, as voice.rs makes it).
pub async fn transcribe(wav: &[u8], ctx: Context<'_>) -> anyhow::Result<String> {
    let key = key().ok_or_else(|| anyhow::anyhow!("Add your Speechify key in Settings → Voice."))?;
    let model = if ctx.model.trim().is_empty() { DEFAULT_MODEL } else { ctx.model.trim() };
    let mut url = url::Url::parse("wss://api.speechify.ai/v1/audio/dictation/ws")?;
    url.query_pairs_mut()
        .append_pair("model", model)
        .append_pair("input_format", "pcm_16000")
        .append_pair("formatting_style", "formal");
    let mut req = url.as_str().into_client_request()?;
    req.headers_mut().insert("Authorization", format!("Bearer {key}").parse()?);

    let (mut ws, _) = match tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(req)).await {
        Err(_) => anyhow::bail!("Speechify didn't answer in time."),
        Ok(Err(WsError::Http(resp))) => {
            let status = resp.status();
            let body = resp.body().as_ref().map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_default();
            match status.as_u16() {
                401 | 403 => anyhow::bail!("Speechify rejected the key (HTTP {status}). Check it in Settings → Voice."),
                _ => anyhow::bail!("Speechify error (HTTP {status}): {}", crate::util::clip(body.trim(), 200)),
            }
        }
        Ok(Err(e)) => anyhow::bail!("Couldn't reach Speechify: {e}"),
        Ok(Ok(c)) => c,
    };

    let mut context = json!({});
    if !ctx.dictionary.is_empty() {
        context["dictionary"] = json!(ctx.dictionary);
    }
    if !ctx.mappings.is_empty() {
        context["mappings"] = json!(ctx
            .mappings
            .iter()
            .map(|(p, m)| json!({"phrase": p, "mapping": m}))
            .collect::<Vec<_>>());
    }
    ws.send(Message::Text(json!({"type": "input.context", "context": context}).to_string().into())).await?;

    let pcm = if wav.len() > 44 && &wav[..4] == b"RIFF" { &wav[44..] } else { wav };
    for chunk in pcm.chunks(6_400) {
        ws.send(Message::Binary(chunk.to_vec().into())).await?;
    }
    ws.send(Message::Text(json!({"type": "input.close"}).to_string().into())).await?;

    let mut partial = String::new();
    loop {
        let msg = match tokio::time::timeout(Duration::from_secs(20), ws.next()).await {
            Err(_) => anyhow::bail!("Speechify took too long to transcribe."),
            Ok(None) => break,
            Ok(Some(m)) => m?,
        };
        match msg {
            Message::Text(t) => {
                let v: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
                let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
                let text = v.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                match kind {
                    "dictation.done" => {
                        let _ = ws.close(None).await;
                        return Ok(text.trim().to_string());
                    }
                    "dictation.partial" => partial = text,
                    k if k.contains("error") => {
                        let m = v
                            .get("message")
                            .or_else(|| v.pointer("/error/message"))
                            .or_else(|| v.get("error"))
                            .map(|m| m.as_str().map(str::to_string).unwrap_or_else(|| m.to_string()))
                            .unwrap_or_else(|| t.to_string());
                        anyhow::bail!("Speechify: {}", crate::util::clip(&m, 200));
                    }
                    _ => {}
                }
            }
            Message::Close(frame) => {
                if !partial.trim().is_empty() {
                    break;
                }
                let reason = frame.map(|f| f.reason.to_string()).filter(|r| !r.is_empty());
                anyhow::bail!("Speechify closed the connection{}", reason.map(|r| format!(": {r}")).unwrap_or_default());
            }
            _ => {}
        }
    }
    Ok(partial.trim().to_string())
}

/// Live check: SPEECHIFY_API_KEY=... BREAKPOINT_TEST_WAV=clip.wav cargo test -- --ignored speechify_live
#[cfg(test)]
mod live {
    #[tokio::test]
    #[ignore]
    async fn speechify_live() {
        let wav = std::fs::read(std::env::var("BREAKPOINT_TEST_WAV").unwrap()).unwrap();
        let ctx = super::Context {
            model: "",
            dictionary: vec!["Breakpoint".into()],
            mappings: vec![("my email".into(), "sam@acme.com".into())],
        };
        let t = std::time::Instant::now();
        let r = super::transcribe(&wav, ctx).await;
        println!("SPEECHIFY {} ms: {r:?}", t.elapsed().as_millis());
    }
}
