use std::sync::Mutex;

use tauri::{image::Image, AppHandle};

use crate::badge;

pub struct UnreadState(pub Mutex<u32>);

#[tauri::command]
pub fn set_unread_count(
    app: AppHandle,
    state: tauri::State<'_, UnreadState>,
    count: u32,
) -> Result<(), String> {
    let count = count.min(999);
    {
        let mut current = state.0.lock().unwrap_or_else(|e| e.into_inner());
        if *current == count {
            return Ok(());
        }
        *current = count;
    }
    let base = app
        .default_window_icon()
        .ok_or_else(|| "tray icon unavailable".to_string())?;
    let (width, height) = (base.width(), base.height());
    let rgba = badge::draw_badge(base.rgba(), width, height, count);
    let image = Image::new_owned(rgba, width, height);
    let tray = app
        .tray_by_id("main")
        .ok_or_else(|| "tray icon unavailable".to_string())?;
    tray.set_icon(Some(image)).map_err(|e| e.to_string())?;
    let tooltip = badge::tooltip_text(count);
    tray.set_tooltip(if tooltip.is_empty() {
        None
    } else {
        Some(tooltip)
    })
    .map_err(|e| e.to_string())?;
    Ok(())
}
