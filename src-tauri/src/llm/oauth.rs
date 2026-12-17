//! "Sign in with OpenRouter": OAuth PKCE in the browser. OpenRouter redirects to a one-shot server on
//! 127.0.0.1 with a code, which is exchanged for an API key that goes straight to the keychain.

use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const PAGE: &str = "<!doctype html><meta charset=utf-8><title>Breakpoint</title>\
<body style=\"font-family:system-ui;background:#0e0e16;color:#fff;display:grid;place-items:center;height:100vh;margin:0\">\
<div style=\"text-align:center\"><h1 style=\"font-weight:600\">You're signed in</h1><p style=\"opacity:.7\">You can close this tab and go back to Breakpoint.</p></div>";

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Run the whole flow; returns the new API key. `open` opens a URL in the user's browser.
pub async fn openrouter(open: impl Fn(&str)) -> anyhow::Result<String> {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let verifier = b64url(&raw);
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let callback = format!("http://localhost:{port}/callback");
    let url = format!(
        "https://openrouter.ai/auth?callback_url={}&code_challenge={challenge}&code_challenge_method=S256",
        url::form_urlencoded::byte_serialize(callback.as_bytes()).collect::<String>()
    );
    open(&url);

    let code = tokio::time::timeout(Duration::from_secs(300), async {
        loop {
            let (mut sock, _) = listener.accept().await?;
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await?;
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
            if !path.starts_with("/callback") {
                let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await;
                continue;
            }
            let parsed = url::Url::parse(&format!("http://localhost{path}"))?;
            let code = parsed.query_pairs().find(|(k, _)| k == "code").map(|(_, v)| v.to_string());
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                PAGE.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
            if let Some(c) = code {
                return anyhow::Ok(c);
            }
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("Sign-in timed out"))??;

    let resp = super::http()
        .post("https://openrouter.ai/api/v1/auth/keys")
        .json(&serde_json::json!({"code": code, "code_verifier": verifier, "code_challenge_method": "S256"}))
        .send()
        .await?;
    let v: serde_json::Value = super::check(resp).await?.json().await?;
    v.get("key")
        .and_then(|k| k.as_str())
        .map(String::from)
        .ok_or_else(|| anyhow::anyhow!("OpenRouter did not return a key"))
}
