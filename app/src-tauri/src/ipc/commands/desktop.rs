//! Thin Tauri commands for native desktop presentation.

use gitdash_client::ports::desktop::DesktopEnvironment;
use gitdash_client::ports::desktop::SharedDesktop;
use tauri::State;

/// Returns the host compile target independently of the interface's visual language.
#[tauri::command]
#[specta::specta]
pub fn desktop_environment() -> DesktopEnvironment {
    DesktopEnvironment::current()
}

/// The number of repositories behind, shown somewhere the system makes visible.
///
/// On macOS that is the Dock badge. The Windows taskbar has no "badge with a number"
/// primitive (only a 16×16 overlay icon, and drawing digits would mean rasterising them
/// ourselves), so there it settles for the window title — visible on taskbar hover and in
/// Alt+Tab, and needing no dependency.
#[tauri::command]
#[specta::specta]
pub fn set_badge(desktop: State<'_, SharedDesktop>, count: u32) -> Result<(), String> {
    desktop.set_badge(count)
}
