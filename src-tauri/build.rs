fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "transcribe_audio",
            "set_unread_count",
            "tts_speak",
            "tts_stop",
        ]),
    ))
    .expect("failed to run tauri-build");
}
