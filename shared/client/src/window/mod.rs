//! What the main window is showing: the open repository, and whether anybody can see it.

pub(crate) mod details;
pub(crate) mod quit;
pub(crate) mod shortcut;
#[cfg(test)]
mod tests;
pub(crate) mod visibility;

use crate::api::window::WindowView;
use crate::store::{Ctx, State};
use std::time::Duration;

/// Rows say "2m ago", so they are written again this often while somebody can see them.
const TIMES_ARE_FRESH_FOR: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct Window {
    visibility: visibility::Visibility,
    shortcut: shortcut::Shortcut,
    changed: bool,
    times_are_old: bool,
}

impl Window {
    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    pub(crate) fn take_times_are_old(&mut self) -> bool {
        std::mem::take(&mut self.times_are_old)
    }

    pub(crate) fn take_view(&mut self) -> Option<WindowView> {
        std::mem::take(&mut self.changed).then(|| WindowView {
            visible: self.visibility.is_visible(),
            shortcut: self.shortcut.view(),
        })
    }
}

pub(crate) fn restore(state: &mut State) {
    state.window.shortcut.restore(&state.settings);
    state.window.changed = true;
    state.details.restore(&state.settings);
}

pub(crate) async fn keep_times_fresh(ctx: Ctx) {
    loop {
        ctx.sleep(TIMES_ARE_FRESH_FOR).await;
        ctx.update(|state| {
            state.window.times_are_old |= state.window.visibility.is_visible();
        });
    }
}
