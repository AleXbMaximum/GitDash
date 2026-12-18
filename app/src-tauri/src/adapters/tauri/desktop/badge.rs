//! The pending count, in the window title and so on the taskbar button.

use gitdash_client::ports::desktop::DesktopPort;
use tauri::{AppHandle, Manager};

pub(crate) struct TauriDesktop {
    app: AppHandle,
}

impl TauriDesktop {
    pub(crate) fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl DesktopPort for TauriDesktop {
    fn set_badge(&self, count: u32) -> Result<(), String> {
        let Some(window) = self.app.get_webview_window("main") else {
            return Ok(());
        };

        let title = if count > 0 {
            format!("GitDash ({count})")
        } else {
            "GitDash".to_string()
        };
        window.set_title(&title).map_err(|error| error.to_string())
    }
}
