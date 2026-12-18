//! The shortcut that works from any app.

use crate::api::window::GlobalShortcut;
use crate::ports::desktop::DesktopEnvironment;
use crate::settings::{self, Settings};
use crate::store::Ctx;
use serde_json::json;

#[derive(Default)]
pub(super) struct Shortcut {
    on: bool,
    error: Option<String>,
}

impl Shortcut {
    pub(super) fn restore(&mut self, settings: &Settings) {
        self.on = settings.get("globalHotkey").unwrap_or(true);
    }

    pub(super) fn view(&self) -> GlobalShortcut {
        let platform = DesktopEnvironment::current().platform;
        GlobalShortcut {
            on: self.on,
            keys: platform.summon_shortcut().to_string(),
            error: self.error.clone(),
        }
    }
}

pub(crate) fn set_on(ctx: &Ctx, on: bool) {
    ctx.update(|state| {
        state.window.shortcut = Shortcut { on, error: None };
        state.window.changed = true;
    });
    settings::save(ctx, [("globalHotkey", json!(on))]);
}

/// How registering it went. Another app holding the keys today does not change what the user
/// wants, so it stays on and is tried again at the next start.
pub(crate) fn report(ctx: &Ctx, error: Option<String>) {
    let platform = DesktopEnvironment::current().platform;
    let error = error.map(|error| platform.summon_shortcut_failed(&error));
    ctx.update(|state| {
        state.window.shortcut.error = error;
        state.window.changed = true;
    });
}
