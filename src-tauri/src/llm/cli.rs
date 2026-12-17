//! A model the user already pays for, through its vendor's CLI signed in with their account: Gemini CLI
//! and OpenCode. Each step writes the conversation and the newest screenshot to a temporary folder, runs
//! the CLI once, and reads the JSON reply back as tool calls.

use super::reply;
use super::{Event, Msg, ToolSpec, Tx};
use crate::providers::{Kind, ProviderInfo};
use base64::Engine;
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const TIMEOUT: Duration = Duration::from_secs(150);

#[derive(Clone)]
pub struct Cli {
    kind: Kind,
    exe: PathBuf,
    label: String,
    model: Option<String>,
}

impl Cli {
    pub fn new(info: ProviderInfo, model: Option<String>) -> anyhow::Result<Self> {
        let exe = crate::providers::find_exe(&info)
            .ok_or_else(|| anyhow::anyhow!("{} is not installed. Install it with: {}", info.exe, info.install))?;
        Ok(Self { kind: info.kind, exe, label: info.label.to_string(), model })
    }

    pub async fn stream(&self, system: &str, msgs: &[Msg], tools: &[ToolSpec], tx: Tx) -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("breakpoint-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir)?;
        let result = self.run(&dir, system, msgs, tools).await;
        let _ = std::fs::remove_dir_all(&dir);
        let text = result?;
        let p = reply::parse(&text);
        if !p.say.is_empty() {
            let _ = tx.send(Event::Text(p.say));
        }
        for c in p.calls {
            let _ = tx.send(Event::Call(c));
        }
        let _ = tx.send(Event::Done { finished: p.done });
        Ok(())
    }

    async fn run(&self, dir: &PathBuf, system: &str, msgs: &[Msg], tools: &[ToolSpec]) -> anyhow::Result<String> {
        let prompt = reply::render_prompt(system, msgs, tools);
        std::fs::write(dir.join("prompt.txt"), &prompt)?;
        let image = reply::newest_image(msgs);
        if let Some(b64) = &image {
            std::fs::write(dir.join("screen.jpg"), base64::engine::general_purpose::STANDARD.decode(b64.as_bytes())?)?;
        }
        let mut cmd = tokio::process::Command::new(&self.exe);
        match self.kind {
            Kind::GeminiCli => {
                let text = format!(
                    "Follow the instructions in @prompt.txt{}",
                    if image.is_some() { " The screen is @screen.jpg" } else { "" }
                );
                cmd.arg("-p").arg(text);
                if let Some(m) = &self.model {
                    cmd.arg("-m").arg(m);
                }
            }
            _ => {
                cmd.args(["run", "-f", "prompt.txt"]);
                if let Some(m) = &self.model {
                    cmd.arg("-m").arg(m);
                }
                if image.is_some() {
                    cmd.args(["-f", "screen.jpg"]);
                }
                cmd.args(["--", "Follow the instructions in the attached prompt.txt. The attached image is the screen."]);
            }
        }
        cmd.current_dir(dir)
            .env("NO_COLOR", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        crate::util::no_window_tokio(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| anyhow::anyhow!("could not start {}: {e}", self.label))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt.as_bytes()).await;
        }
        let out = tokio::time::timeout(TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| anyhow::anyhow!("{} gave no answer in {} s", self.label, TIMEOUT.as_secs()))??;
        if !out.status.success() {
            let err = String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr }).to_string();
            let tail: Vec<&str> = err.trim().lines().rev().take(3).collect();
            anyhow::bail!("{} failed: {}", self.label, tail.into_iter().rev().collect::<Vec<_>>().join(" | "));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

/// The models OpenCode has, as provider/model.
pub async fn opencode_models() -> anyhow::Result<Vec<String>> {
    let exe = which::which("opencode")?;
    let mut cmd = tokio::process::Command::new(exe);
    cmd.arg("models");
    crate::util::no_window_tokio(&mut cmd);
    let out = cmd.output().await?;
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_string()).filter(|l| l.contains('/')).collect())
}
