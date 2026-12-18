//! The window being put away and coming back.

use super::details;
use crate::features::remote_sync::checks;
use crate::features::repository_catalog::{self as catalog, local_changes, scan};
use crate::store::Ctx;

#[derive(Default)]
pub(super) struct Visibility {
    hidden: bool,
    /// Goes up with every show and hide. Coming back takes several steps, and a hide can overtake
    /// any of them.
    sequence: u32,
}

impl Visibility {
    pub(super) fn is_visible(&self) -> bool {
        !self.hidden
    }
}

/// Coming back, the list is read before the window counts as visible: nothing was noticed while it
/// was away.
pub(crate) async fn set_visible(ctx: Ctx, visible: bool) {
    let sequence = ctx.update(|state| {
        let window = &mut state.window;
        window.visibility.sequence += 1;
        if !visible {
            window.visibility.hidden = true;
            window.changed = true;
        }
        window.visibility.sequence
    });
    let overtaken = || ctx.read(|state| state.window.visibility.sequence != sequence);

    if !visible {
        checks::set_window_visible(&ctx, false).await;
    }
    local_changes::set_window_visible(&ctx, visible).await;
    if !visible || overtaken() {
        return;
    }
    if ctx.read(|state| state.catalog.has_scanned() && !catalog::is_blocked(state, None)) {
        scan::refresh(&ctx, None).await;
        if overtaken() {
            return;
        }
        details::changed_outside(&ctx).await;
        if overtaken() {
            return;
        }
    }
    ctx.update(|state| {
        let window = &mut state.window;
        window.visibility.hidden = false;
        window.times_are_old = true;
        window.changed = true;
    });
    checks::set_window_visible(&ctx, true).await;
}
