//! The link to the paired computer: TLS pinned to the certificate fingerprint from the pairing QR code, then
//! a WebSocket. Messages from the computer go to the UI as `remote` events; the connection comes back by
//! itself when Wi-Fi drops.

use crate::store::Pairing;
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
pub struct Remote {
    out: Mutex<Option<mpsc::UnboundedSender<String>>>,
    generation: AtomicU64,
    pub connected: AtomicBool,
}

impl Remote {
    /// Connect to `pairing`, and keep reconnecting until `disconnect` or a new pairing.
    pub fn connect(self: &Arc<Self>, app: AppHandle, pairing: Pairing) {
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut wait = 1u64;
            while me.generation.load(Ordering::SeqCst) == gen {
                let _ = app.emit("remote", json!({"type": "connecting", "name": pairing.name}));
                let started = std::time::Instant::now();
                let r = me.session(&app, &pairing, gen).await;
                me.connected.store(false, Ordering::SeqCst);
                *me.out.lock() = None;
                if me.generation.load(Ordering::SeqCst) != gen {
                    break;
                }
                let why = match &r {
                    Ok(()) => "Disconnected.".to_string(),
                    Err(e) => friendly(&format!("{e:#}"), &pairing),
                };
                let _ = app.emit("remote", json!({"type": "disconnected", "error": why}));
                if started.elapsed() > Duration::from_secs(30) {
                    wait = 1;
                }
                tokio::time::sleep(Duration::from_secs(wait)).await;
                wait = (wait * 2).min(20);
            }
        });
    }

    pub fn disconnect(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = self.out.lock().take() {
            let _ = tx.send(String::new());
        }
        self.connected.store(false, Ordering::SeqCst);
    }

    pub fn send(&self, v: &Value) -> anyhow::Result<()> {
        let g = self.out.lock();
        let tx = g.as_ref().ok_or_else(|| anyhow::anyhow!("Not connected to your computer."))?;
        tx.send(v.to_string()).map_err(|_| anyhow::anyhow!("Not connected to your computer."))
    }

    async fn session(&self, app: &AppHandle, p: &Pairing, gen: u64) -> anyhow::Result<()> {
        let ws = open(p).await?;
        let (mut sink, mut stream) = ws.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        *self.out.lock() = Some(tx);
        self.connected.store(true, Ordering::SeqCst);
        loop {
            tokio::select! {
                m = stream.next() => {
                    let Some(m) = m else { break };
                    match m? {
                        Message::Text(t) => {
                            if let Ok(v) = serde_json::from_str::<Value>(&t) {
                                if v["type"] == "hello" {
                                    let _ = app.emit("remote", json!({"type": "connected"}));
                                }
                                let _ = app.emit("remote", v);
                            }
                        }
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                out = rx.recv() => {
                    match out {
                        Some(s) if !s.is_empty() => sink.send(Message::text(s)).await?,
                        _ => {
                            let _ = sink.send(Message::Close(None)).await;
                            break;
                        }
                    }
                }
            }
            if self.generation.load(Ordering::SeqCst) != gen {
                let _ = sink.send(Message::Close(None)).await;
                break;
            }
        }
        Ok(())
    }
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Open the encrypted WebSocket to the paired computer, trusting only its pinned certificate.
pub async fn open(p: &Pairing) -> anyhow::Result<Ws> {
    let provider = Arc::new(crypto());
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pin { fingerprint: p.fingerprint.to_lowercase(), provider }))
        .with_no_client_auth();
    let mut url = url::Url::parse(&format!("wss://{}:{}/", host_for_url(&p.host), p.port))?;
    url.query_pairs_mut().append_pair("t", &p.token);
    let connector = tokio_tungstenite::Connector::Rustls(Arc::new(cfg));
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(8),
        tokio_tungstenite::connect_async_tls_with_config(url.as_str(), None, false, Some(connector)),
    )
    .await
    .map_err(|_| anyhow::anyhow!("timed out"))??;
    Ok(ws)
}

fn host_for_url(h: &str) -> String {
    if h.contains(':') && !h.starts_with('[') {
        format!("[{h}]")
    } else {
        h.to_string()
    }
}

fn friendly(e: &str, p: &Pairing) -> String {
    let l = e.to_lowercase();
    if l.contains("401") || l.contains("unauthorized") || l.contains("not accepted") {
        format!("{} no longer accepts this phone. Scan the new pairing code in Breakpoint → Settings → Phone app.", p.name)
    } else if l.contains("doesn't match") || l.contains("certificate") {
        format!("This isn't the computer you paired with ({}). Pair again.", p.name)
    } else if l.contains("timed out") || l.contains("refused") || l.contains("unreachable") || l.contains("os error") {
        format!("Can't reach {}. Check it's on, Breakpoint is running with the phone app turned on, and you're on the same Wi-Fi.", p.name)
    } else {
        format!("Lost the connection to {}.", p.name)
    }
}

#[allow(deprecated)]
fn crypto() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Trust exactly the certificate whose SHA-256 the pairing code carries, and nothing else.
#[derive(Debug)]
struct Pin {
    fingerprint: String,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let got: String = Sha256::digest(end_entity.as_ref()).iter().map(|b| format!("{b:02x}")).collect();
        if got == self.fingerprint {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("certificate doesn't match the paired computer".into()))
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

    /// A stand-in for the desktop's server: the same TLS and token check, echoing what it receives.
    async fn server(token: &'static str) -> (u16, String) {
        let made = rcgen::generate_simple_self_signed(vec!["breakpoint.local".into()]).unwrap();
        let cert = made.cert.der().to_vec();
        let fp: String = Sha256::digest(&cert).iter().map(|b| format!("{b:02x}")).collect();
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(made.key_pair.serialize_der().into());
        let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(crypto()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.into()], key)
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (tcp, _) = listener.accept().await.unwrap();
                let acc = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(tls) = acc.accept(tcp).await else { return };
                    let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
                        if req.uri().query().unwrap_or("").contains(&format!("t={token}")) {
                            Ok(resp)
                        } else {
                            let mut r = ErrorResponse::new(None);
                            *r.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED;
                            Err(r)
                        }
                    };
                    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tls, check).await else { return };
                    while let Some(Ok(m)) = ws.next().await {
                        if m.is_text() {
                            let _ = ws.send(m).await;
                        }
                    }
                });
            }
        });
        (port, fp)
    }

    fn pairing(port: u16, token: &str, fingerprint: &str) -> Pairing {
        Pairing { host: "127.0.0.1".into(), port, token: token.into(), fingerprint: fingerprint.into(), name: "Test PC".into() }
    }

    #[tokio::test]
    async fn connects_to_the_paired_computer() {
        let (port, fp) = server("secret").await;
        let mut ws = open(&pairing(port, "secret", &fp)).await.expect("connects");
        ws.send(Message::text(r#"{"type":"submit","text":"hi"}"#)).await.unwrap();
        let back = ws.next().await.unwrap().unwrap();
        assert_eq!(back.to_text().unwrap(), r#"{"type":"submit","text":"hi"}"#);
    }

    #[tokio::test]
    async fn refuses_another_certificate() {
        let (port, _) = server("secret").await;
        let wrong = "0".repeat(64);
        let e = open(&pairing(port, "secret", &wrong)).await.unwrap_err().to_string();
        assert!(e.contains("doesn't match"), "{e}");
    }

    #[tokio::test]
    async fn needs_the_token() {
        let (port, fp) = server("secret").await;
        let e = open(&pairing(port, "guess", &fp)).await.unwrap_err().to_string();
        assert!(e.contains("401"), "{e}");
    }
}
