# InstaMessage

Unofficial desktop client for Instagram DMs, built with Rust and [Tauri v2](https://tauri.app).

> Not affiliated with, endorsed by, or connected to Meta or Instagram.

## Features

- Focused on DMs: the inbox, search, and profiles only. No feed, Explore, or Reels.
- Stays logged in across restarts; only logging out ends the session
- Closing the window hides it to the tray, so reopening is instant with no reload
- Tray icon shows the number of unread DM conversations; left click opens the window and right click opens the menu
- Voice-note transcription with on-device TinyASR (English, Urdu, Hindi; models download on first use)
- Read messages aloud with system voices (speaker button on messages and transcripts)
- Starts hidden in the tray at login
- Single instance, and Dock reopen on macOS
- External links open in your default browser
- Windows, macOS, and Linux

## Install

Download the installer for your OS from [Releases](https://github.com/hasnain607/instamessage/releases).

- **Windows:** run the `.exe` setup. SmartScreen may warn because the app is unsigned: click "More info", then "Run anyway".
- **macOS:** open the `.dmg` and drag the app to Applications. The app is unsigned, so on first launch right-click it and choose Open, or run `xattr -cr /Applications/instamessage.app`.
- **Linux:** `sudo apt install ./instamessage_*.deb`, or `chmod +x *.AppImage && ./*.AppImage`.

## Tray icon

- The icon shows a badge with the number of unread DM conversations (up to `99+`); Message Requests are not counted.
- Left click shows and focuses the window.
- Right click opens the menu: **Show / Hide**, **Reload**, **Zoom In / Zoom Out / Reset Zoom**, and **Quit**.
- On GNOME, install an AppIndicator / StatusNotifierItem extension to see the tray icon.

## Voice features

- **Transcribe:** click **Transcribe** under a voice note. The first run downloads ~38 MB of models (Silero VAD + TinyLID + English TinyASR); the Hindi/Urdu model (~32 MB) downloads only when needed. Audio is processed locally and not saved.
- **Read aloud:** hover a message and click the speaker icon. Windows and macOS use the WebView's system voices. On Linux, install `speech-dispatcher` (`spd-say`) or `espeak-ng` if no voices are available. Urdu and Hindi voices depend on voices installed in your OS.

## Development

Install the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS, then:

```bash
npm install
npm run tauri dev
```

Project layout:

- `src-tauri/src/main.rs`: window, tray, autostart, and navigation filtering
- `src-tauri/src/inject.js`, `voice-core.js`, `voice.js`: injected page scripts (route blocking, voice helpers, transcription/read-aloud UI)
- `src-tauri/src/models.rs`, `transcribe.rs`, `tts.rs`: TinyASR model cache, transcription, and native speech fallback
- `src-tauri/tauri.conf.json`: app and bundle configuration

Instagram changes its markup often, so hidden elements may reappear after an update. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to fix them.

## License

MIT
