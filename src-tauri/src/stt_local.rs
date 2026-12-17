//! Speech to text on this computer with Whisper (whisper.cpp): free, offline, no key.
//! Models are downloaded once from Hugging Face into the app's data folder.

use parking_lot::Mutex;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

#[derive(Clone, Copy, Serialize)]
pub struct Model {
    pub id: &'static str,
    pub label: &'static str,
    pub size_mb: u32,
    pub note: &'static str,
}

pub const MODELS: &[Model] = &[
    Model { id: "tiny.en", label: "Tiny (English)", size_mb: 75, note: "Fastest. For slower PCs; less accurate." },
    Model { id: "base.en", label: "Base (English)", size_mb: 142, note: "Fast. Good for English commands." },
    Model { id: "base", label: "Base", size_mb: 142, note: "Fast. Any language." },
    Model { id: "small.en", label: "Small (English)", size_mb: 466, note: "More accurate, about 3× slower." },
    Model { id: "small", label: "Small", size_mb: 466, note: "More accurate, any language." },
    Model { id: "large-v3-turbo-q5_0", label: "Large v3 Turbo", size_mb: 547, note: "Most accurate. Slow without a strong CPU." },
];

pub const DEFAULT_MODEL: &str = "base.en";

fn known(id: &str) -> anyhow::Result<&'static Model> {
    MODELS.iter().find(|m| m.id == id).ok_or_else(|| anyhow::anyhow!("unknown Whisper model {id:?}"))
}

/// Large files: local (not roaming) app data on Windows, Application Support on macOS.
pub fn dir() -> PathBuf {
    if crate::config::env("HOME").is_some() {
        return crate::config::config_dir().join("models");
    }
    let Some(local) = dirs::data_local_dir() else { return crate::config::config_dir().join("models") };
    let dir = local.join("Breakpoint").join("models");
    // Models downloaded under the app's old name move over once.
    let old = local.join(crate::config::OLD_NAME).join("models");
    if !dir.exists() && old.exists() {
        let _ = std::fs::create_dir_all(local.join("Breakpoint"));
        match std::fs::rename(&old, &dir) {
            Ok(()) => {
                log::info!("moved Whisper models to {}", dir.display());
                let _ = std::fs::remove_dir(local.join(crate::config::OLD_NAME)); // only if now empty
            }
            Err(e) => log::warn!("couldn't move Whisper models: {e}"),
        }
    }
    dir
}

pub fn path(id: &str) -> PathBuf {
    dir().join(format!("ggml-{id}.bin"))
}

pub fn downloaded(id: &str) -> bool {
    std::fs::metadata(path(id)).map(|m| m.len() > 1_000_000).unwrap_or(false)
}

/// The downloaded model to use: the chosen one if present, else any downloaded one.
pub fn available(preferred: &str) -> Option<String> {
    let preferred = if preferred.trim().is_empty() { DEFAULT_MODEL } else { preferred.trim() };
    if downloaded(preferred) {
        return Some(preferred.to_string());
    }
    MODELS.iter().map(|m| m.id).find(|id| downloaded(id)).map(str::to_string)
}

/// Download a model, reporting (bytes so far, total) as it goes.
pub async fn download(id: &str, progress: impl Fn(u64, u64) + Send) -> anyhow::Result<()> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    let m = known(id)?;
    std::fs::create_dir_all(dir())?;
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{}.bin", m.id);
    let resp = reqwest::Client::builder().build()?.get(&url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("download failed: HTTP {}", resp.status());
    }
    let total = resp.content_length().unwrap_or(m.size_mb as u64 * 1_048_576);
    let part = path(id).with_extension("part");
    let mut file = tokio::fs::File::create(&part).await?;
    let mut done = 0u64;
    let mut last = 0u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        done += chunk.len() as u64;
        if done - last > 2_000_000 {
            last = done;
            progress(done, total);
        }
    }
    file.flush().await?;
    drop(file);
    std::fs::rename(&part, path(id))?;
    progress(total, total);
    Ok(())
}

pub fn remove(id: &str) -> anyhow::Result<()> {
    known(id)?;
    let mut cache = LOADED.lock();
    if cache.as_ref().map(|(m, _)| m == id).unwrap_or(false) {
        *cache = None;
    }
    if downloaded(id) {
        std::fs::remove_file(path(id))?;
    }
    Ok(())
}

static LOADED: Mutex<Option<(String, Arc<WhisperContext>)>> = Mutex::new(None);

fn context(id: &str) -> anyhow::Result<Arc<WhisperContext>> {
    let mut cache = LOADED.lock();
    if let Some((m, ctx)) = cache.as_ref() {
        if m == id {
            return Ok(ctx.clone());
        }
    }
    let p = path(id);
    let ctx = WhisperContext::new_with_params(&p, WhisperContextParameters::default())
        .map_err(|e| anyhow::anyhow!("couldn't load Whisper model {id}: {e}"))?;
    let ctx = Arc::new(ctx);
    *cache = Some((id.to_string(), ctx.clone()));
    Ok(ctx)
}

/// Load the model ahead of the first utterance, so the first command isn't slow.
pub fn warm(id: &str) {
    let id = id.to_string();
    std::thread::spawn(move || {
        if let Err(e) = context(&id) {
            log::warn!("{e}");
        }
    });
}

/// 16 kHz mono 16-bit WAV (as voice.rs makes it) to samples.
fn samples(wav: &[u8]) -> Vec<f32> {
    let data = if wav.len() > 44 && &wav[..4] == b"RIFF" { &wav[44..] } else { wav };
    data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect()
}

/// Transcribe one utterance. Blocking: call from a blocking thread.
pub fn transcribe(id: &str, wav: &[u8], language: &str, hint: &str) -> anyhow::Result<String> {
    let ctx = context(id)?;
    let mut audio = samples(wav);
    // Whisper wants at least a second of audio; pad short commands ("stop") with silence.
    if audio.len() < 16_000 + 1_600 {
        audio.resize(16_000 + 1_600, 0.0);
    }
    let mut state = ctx.create_state().map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let lang = language.trim().to_lowercase();
    let lang = if id.ends_with(".en") {
        "en".to_string()
    } else if lang.is_empty() {
        "auto".to_string()
    } else {
        lang
    };
    params.set_language(Some(&lang));
    params.set_n_threads(std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4));
    params.set_no_context(true);
    params.set_single_segment(true);
    params.set_no_timestamps(true);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_print_special(false);
    if !hint.is_empty() {
        params.set_initial_prompt(hint);
    }
    state.full(params, &audio).map_err(|e| anyhow::anyhow!("transcription failed: {e}"))?;
    let mut text = String::new();
    for seg in state.as_iter() {
        if let Ok(s) = seg.to_str_lossy() {
            text.push_str(&s);
        }
    }
    // Drop non-speech tags such as "[BLANK_AUDIO]" or "(music)".
    let tags = regex::Regex::new(r"\[[^\]]*\]|\([^)]*\)").unwrap();
    Ok(tags.replace_all(&text, "").split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wav() {
        let wav = crate::voice::wav(&[0.0, 0.5, -0.5]);
        let s = samples(&wav);
        assert_eq!(s.len(), 3);
        assert!((s[1] - 0.5).abs() < 0.001 && (s[2] + 0.5).abs() < 0.001);
    }
}

/// Manual check against a real model: BREAKPOINT_TEST_WAV=clip.wav cargo test -- --ignored real_model
#[cfg(test)]
mod real {
    #[test]
    #[ignore]
    fn real_model() {
        let wav = std::fs::read(std::env::var("BREAKPOINT_TEST_WAV").unwrap()).unwrap();
        let id = std::env::var("BREAKPOINT_TEST_MODEL").unwrap_or_else(|_| super::DEFAULT_MODEL.into());
        super::transcribe(&id, &wav, "", "Breakpoint, open, click, scroll, type.").unwrap(); // load + warm
        let t = std::time::Instant::now();
        let text = super::transcribe(&id, &wav, "", "Breakpoint, open, click, scroll, type.").unwrap();
        println!("TRANSCRIPT [{id}] {} ms: {text}", t.elapsed().as_millis());
    }
}
