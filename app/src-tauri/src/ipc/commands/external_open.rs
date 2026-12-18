//! Thin Tauri commands for native editor and terminal launchers.

use gitdash_client::ports::external_open::SharedExternalOpen;
use tauri::{AppHandle, Manager};

#[tauri::command]
#[specta::specta]
pub fn has_editor(app: AppHandle) -> bool {
    app.state::<SharedExternalOpen>().has_editor()
}

#[tauri::command]
#[specta::specta]
pub fn has_terminal(app: AppHandle) -> bool {
    app.state::<SharedExternalOpen>().has_terminal()
}

#[tauri::command]
#[specta::specta]
pub fn open_in_editor(app: AppHandle, path: String) -> Result<(), String> {
    app.state::<SharedExternalOpen>().open_in_editor(path)
}

#[tauri::command]
#[specta::specta]
pub fn open_in_terminal(app: AppHandle, path: String) -> Result<(), String> {
    app.state::<SharedExternalOpen>().open_in_terminal(path)
}
