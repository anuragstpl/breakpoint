//! Always-listening voice. The microphone runs on its own thread; a voice-activity detector with an
//! adaptive noise floor cuts the stream into utterances, which go to speech-to-text as 16 kHz WAV.
//! When the microphone disappears (unplugged, sleep), it keeps trying and comes back by itself.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 16_000;
const FRAME: usize = 480; // 30 ms
const START_FRAMES: usize = 3; // 90 ms of voice starts an utterance
const PREROLL_FRAMES: usize = 10; // keep 300 ms before the start
const END_SILENCE: Duration = Duration::from_millis(800);
const MIN_VOICE: Duration = Duration::from_millis(350);
const MAX_UTTERANCE: Duration = Duration::from_secs(30);

pub type OnLevel = Arc<dyn Fn(f32, bool) + Send + Sync>;
pub type OnUtterance = Arc<dyn Fn(Vec<u8>) + Send + Sync>;
pub type OnState = Arc<dyn Fn(&str) + Send + Sync>;

pub struct Voice {
    pub muted: AtomicBool,
    /// Push-to-talk: take the next utterance only.
    pub armed: AtomicBool,
    pub push_mode: AtomicBool,
    /// While the app speaks a reply, don't listen to it.
    pub suppressed_until: Mutex<Option<Instant>>,
    pub sensitivity: Mutex<f32>,
    pub listening: AtomicBool,
}

impl Voice {
    pub fn new(muted: bool, push: bool, sensitivity: f32) -> Arc<Self> {
        Arc::new(Self {
            muted: AtomicBool::new(muted),
            armed: AtomicBool::new(false),
            push_mode: AtomicBool::new(push),
            suppressed_until: Mutex::new(None),
            sensitivity: Mutex::new(sensitivity.clamp(0.0, 1.0)),
            listening: AtomicBool::new(false),
        })
    }

    pub fn suppress(&self, d: Duration) {
        *self.suppressed_until.lock() = Some(Instant::now() + d);
    }

    fn active(&self) -> bool {
        if self.muted.load(Ordering::SeqCst) {
            return false;
        }
        if let Some(t) = *self.suppressed_until.lock() {
            if Instant::now() < t {
                return false;
            }
        }
        !self.push_mode.load(Ordering::SeqCst) || self.armed.load(Ordering::SeqCst)
    }

    /// Start the microphone thread. It runs for the life of the app.
    pub fn start(self: &Arc<Self>, on_level: OnLevel, on_utt: OnUtterance, on_state: OnState) {
        let me = self.clone();
        std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || loop {
                if me.muted.load(Ordering::SeqCst) {
                    me.listening.store(false, Ordering::SeqCst);
                    on_state("muted");
                    while me.muted.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
                match me.run_device(&on_level, &on_utt, &on_state) {
                    Ok(()) => {}
                    Err(e) => {
                        me.listening.store(false, Ordering::SeqCst);
                        log::warn!("microphone: {e}");
                        on_state("no-mic");
                        std::thread::sleep(Duration::from_secs(3));
                    }
                }
            })
            .expect("voice thread");
    }

    fn run_device(&self, on_level: &OnLevel, on_utt: &OnUtterance, on_state: &OnState) -> anyhow::Result<()> {
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or_else(|| anyhow::anyhow!("no microphone"))?;
        let dev_name = device.name().unwrap_or_default();
        let supported = device.default_input_config()?;
        let channels = supported.channels() as usize;
        let in_rate = supported.sample_rate().0;
        let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(64);
        let err_flag = Arc::new(AtomicBool::new(false));
        let ef = err_flag.clone();
        let err_fn = move |e: cpal::StreamError| {
            log::warn!("audio stream error: {e}");
            ef.store(true, Ordering::SeqCst);
        };
        let cfg: cpal::StreamConfig = supported.clone().into();
        let mono = move |data: &[f32]| -> Vec<f32> {
            data.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32).collect()
        };
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                let tx = tx.clone();
                device.build_input_stream(&cfg, move |d: &[f32], _| { let _ = tx.try_send(mono(d)); }, err_fn, None)?
            }
            cpal::SampleFormat::I16 => {
                let tx = tx.clone();
                device.build_input_stream(
                    &cfg,
                    move |d: &[i16], _| {
                        let f: Vec<f32> = d.iter().map(|s| *s as f32 / 32768.0).collect();
                        let _ = tx.try_send(mono(&f));
                    },
                    err_fn,
                    None,
                )?
            }
            cpal::SampleFormat::U16 => {
                let tx = tx.clone();
                device.build_input_stream(
                    &cfg,
                    move |d: &[u16], _| {
                        let f: Vec<f32> = d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0).collect();
                        let _ = tx.try_send(mono(&f));
                    },
                    err_fn,
                    None,
                )?
            }
            other => anyhow::bail!("unsupported sample format {other:?}"),
        };
        stream.play()?;
        drop(tx);
        log::info!("listening on {dev_name} ({in_rate} Hz, {channels} ch)");
        self.listening.store(true, Ordering::SeqCst);
        on_state("listening");

        let mut resampler = Resampler::new(in_rate, RATE);
        let mut pending: Vec<f32> = Vec::new();
        let mut vad = Vad::default();
        let mut last_level = Instant::now();
        loop {
            if err_flag.load(Ordering::SeqCst) {
                anyhow::bail!("microphone stopped");
            }
            if self.muted.load(Ordering::SeqCst) {
                on_level(0.0, false); // nothing more comes while muted: don't leave "speaking" behind
                return Ok(());
            }
            let chunk = match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(c) => c,
                Err(mpsc::RecvTimeoutError::Timeout) => anyhow::bail!("microphone sends no sound"),
                Err(_) => anyhow::bail!("microphone stopped"),
            };
            pending.extend(resampler.push(&chunk));
            while pending.len() >= FRAME {
                let frame: Vec<f32> = pending.drain(..FRAME).collect();
                let active = self.active();
                let sens = *self.sensitivity.lock();
                let (rms, event) = vad.push(&frame, active, sens);
                if last_level.elapsed() > Duration::from_millis(60) {
                    on_level((rms * 12.0).min(1.0), vad.in_speech);
                    last_level = Instant::now();
                }
                if let Some(samples) = event {
                    self.armed.store(false, Ordering::SeqCst);
                    on_utt(wav(&samples));
                }
            }
        }
    }
}

struct Resampler {
    ratio: f64,
    pos: f64,
    last: f32,
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        Self { ratio: from as f64 / to as f64, pos: 0.0, last: 0.0 }
    }
    /// Linear interpolation; fine for speech.
    fn push(&mut self, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity((input.len() as f64 / self.ratio) as usize + 1);
        let get = |i: isize, last: f32| if i < 0 { last } else { input[i as usize] };
        while self.pos < input.len() as f64 {
            let i = self.pos.floor() as isize;
            let frac = (self.pos - i as f64) as f32;
            let a = get(i - 1, self.last);
            let b = get(i, self.last);
            out.push(a + (b - a) * frac);
            self.pos += self.ratio;
        }
        self.pos -= input.len() as f64;
        if let Some(l) = input.last() {
            self.last = *l;
        }
        out
    }
}

#[derive(Default)]
struct Vad {
    floor: f32,
    in_speech: bool,
    voiced_run: usize,
    preroll: std::collections::VecDeque<Vec<f32>>,
    buf: Vec<f32>,
    voice_time: Duration,
    started: Option<Instant>,
    last_voice: Option<Instant>,
}

impl Vad {
    /// Returns the frame's loudness and, when an utterance ends, its samples.
    fn push(&mut self, frame: &[f32], active: bool, sensitivity: f32) -> (f32, Option<Vec<f32>>) {
        let rms = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
        if self.floor == 0.0 {
            self.floor = rms.max(0.002);
        }
        // Sensitivity 0..1: how far above the room noise speech must be.
        let factor = 4.5 - 2.8 * sensitivity;
        let min_abs = 0.012 - 0.008 * sensitivity;
        let threshold = (self.floor * factor).max(min_abs);
        let voiced = rms > threshold;
        if !self.in_speech {
            self.floor = if rms < self.floor { self.floor * 0.9 + rms * 0.1 } else { self.floor * 0.995 + rms * 0.005 };
            self.floor = self.floor.clamp(0.0008, 0.08);
            self.preroll.push_back(frame.to_vec());
            if self.preroll.len() > PREROLL_FRAMES {
                self.preroll.pop_front();
            }
            if !active {
                self.voiced_run = 0;
                return (rms, None);
            }
            self.voiced_run = if voiced { self.voiced_run + 1 } else { 0 };
            if self.voiced_run >= START_FRAMES {
                self.in_speech = true;
                self.buf = self.preroll.drain(..).flatten().collect();
                self.started = Some(Instant::now());
                self.last_voice = Some(Instant::now());
                self.voice_time = Duration::from_millis(30 * START_FRAMES as u64);
            }
            return (rms, None);
        }
        self.buf.extend_from_slice(frame);
        let now = Instant::now();
        if voiced {
            self.last_voice = Some(now);
            self.voice_time += Duration::from_millis(30);
        }
        let silent_for = self.last_voice.map(|t| now - t).unwrap_or_default();
        let long = self.started.map(|t| now - t > MAX_UTTERANCE).unwrap_or(false);
        if silent_for >= END_SILENCE || long || !active {
            self.in_speech = false;
            self.voiced_run = 0;
            let samples = std::mem::take(&mut self.buf);
            if self.voice_time >= MIN_VOICE && active {
                return (rms, Some(samples));
            }
        }
        (rms, None)
    }
}

/// 16-bit mono PCM WAV.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// Speak a reply aloud with the OS voice. Returns roughly how long it will take.
pub fn speak(text: &str) -> Duration {
    let text: String = text.chars().filter(|c| !matches!(c, '*' | '#' | '`' | '"' | '\'')).take(400).collect();
    let estimate = Duration::from_millis(600 + text.split_whitespace().count() as u64 * 380);
    #[cfg(windows)]
    {
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Rate = 1; $s.Speak('{}')",
            text.replace('\'', "''")
        );
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        crate::util::no_window(&mut cmd);
        let _ = cmd.spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("say").arg(&text).spawn();
    }
    // Linux: speech-dispatcher if present, else eSpeak NG / eSpeak.
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let ok = std::process::Command::new("spd-say").arg(&text).spawn().is_ok();
        if !ok && std::process::Command::new("espeak-ng").arg(&text).spawn().is_err() {
            let _ = std::process::Command::new("espeak").arg(&text).spawn();
        }
    }
    estimate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header() {
        let w = wav(&[0.0; 160]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 320);
    }

    #[test]
    fn resamples() {
        let mut r = Resampler::new(48_000, 16_000);
        let out = r.push(&vec![0.5; 4800]);
        assert!((out.len() as i32 - 1600).abs() <= 1);
    }

    #[test]
    fn detects_speech() {
        let mut v = Vad::default();
        let quiet = vec![0.001f32; FRAME];
        let loud: Vec<f32> = (0..FRAME).map(|i| if i % 2 == 0 { 0.2 } else { -0.2 }).collect();
        for _ in 0..20 {
            assert!(v.push(&quiet, true, 0.5).1.is_none());
        }
        for _ in 0..30 {
            v.push(&loud, true, 0.5);
        }
        assert!(v.in_speech);
        let mut got = None;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(25));
            if let (_, Some(s)) = v.push(&quiet, true, 0.5) {
                got = Some(s);
                break;
            }
        }
        assert!(got.is_some());
    }
}
