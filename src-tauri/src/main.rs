#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod badge;
mod models;
mod transcribe;
mod tts;
mod unread;

use std::sync::Mutex;

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_opener::OpenerExt;

const INBOX_URL: &str = "https://www.instagram.com/direct/inbox/";
/// Default page zoom. Lower it to shrink the UI further, raise it to enlarge.
const ZOOM: f64 = 0.85;
const MIN_ZOOM: f64 = 0.5;
const MAX_ZOOM: f64 = 2.0;
const ZOOM_STEP: f64 = 0.05;
const ALLOWED_DOMAINS: [&str; 4] = [
    "instagram.com",
    "facebook.com",
    "cdninstagram.com",
    "fbcdn.net",
];

fn is_allowed(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return true;
    }
    let host = url.host_str().unwrap_or_default();
    ALLOWED_DOMAINS
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

struct ZoomState(Mutex<f64>);

fn clamp_zoom(zoom: f64) -> f64 {
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

fn stepped_zoom(current: f64, delta: f64) -> f64 {
    (clamp_zoom(current + delta) * 100.0).round() / 100.0
}

fn set_main_zoom(app: &AppHandle, zoom: f64) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_zoom(zoom);
    }
}

fn change_zoom(app: &AppHandle, delta: f64) {
    let state = app.state::<ZoomState>();
    let mut zoom = state.0.lock().unwrap_or_else(|e| e.into_inner());
    *zoom = stepped_zoom(*zoom, delta);
    set_main_zoom(app, *zoom);
}

fn reset_zoom(app: &AppHandle) {
    let state = app.state::<ZoomState>();
    let mut zoom = state.0.lock().unwrap_or_else(|e| e.into_inner());
    *zoom = ZOOM;
    set_main_zoom(app, *zoom);
}

fn reload_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.reload();
    }
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let was_hidden = !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        // On X11 the first focus request can land before the window is mapped.
        #[cfg(any(
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd"
        ))]
        if was_hidden {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(w) = handle.get_webview_window("main") {
                        let _ = w.set_focus();
                    }
                });
            });
        }
    }
}

fn toggle_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let visible = w.is_visible().unwrap_or(false);
        let minimized = w.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let _ = w.hide();
        } else {
            show_main(app);
        }
    }
}

fn main() {
    tauri::Builder::default()
        .manage(ZoomState(Mutex::new(ZOOM)))
        .manage(unread::UnreadState(Mutex::new(0)))
        // must be registered first
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            transcribe::transcribe_audio,
            tts::tts_speak,
            tts::tts_stop,
            unread::set_unread_count
        ])
        .setup(|app| {
            let _ = app.autolaunch().enable();
            let model_dir = app.path().app_data_dir()?.join("models");
            app.manage(transcribe::VoiceState::new(model_dir));
            app.manage(tts::TtsState::default());

            let hidden = std::env::args().any(|a| a == "--hidden");
            let handle = app.handle().clone();

            let window = WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::External(INBOX_URL.parse::<Url>()?),
            )
            .title("Instagram DMs")
            .inner_size(1100.0, 750.0)
            .visible(!hidden)
            .initialization_script(concat!(
                include_str!("inject.js"),
                "\n",
                include_str!("voice-core.js"),
                "\n",
                include_str!("voice.js"),
                "\n",
                include_str!("unread-core.js"),
                "\n",
                include_str!("unread.js")
            ))
            .on_navigation(move |url| {
                if is_allowed(url) {
                    true
                } else {
                    // external links open in the default browser
                    let _ = handle.opener().open_url(url.as_str(), None::<&str>);
                    false
                }
            })
            .build()?;
            let _ = window.set_zoom(ZOOM);

            let toggle = MenuItem::with_id(app, "toggle", "Show / Hide", true, None::<&str>)?;
            let reload = MenuItem::with_id(app, "reload", "Reload", true, None::<&str>)?;
            let zoom_in = MenuItem::with_id(app, "zoom_in", "Zoom In", true, None::<&str>)?;
            let zoom_out = MenuItem::with_id(app, "zoom_out", "Zoom Out", true, None::<&str>)?;
            let zoom_reset =
                MenuItem::with_id(app, "zoom_reset", "Reset Zoom", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &toggle,
                    &reload,
                    &zoom_in,
                    &zoom_out,
                    &zoom_reset,
                    &separator,
                    &quit,
                ],
            )?;

            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => toggle_main(app),
                    "reload" => reload_main(app),
                    "zoom_in" => change_zoom(app, ZOOM_STEP),
                    "zoom_out" => change_zoom(app, -ZOOM_STEP),
                    "zoom_reset" => reset_zoom(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building app")
        .run(|_app, _event| {
            // macOS: clicking the Dock icon reopens the hidden window
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main(_app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_is_clamped_to_supported_range() {
        assert_eq!(clamp_zoom(0.1), MIN_ZOOM);
        assert_eq!(clamp_zoom(MAX_ZOOM + 1.0), MAX_ZOOM);
        assert_eq!(clamp_zoom(1.0), 1.0);
    }

    #[test]
    fn zoom_steps_are_rounded_and_clamped() {
        assert_eq!(stepped_zoom(ZOOM, ZOOM_STEP), 0.9);
        assert_eq!(stepped_zoom(ZOOM, -ZOOM_STEP), 0.8);
        assert_eq!(stepped_zoom(MAX_ZOOM, ZOOM_STEP), MAX_ZOOM);
        assert_eq!(stepped_zoom(MIN_ZOOM, -ZOOM_STEP), MIN_ZOOM);
    }
}
