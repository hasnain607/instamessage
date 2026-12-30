use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde::Serialize;
use tauri::Emitter;

use crate::models::{self, ModelFile, VAD_FILE};

pub(crate) const SAMPLE_RATE: u32 = 16_000;
pub(crate) const MAX_AUDIO_SECONDS: usize = 600;
pub(crate) const MAX_PCM_BYTES: usize = SAMPLE_RATE as usize * 2 * MAX_AUDIO_SECONDS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Transcript {
    pub text: String,
    pub lang: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TranscriptionProgress {
    pub request_id: String,
    pub stage: String,
    pub percent: Option<u8>,
}

pub(crate) fn validate_pcm_bytes_len(len: usize) -> Result<(), String> {
    if len == 0 {
        return Err("No audio data received.".to_string());
    }
    if !len.is_multiple_of(2) {
        return Err("Invalid audio data: odd byte length.".to_string());
    }
    if len > MAX_PCM_BYTES {
        return Err("Audio is too long (max 10 minutes).".to_string());
    }
    Ok(())
}

pub(crate) fn decode_pcm_s16le(bytes: &[u8]) -> Result<Vec<f32>, String> {
    validate_pcm_bytes_len(bytes.len())?;
    let mut samples = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        samples.push(i16::from_le_bytes(*pair) as f32 / 32768.0);
    }
    Ok(samples)
}

pub fn decode_pcm_base64(input: &str) -> Result<Vec<f32>, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(input.trim())
        .map_err(|e| format!("Invalid audio data: {e}"))?;
    decode_pcm_s16le(&bytes)
}

pub fn join_words(pieces: impl IntoIterator<Item = Vec<tinyasr::Word>>) -> String {
    let mut out = String::new();
    for piece in pieces {
        for word in piece {
            if !out.is_empty() && !word.join {
                out.push(' ');
            }
            out.push_str(&word.text);
        }
    }
    out
}

pub struct Engine {
    model_dir: PathBuf,
    lid: Option<tinyasr::lid::Model>,
    asr: Option<(String, tinyasr::Models)>,
}

impl Engine {
    pub fn new(model_dir: PathBuf) -> Self {
        Self {
            model_dir,
            lid: None,
            asr: None,
        }
    }

    fn ensure_download(
        &self,
        file: &ModelFile,
        progress: &mut dyn FnMut(&str, Option<u8>),
    ) -> Result<PathBuf, String> {
        models::ensure_model_file(&self.model_dir, file, &mut |percent| {
            progress("download", percent);
        })
    }

    fn ensure_lid(
        &mut self,
        vad_path: &std::path::Path,
        progress: &mut dyn FnMut(&str, Option<u8>),
    ) -> Result<(), String> {
        if self.lid.is_some() {
            return Ok(());
        }
        let lid_path = self.ensure_download(&models::LID_FILE, progress)?;
        let vad_bytes =
            std::fs::read(vad_path).map_err(|e| format!("Failed to read VAD model: {e}"))?;
        let lid_bytes = std::fs::read(&lid_path)
            .map_err(|e| format!("Failed to read language detector: {e}"))?;
        let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes)
            .map_err(|e| format!("Failed to load language detector: {e}"))?;
        lid.set_vad(&vad_bytes)
            .map_err(|e| format!("Failed to initialise language detector: {e}"))?;
        self.lid = Some(lid);
        Ok(())
    }

    pub fn transcribe(
        &mut self,
        pcm: Vec<f32>,
        progress: &mut dyn FnMut(&str, Option<u8>),
    ) -> Result<Transcript, String> {
        if pcm.is_empty() {
            return Err("No audio data received.".to_string());
        }

        let vad_path = self.ensure_download(&VAD_FILE, progress)?;
        self.ensure_lid(&vad_path, progress)?;

        let lang = self
            .lid
            .as_ref()
            .and_then(|lid| lid.detect(&pcm, &["en", "hi", "ur"]))
            .map(|(lang, _)| lang)
            .unwrap_or_else(|| "en".to_string());

        let model_file = models::asr_model_for_lang(&lang);
        let asr_path = self.ensure_download(model_file, progress)?;

        let needs_load = match &self.asr {
            Some((name, _)) => name != model_file.name,
            None => true,
        };
        if needs_load {
            self.asr = None;
            let mut loaded = tinyasr::Models::load_file(&asr_path, &vad_path)
                .map_err(|e| format!("Failed to load speech model: {e}"))?;
            let threads = std::thread::available_parallelism()
                .map(|n| n.get().min(4))
                .unwrap_or(1);
            loaded.set_threads(threads);
            self.asr = Some((model_file.name.to_string(), loaded));
        }

        let (_, loaded) = self
            .asr
            .as_ref()
            .ok_or_else(|| "Speech model is not loaded.".to_string())?;
        progress("transcribe", None);
        let mut transcription = tinyasr::Transcription::new(loaded, &lang, tinyasr::DEFAULT_BEAM)?;
        transcription.push(&pcm);
        transcription.finish();
        let lang_out = transcription.lang().to_string();
        let text = join_words(&mut transcription);
        if text.trim().is_empty() {
            return Err("No speech detected in this voice note.".to_string());
        }
        Ok(Transcript {
            text,
            lang: lang_out,
        })
    }
}

#[derive(Clone)]
pub struct VoiceState {
    pub engine: Arc<Mutex<Engine>>,
}

impl VoiceState {
    pub fn new(model_dir: PathBuf) -> Self {
        Self {
            engine: Arc::new(Mutex::new(Engine::new(model_dir))),
        }
    }
}

#[tauri::command]
pub async fn transcribe_audio(
    app: tauri::AppHandle,
    state: tauri::State<'_, VoiceState>,
    request_id: String,
    pcm_base64: String,
) -> Result<Transcript, String> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let pcm = decode_pcm_base64(&pcm_base64)?;
        let mut guard = engine
            .lock()
            .map_err(|_| "Transcription engine is unavailable.".to_string())?;
        guard.transcribe(pcm, &mut |stage, percent| {
            let _ = app.emit(
                "transcription-progress",
                TranscriptionProgress {
                    request_id: request_id.clone(),
                    stage: stage.to_string(),
                    percent,
                },
            );
        })
    })
    .await
    .map_err(|e| format!("Transcription task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_base64_and_odd_bytes() {
        assert!(decode_pcm_base64("!!!not base64!!!").is_err());
        let odd = base64::engine::general_purpose::STANDARD.encode([0u8, 1, 2]);
        assert!(decode_pcm_base64(&odd).is_err());
    }

    #[test]
    fn rejects_empty_and_over_limit_pcm() {
        assert!(validate_pcm_bytes_len(0).is_err());
        assert!(validate_pcm_bytes_len(1).is_err());
        assert!(validate_pcm_bytes_len(MAX_PCM_BYTES).is_ok());
        let err = validate_pcm_bytes_len(MAX_PCM_BYTES + 2).unwrap_err();
        assert!(err.contains("10 minutes"), "{err}");
    }

    #[test]
    fn decodes_little_endian_samples() {
        let mut bytes = Vec::new();
        for sample in [0i16, 16384, -32768, 32767] {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        let pcm = decode_pcm_s16le(&bytes).unwrap();
        assert_eq!(pcm.len(), 4);
        assert_eq!(pcm[0], 0.0);
        assert_eq!(pcm[1], 0.5);
        assert_eq!(pcm[2], -1.0);
        assert!((pcm[3] - 32767.0 / 32768.0).abs() < 1e-6);
    }

    #[test]
    fn joins_words_respecting_join_flag() {
        let word = |text: &str, join: bool| tinyasr::Word {
            text: text.to_string(),
            start: 0.0,
            end: 0.0,
            join,
        };
        let pieces = vec![
            vec![word("Hello", false), word(",", true), word("world", false)],
            vec![word("!", true)],
        ];
        assert_eq!(join_words(pieces), "Hello, world!");
        assert_eq!(join_words(Vec::<Vec<tinyasr::Word>>::new()), "");
    }
}
