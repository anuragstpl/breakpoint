//! The phone remote: a small encrypted WebSocket server on the home network, so the Breakpoint phone app
//! can send requests, watch the steps and answer the "Allow?" questions.
//!
//! Security: the connection is TLS with a self-signed certificate made on this computer; the phone pins its
//! SHA-256 fingerprint, which it reads from the pairing QR code, so nobody on the network can read or alter
//! the traffic. Every connection must also carry the pairing token (256 random bits) from the QR code.
//! The certificate key and the token live in the OS keychain. "Reset pairing" makes a new token, which
//! disconnects every phone paired before.

use crate::engine::{self, Shared};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;

pub const DEFAULT_PORT: u16 = 47821;
const TOKEN: &str = "remote_token";
const CERT: &str = "remote_cert";
const KEY: &str = "remote_key";

static SERVER: Mutex<Option<tauri::async_runtime::JoinHandle<()>>> = Mutex::new(None);
/// Bumped to disconnect every phone: when the remote is turned off or the pairing is reset.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Phones connected right now.
pub static CONNECTED: AtomicUsize = AtomicUsize::new(0);

/// The certificate (DER), its private key (DER) and the fingerprint the phone pins. Made once.
fn identity() -> anyhow::Result<(Vec<u8>, Vec<u8>, String)> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let (cert, key) = match (crate::secrets::get(CERT), crate::secrets::get(KEY)) {
        (Some(c), Some(k)) => (b64.decode(c)?, b64.decode(k)?),
        _ => {
            let made = rcgen::generate_simple_self_signed(vec!["breakpoint.local".to_string()])?;
            let cert = made.cert.der().to_vec();
            let key = made.key_pair.serialize_der();
            crate::secrets::set(CERT, &b64.encode(&cert))?;
            crate::secrets::set(KEY, &b64.encode(&key))?;
            (cert, key)
        }
    };
    let fp = hex(&Sha256::digest(&cert));
    Ok((cert, key, fp))
}

fn token() -> anyhow::Result<String> {
    if let Some(t) = crate::secrets::get(TOKEN) {
        return Ok(t);
    }
    reset_token()
}

/// A new pairing token: phones paired with the old one can no longer connect.
pub fn reset_token() -> anyhow::Result<String> {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    let t = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b);
    crate::secrets::set(TOKEN, &t)?;
    GENERATION.fetch_add(1, Ordering::SeqCst);
    Ok(t)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// This computer's address on the home network: the interface the default route uses. No packet is sent.
pub fn lan_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "My computer".into())
}

/// The link the QR code holds: everything the phone needs to find and trust this computer.
pub fn pairing_link(port: u16) -> anyhow::Result<String> {
    let ip = lan_ip().ok_or_else(|| anyhow::anyhow!("This computer isn't on a network. Connect to Wi-Fi first."))?;
    let (_, _, fp) = identity()?;
    let mut u = url::Url::parse("breakpoint://pair")?;
    u.query_pairs_mut()
        .append_pair("h", &ip.to_string())
        .append_pair("p", &port.to_string())
        .append_pair("t", &token()?)
        .append_pair("f", &fp)
        .append_pair("n", &computer_name());
    Ok(u.to_string())
}

/// The pairing QR code as an SVG image.
pub fn qr_svg(link: &str) -> anyhow::Result<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::with_error_correction_level(link.as_bytes(), qrcode::EcLevel::M)?;
    Ok(code.render::<svg::Color>().min_dimensions(220, 220).quiet_zone(true).dark_color(svg::Color("#0b0f14")).light_color(svg::Color("#ffffff")).build())
}

/// Start or stop the server to match the settings.
pub fn apply(engine: &Shared) {
    let (on, port) = {
        let c = engine.cfg.read();
        (c.remote_enabled, c.remote_port)
    };
    if let Some(h) = SERVER.lock().take() {
        h.abort();
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
    if !on {
        return;
    }
    let e = engine.clone();
    let h = tauri::async_runtime::spawn(async move {
        if let Err(err) = serve(e.clone(), port).await {
            log::warn!("phone remote stopped: {err:#}");
            e.emit("error", json!(format!("The phone remote couldn't start: {err}")));
        }
    });
    *SERVER.lock() = Some(h);
}

// rustls marks its `ring` provider deprecated (no post-quantum key exchange); `aws-lc-rs` doesn't build
// for every target Breakpoint ships to, and the phone app uses `ring` too.
#[allow(deprecated)]
async fn serve(engine: Shared, port: u16) -> anyhow::Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (cert, key, _) = identity()?;
    let cfg = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(cert)],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.into()),
        )?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await?;
    log::info!("phone remote listening on port {port}");
    loop {
        let (tcp, peer) = listener.accept().await?;
        let (e, acc) = (engine.clone(), acceptor.clone());
        tokio::spawn(async move {
            if let Err(err) = client(e, acc, tcp).await {
                log::info!("phone {peer}: {err:#}");
            }
        });
    }
}

fn same(a: &str, b: &str) -> bool {
    // Constant time: don't leak how much of the token was right.
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn client(engine: Shared, acceptor: tokio_rustls::TlsAcceptor, tcp: TcpStream) -> anyhow::Result<()> {
    let tls = tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await??;
    let expected = token()?;
    let mut ok = false;
    let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let given = req
            .uri()
            .query()
            .and_then(|q| url::form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "t").map(|(_, v)| v.to_string()))
            .unwrap_or_default();
        if same(&given, &expected) {
            ok = true;
            Ok(resp)
        } else {
            let mut r = ErrorResponse::new(Some("pairing token not accepted".into()));
            *r.status_mut() = StatusCode::UNAUTHORIZED;
            Err(r)
        }
    };
    let ws = match tokio_tungstenite::accept_hdr_async(tls, check).await {
        Ok(ws) => ws,
        Err(e) => {
            if !ok {
                // Slow down anyone guessing.
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            return Err(e.into());
        }
    };
    CONNECTED.fetch_add(1, Ordering::SeqCst);
    engine.emit("phone", json!(CONNECTED.load(Ordering::SeqCst)));
    let r = session(engine.clone(), ws).await;
    CONNECTED.fetch_sub(1, Ordering::SeqCst);
    engine.emit("phone", json!(CONNECTED.load(Ordering::SeqCst)));
    r
}

async fn session<S>(engine: Shared, ws: tokio_tungstenite::WebSocketStream<S>) -> anyhow::Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut tx, mut rx) = ws.split();
    let mut events = engine.events.subscribe();
    let hello = {
        let cfg = engine.cfg.read();
        let history: Vec<Value> = engine
            .history
            .lock()
            .iter()
            .rev()
            .take(20)
            .rev()
            .map(|h| json!({"request": h.request, "answer": h.answer, "ok": h.ok, "at": h.at}))
            .collect();
        json!({
            "type": "hello",
            "name": computer_name(),
            "os": std::env::consts::OS,
            "version": env!("CARGO_PKG_VERSION"),
            "muted": engine.voice.muted.load(Ordering::SeqCst),
            "running": engine.running(),
            "status": engine.last_status.lock().clone(),
            "provider": crate::providers::get(&cfg.provider).label,
            "model": cfg.effective_model(),
            "history": history,
        })
    };
    tx.send(Message::text(hello.to_string())).await?;
    // Replies to this phone only (what it said, transcription errors) go through here.
    let (own_tx, mut own_rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    let mut watch = tokio::time::interval(Duration::from_secs(2));
    let generation = GENERATION.load(Ordering::SeqCst);
    loop {
        tokio::select! {
            m = rx.next() => {
                let Some(m) = m else { break };
                match m? {
                    Message::Text(t) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&t) {
                            on_message(&engine, v, own_tx.clone());
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            ev = events.recv() => {
                match ev {
                    Ok(v) => tx.send(Message::text(json!({"type": "event", "kind": v["kind"], "data": v["data"]}).to_string())).await?,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
            Some(v) = own_rx.recv() => tx.send(Message::text(v.to_string())).await?,
            _ = ping.tick() => tx.send(Message::Ping(Vec::new().into())).await?,
            _ = watch.tick() => if GENERATION.load(Ordering::SeqCst) != generation {
                let _ = tx.send(Message::Close(None)).await;
                break;
            },
        }
    }
    Ok(())
}

fn on_message(engine: &Shared, v: Value, reply: tokio::sync::mpsc::UnboundedSender<Value>) {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match v.get("type").and_then(Value::as_str).unwrap_or("") {
        "submit" => {
            let (e, text) = (engine.clone(), s("text"));
            tauri::async_runtime::spawn(async move { engine::submit(e, text, "phone").await });
        }
        "stop" => engine.stop("phone"),
        "decide" => {
            let allow = v.get("allow").and_then(Value::as_bool).unwrap_or(false);
            let note = Some(s("note")).filter(|n| !n.trim().is_empty());
            engine.control.decide(if allow { crate::agent::Decision::Allow } else { crate::agent::Decision::Deny(note) });
        }
        "mute" => {
            let muted = v.get("muted").and_then(Value::as_bool).unwrap_or(true);
            engine.voice.muted.store(muted, Ordering::SeqCst);
            engine.emit("muted", json!(muted));
            crate::refresh_tray(&engine.app);
        }
        // A spoken request recorded on the phone: a 16 kHz mono WAV, turned into text with this computer's
        // speech-to-text settings.
        "audio" => {
            let Ok(wav) = base64::engine::general_purpose::STANDARD.decode(s("wav")) else { return };
            if wav.len() > 8 * 1024 * 1024 {
                return;
            }
            let e = engine.clone();
            tauri::async_runtime::spawn(async move {
                let _ = reply.send(json!({"type": "transcribing", "on": true}));
                let r = engine::transcribe(&e, wav).await;
                let _ = reply.send(json!({"type": "transcribing", "on": false}));
                match r {
                    Ok(t) if !t.trim().is_empty() => {
                        let _ = reply.send(json!({"type": "heard", "text": t}));
                        engine::submit(e, t, "phone").await;
                    }
                    Ok(_) => {
                        let _ = reply.send(json!({"type": "error", "text": "I didn't catch that. Try again."}));
                    }
                    Err(err) => {
                        let cfg = e.cfg.read().clone();
                        let _ = reply.send(json!({"type": "error", "text": engine::friendly_stt(&err.to_string(), &cfg)}));
                    }
                }
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_tokens() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
    }

    #[test]
    fn makes_qr() {
        let svg = qr_svg("breakpoint://pair?h=192.168.1.5&p=47821&t=x&f=y&n=PC").unwrap();
        assert!(svg.starts_with("<?xml") || svg.contains("<svg"));
    }
}
