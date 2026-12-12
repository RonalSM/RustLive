//! TTS del chat con la API de StreamElements (`/kappa/v2/speech`).
//!
//! El token JWT vive únicamente en `%APPDATA%\RustLive\config.json` y se envía
//! como `Authorization: Bearer <token>` hacia `api.streamelements.com`.

use crate::config::TtsSettings;
use crate::i18n::tr;
use crate::twitch::http::{self, Body};
use anyhow::{Context, Result, bail};
use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_QUEUE: usize = 20;

pub const VOICES: &[(&str, &str)] = &[
    ("Mia", "Mia (ES-MX)"),
    ("Miguel", "Miguel (ES-US)"),
    ("Penelope", "Penelope (ES-US)"),
    ("Enrique", "Enrique (ES-ES)"),
    ("Conchita", "Conchita (ES-ES)"),
    ("es-ES-Standard-A", "Google (ES-ES)"),
    ("Brian", "Brian (EN-GB)"),
    ("Emma", "Emma (EN-GB)"),
    ("Amy", "Amy (EN-GB)"),
    ("Matthew", "Matthew (EN-US)"),
    ("Joanna", "Joanna (EN-US)"),
    ("Justin", "Justin (EN-US)"),
    ("Joey", "Joey (EN-US)"),
];

struct SpeakJob {
    text: String,
    voice: String,
    jwt: String,
    volume: f32,
}

pub struct TtsEngine {
    settings: Mutex<TtsSettings>,
    queue: Mutex<VecDeque<SpeakJob>>,
    wake: Condvar,
    skip: Arc<AtomicBool>,
    closed: AtomicBool,
}

impl TtsEngine {
    pub fn new(settings: TtsSettings) -> Arc<Self> {
        let engine = Arc::new(Self {
            settings: Mutex::new(settings),
            queue: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            skip: Arc::new(AtomicBool::new(false)),
            closed: AtomicBool::new(false),
        });
        if !cfg!(test) {
            let worker = Arc::clone(&engine);
            let _ = std::thread::Builder::new().name("rustlive-tts".into()).spawn(move || worker.run());
        }
        engine
    }

    pub fn update_settings(&self, settings: TtsSettings) {
        *self.settings.lock() = settings;
    }

    pub fn enqueue_chat(&self, author: &str, text: &str) {
        let settings = self.settings.lock().clone();
        let Some(formatted) = format_message(&settings, author, text) else {
            return;
        };
        self.push_job(SpeakJob {
            text: formatted,
            voice: if settings.voice.trim().is_empty() { "Mia".into() } else { settings.voice },
            jwt: settings.jwt_token,
            volume: settings.volume,
        });
    }

    pub fn speak_now(&self, settings: TtsSettings, text: String) -> Result<()> {
        let jwt = settings.jwt_token.trim();
        if jwt.is_empty() {
            bail!("{}", tr("Falta el token JWT de StreamElements.", "Missing StreamElements JWT token."));
        }
        let voice = if settings.voice.trim().is_empty() { "Mia" } else { settings.voice.trim() };
        let audio = synthesize(jwt, voice, &text)?;
        play_bytes(&audio, settings.volume, &self.skip)
    }

    pub fn skip(&self) {
        self.skip.store(true, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.queue.lock().clear();
        self.skip();
    }

    fn push_job(&self, job: SpeakJob) {
        let mut q = self.queue.lock();
        if q.len() >= MAX_QUEUE {
            q.pop_front();
        }
        q.push_back(job);
        self.wake.notify_one();
    }

    fn run(&self) {
        while !self.closed.load(Ordering::Relaxed) {
            let job = {
                let mut q = self.queue.lock();
                while q.is_empty() && !self.closed.load(Ordering::Relaxed) {
                    self.wake.wait(&mut q);
                }
                q.pop_front()
            };
            let Some(job) = job else { break };
            self.skip.store(false, Ordering::Relaxed);
            match synthesize(&job.jwt, &job.voice, &job.text) {
                Ok(bytes) => {
                    if let Err(e) = play_bytes(&bytes, job.volume, &self.skip) {
                        log::warn!("TTS reproducción: {e:#}");
                    }
                }
                Err(e) => {
                    log::warn!("TTS síntesis: {e:#}");
                }
            }
        }
    }
}

impl Drop for TtsEngine {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        self.skip.store(true, Ordering::Relaxed);
        self.wake.notify_all();
    }
}

fn play_bytes(bytes: &[u8], volume: f32, stop: &AtomicBool) -> Result<()> {
    let mut tmp = tempfile::Builder::new().prefix("rustlive-tts-").suffix(".mp3").tempfile()?;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    platform::audio::play_audio_file(tmp.path(), volume, stop).map_err(|e| anyhow::anyhow!("{e}"))
}

pub fn synthesize(token: &str, voice: &str, text: &str) -> Result<Vec<u8>> {
    let key = resolve_speech_key(token);
    if key.is_empty() {
        bail!("{}", tr("Falta el token JWT de StreamElements.", "Missing StreamElements JWT token."));
    }
    let url = format!(
        "https://api.streamelements.com/kappa/v2/speech?voice={}&text={}&key={}",
        percent_encode(voice.trim()),
        percent_encode(text.trim()),
        percent_encode(&key),
    );
    let resp = http::request("GET", &url, &[("Accept", "*/*")], Body::None)
        .context(tr("Error al conectar con StreamElements", "Failed to connect to StreamElements"))?;
    if !resp.ok() {
        bail!("StreamElements ({}): {}", resp.status, resp.error_message());
    }
    if resp.body.is_empty() {
        bail!("{}", tr("StreamElements devolvió un audio vacío.", "StreamElements returned empty audio."));
    }
    Ok(resp.body)
}

/// StreamElements `/kappa/v2/speech` espera el Overlay Token en `?key=`. Si el
/// usuario pega su JWT completo, su payload contiene `"authToken"`, que es ese token.
pub fn resolve_speech_key(token: &str) -> String {
    let trimmed = token.trim();
    let mut parts = trimmed.split('.');
    if let (Some(_header), Some(payload), Some(_sig), None) = (parts.next(), parts.next(), parts.next(), parts.next())
        && let Some(bytes) = base64url_decode(payload)
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Some(auth_token) = val.get("authToken").and_then(|v| v.as_str())
        && !auth_token.trim().is_empty()
    {
        return auth_token.trim().to_string();
    }
    trimmed.to_string()
}

fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub fn format_message(settings: &TtsSettings, author: &str, text: &str) -> Option<String> {
    if !settings.enabled || settings.jwt_token.trim().is_empty() {
        return None;
    }
    let cleaned = strip_urls(text);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }

    let prefix = settings.prefix.trim();
    let body = if !prefix.is_empty() {
        let lower_t = trimmed.to_lowercase();
        let lower_p = prefix.to_lowercase();
        if !lower_t.starts_with(&lower_p) {
            return None;
        }
        let rest = trimmed[prefix.len()..].trim_start();
        if rest.is_empty() {
            return None;
        }
        rest
    } else if settings.ignore_commands && trimmed.starts_with('!') {
        return None;
    } else {
        trimmed
    };

    let limit = settings.max_chars.clamp(20, 500);
    let body: String = body.chars().take(limit).collect();
    let body = body.trim();
    if body.is_empty() {
        return None;
    }

    if settings.read_author && !author.trim().is_empty() {
        let connector = if crate::i18n::is_english() { "says" } else { "dice" };
        Some(format!("{} {connector}: {body}", author.trim()))
    } else {
        Some(body.to_string())
    }
}

fn strip_urls(text: &str) -> String {
    text.split_whitespace()
        .filter(|w| !w.starts_with("http://") && !w.starts_with("https://"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_settings() -> TtsSettings {
        TtsSettings {
            enabled: true,
            jwt_token: "test-jwt".into(),
            voice: "Mia".into(),
            volume: 0.8,
            prefix: String::new(),
            read_author: true,
            max_chars: 250,
            ignore_commands: true,
        }
    }

    #[test]
    fn disabled_or_missing_jwt_returns_none() {
        let mut s = active_settings();
        s.enabled = false;
        assert_eq!(format_message(&s, "ronal", "hola"), None);
        s.enabled = true;
        s.jwt_token.clear();
        assert_eq!(format_message(&s, "ronal", "hola"), None);
    }

    #[test]
    fn commands_prefix_and_urls_are_handled() {
        let mut s = active_settings();
        assert_eq!(format_message(&s, "ronal", "!sr link"), None);
        assert_eq!(format_message(&s, "ronal", "mira https://example.com hola"), Some("ronal dice: mira hola".into()));
        assert_eq!(format_message(&s, "ronal", "https://example.com"), None);

        s.prefix = "!tts".into();
        assert_eq!(format_message(&s, "ronal", "hola sin prefijo"), None);
        assert_eq!(format_message(&s, "ronal", "!TTS buenas tardes"), Some("ronal dice: buenas tardes".into()));
    }

    #[test]
    fn truncates_and_percent_encodes() {
        let mut s = active_settings();
        s.read_author = false;
        s.max_chars = 20;
        let msg = format_message(&s, "ronal", "1234567890123456789012345").unwrap();
        assert_eq!(msg.chars().count(), 20);
        assert_eq!(percent_encode("hola mundo!"), "hola%20mundo%21");
    }

    #[test]
    fn resolves_auth_token_from_jwt_and_keeps_raw_key() {
        // Payload {"authToken":"dummyKey123"} en base64url: eyJhdXRoVG9rZW4iOiJkdW1teUtleTEyMyJ9
        let dummy_jwt = "eyJhbGciOiJIUzI1NiJ9.eyJhdXRoVG9rZW4iOiJkdW1teUtleTEyMyJ9.sig";
        assert_eq!(resolve_speech_key(dummy_jwt), "dummyKey123");
        assert_eq!(resolve_speech_key("  rawOverlayKey  "), "rawOverlayKey");
    }
}
