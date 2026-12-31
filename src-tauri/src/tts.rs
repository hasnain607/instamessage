use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(target_os = "windows")]
use base64::Engine as _;

pub const MAX_TTS_CHARS: usize = 4000;

const POLL_INTERVAL: Duration = Duration::from_millis(50);

pub fn speech_lang(text: &str) -> &'static str {
    let is_arabic = |c: char| {
        matches!(
            c,
            '\u{0600}'..='\u{06FF}'
                | '\u{0750}'..='\u{077F}'
                | '\u{08A0}'..='\u{08FF}'
                | '\u{FB50}'..='\u{FDFF}'
                | '\u{FE70}'..='\u{FEFF}'
        )
    };
    let is_devanagari = |c: char| matches!(c, '\u{0900}'..='\u{097F}');
    if text.chars().any(is_arabic) {
        "ur"
    } else if text.chars().any(is_devanagari) {
        "hi"
    } else {
        "en"
    }
}

pub fn validate_tts_text(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("Nothing to read aloud.".to_string());
    }
    if text.chars().count() > MAX_TTS_CHARS {
        return Err("Text is too long (max 4000 characters).".to_string());
    }
    Ok(())
}

fn normalized_lang(lang: &str) -> &'static str {
    match lang {
        "hi" => "hi",
        "ur" => "ur",
        _ => "en",
    }
}

fn safe_arg(text: &str) -> String {
    format!(" {}", text.trim())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechPlan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[cfg(target_os = "linux")]
pub fn plan_linux(
    text: &str,
    lang: &str,
    probe: &dyn Fn(&str) -> bool,
) -> Result<SpeechPlan, String> {
    let lang = normalized_lang(lang);
    if probe("spd-say") {
        return Ok(SpeechPlan {
            program: "spd-say".to_string(),
            args: vec![
                "--wait".to_string(),
                "--language".to_string(),
                lang.to_string(),
                safe_arg(text),
            ],
            env: Vec::new(),
        });
    }
    if probe("espeak-ng") {
        return Ok(SpeechPlan {
            program: "espeak-ng".to_string(),
            args: vec!["-v".to_string(), lang.to_string(), safe_arg(text)],
            env: Vec::new(),
        });
    }
    Err("No speech engine found. Install speech-dispatcher (spd-say) or espeak-ng.".to_string())
}

#[cfg(target_os = "linux")]
fn in_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
const POWERSHELL_SCRIPT: &str = "$t=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($env:IM_TTS_TEXT)); Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak($t)";

pub fn plan_speech(text: &str, lang: &str) -> Result<SpeechPlan, String> {
    #[cfg(target_os = "linux")]
    {
        plan_linux(text, lang, &in_path)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = lang;
        Ok(SpeechPlan {
            program: "say".to_string(),
            args: vec![safe_arg(text)],
            env: Vec::new(),
        })
    }
    #[cfg(target_os = "windows")]
    {
        let _ = lang;
        Ok(SpeechPlan {
            program: "powershell".to_string(),
            args: vec![
                "-NoProfile".to_string(),
                "-NonInteractive".to_string(),
                "-Command".to_string(),
                POWERSHELL_SCRIPT.to_string(),
            ],
            env: vec![(
                "IM_TTS_TEXT".to_string(),
                base64::engine::general_purpose::STANDARD.encode(text.as_bytes()),
            )],
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (text, lang);
        Err("Read aloud is not supported on this platform.".to_string())
    }
}

#[derive(Default)]
struct TtsInner {
    next_id: u64,
    current: Option<(u64, Child)>,
}

impl Drop for TtsInner {
    fn drop(&mut self) {
        if let Some((_, mut child)) = self.current.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Clone, Default)]
pub struct TtsState {
    inner: Arc<Mutex<TtsInner>>,
}

fn speak_blocking(inner: &Arc<Mutex<TtsInner>>, text: &str) -> Result<(), String> {
    validate_tts_text(text)?;
    let lang = speech_lang(text);
    let plan = plan_speech(text, lang)?;

    let mut command = Command::new(&plan.program);
    command.args(&plan.args);
    for (key, value) in &plan.env {
        command.env(key, value);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }

    start_and_wait(inner, command)
}

fn start_and_wait(inner: &Arc<Mutex<TtsInner>>, mut command: Command) -> Result<(), String> {
    let child = command
        .spawn()
        .map_err(|e| format!("Failed to start speech engine: {e}"))?;

    let id = {
        let mut guard = inner
            .lock()
            .map_err(|_| "Speech state is unavailable.".to_string())?;
        if let Some((_, mut old)) = guard.current.take() {
            let _ = old.kill();
            let _ = old.wait();
        }
        guard.next_id += 1;
        let id = guard.next_id;
        guard.current = Some((id, child));
        id
    };

    wait_for_child(inner, id)
}

fn wait_for_child(inner: &Arc<Mutex<TtsInner>>, id: u64) -> Result<(), String> {
    loop {
        std::thread::sleep(POLL_INTERVAL);
        let mut guard = inner
            .lock()
            .map_err(|_| "Speech state is unavailable.".to_string())?;
        match guard.current.as_mut() {
            Some((current_id, child)) if *current_id == id => match child.try_wait() {
                Ok(Some(status)) => {
                    guard.current = None;
                    if status.success() {
                        return Ok(());
                    }
                    return Err(format!("Speech engine failed ({status})"));
                }
                Ok(None) => {}
                Err(e) => {
                    guard.current = None;
                    return Err(format!("Speech engine failed: {e}"));
                }
            },
            _ => return Ok(()),
        }
    }
}

fn stop_blocking(inner: &Arc<Mutex<TtsInner>>) -> Result<(), String> {
    let taken = {
        let mut guard = inner
            .lock()
            .map_err(|_| "Speech state is unavailable.".to_string())?;
        guard.current.take()
    };
    if let Some((_, mut child)) = taken {
        let _ = child.kill();
        let _ = child.wait();
    }
    Ok(())
}

#[tauri::command]
pub async fn tts_speak(state: tauri::State<'_, TtsState>, text: String) -> Result<(), String> {
    let inner = state.inner.clone();
    tauri::async_runtime::spawn_blocking(move || speak_blocking(&inner, &text))
        .await
        .map_err(|e| format!("Read aloud task failed: {e}"))?
}

#[tauri::command]
pub fn tts_stop(state: tauri::State<'_, TtsState>) -> Result<(), String> {
    stop_blocking(&state.inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_language_by_script() {
        assert_eq!(speech_lang("Hello there"), "en");
        assert_eq!(speech_lang("नमस्ते दोस्त"), "hi");
        assert_eq!(speech_lang("السلام علیکم"), "ur");
        assert_eq!(speech_lang("hello سلام"), "ur");
    }

    #[test]
    fn validates_text_length_and_empty() {
        assert!(validate_tts_text("   ").is_err());
        assert!(validate_tts_text("ok").is_ok());
        let long = "a".repeat(MAX_TTS_CHARS + 1);
        assert!(validate_tts_text(&long).is_err());
        assert!(validate_tts_text(&"a".repeat(MAX_TTS_CHARS)).is_ok());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_plan_prefers_spd_say_and_keeps_text_single_arg() {
        let plan = plan_linux("-rf && rm -rf /", "en", &|p| p == "spd-say").unwrap();
        assert_eq!(plan.program, "spd-say");
        assert_eq!(plan.args[0], "--wait");
        assert_eq!(plan.args[1], "--language");
        assert_eq!(plan.args[2], "en");
        assert_eq!(plan.args[3], " -rf && rm -rf /");
        assert_eq!(plan.args.len(), 4);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_plan_falls_back_to_espeak_and_errors_when_none() {
        let plan = plan_linux("नमस्ते", "hi", &|p| p == "espeak-ng").unwrap();
        assert_eq!(plan.program, "espeak-ng");
        assert_eq!(plan.args, vec!["-v", "hi", " नमस्ते"]);

        let err = plan_linux("hi", "en", &|_| false).unwrap_err();
        assert!(err.contains("speech-dispatcher"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn non_zero_engine_exit_is_reported_as_error() {
        let state = TtsState::default();
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "exit 7"]);
        let err = start_and_wait(&state.inner, command).unwrap_err();
        assert!(err.contains("Speech engine failed"), "{err}");
        assert!(err.contains('7'), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn zero_engine_exit_is_ok() {
        let state = TtsState::default();
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "exit 0"]);
        assert!(start_and_wait(&state.inner, command).is_ok());
    }
}
