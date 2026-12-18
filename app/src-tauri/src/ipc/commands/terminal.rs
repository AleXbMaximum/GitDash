//! Thin Tauri commands for the embedded terminal service.

use crate::ipc::channel::StringChannel;
use gitdash_client::ports::terminal::{SharedTerminal, TerminalHandle};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

/// Open a terminal in `repo` and stream everything it prints.
///
/// One live process per repository: asking twice reattaches to it, including an interactive
/// native CLI requested by the repository menu. A native request is explicit: if its process
/// cannot start or has already exited, this never hides that outcome behind a fresh shell.
/// The returned handle names this attachment and carries its provider label.
#[tauri::command]
#[specta::specta]
pub fn term_open(
    app: AppHandle,
    repo: String,
    cols: u16,
    rows: u16,
    mount: u32,
    native_cli_provider_id: Option<String>,
    on_output: Channel<String>,
) -> Result<TerminalHandle, String> {
    app.state::<SharedTerminal>().open(
        repo,
        cols,
        rows,
        mount,
        native_cli_provider_id,
        Box::new(StringChannel::new(on_output)),
    )
}

/// Type at the terminal. This is every keystroke and runs on the main thread, so it only
/// queues the input: a program that is not reading must never stall the window.
#[tauri::command]
#[specta::specta]
pub fn term_write(app: AppHandle, handle: TerminalHandle, data: String) {
    app.state::<SharedTerminal>().write(&handle, data);
}

/// Tell the terminal process how big its window is.
///
/// Not cosmetic: the size lives in the kernel's pty, and it is what `$COLUMNS` reports and
/// what makes a full-screen program redraw. Without it, resizing GitDash leaves vim convinced
/// it still has the old rectangle and drawing into a shape that is no longer there.
#[tauri::command]
#[specta::specta]
pub fn term_resize(app: AppHandle, handle: TerminalHandle, cols: u16, rows: u16) {
    app.state::<SharedTerminal>().resize(&handle, cols, rows);
}

#[tauri::command]
#[specta::specta]
pub fn term_detach(app: AppHandle, handle: TerminalHandle) {
    app.state::<SharedTerminal>().detach(&handle);
}
