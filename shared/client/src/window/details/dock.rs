//! The pane at the bottom, with the agent or a terminal in it.

use crate::api::details::DockView;
use crate::settings::{self, Settings};
use crate::store::Ctx;
use gitdash_rules::details::DockTab;
use serde_json::json;

const HEIGHT: u32 = 240;

pub(super) struct Dock {
    open: bool,
    tab: DockTab,
    height: u32,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            open: false,
            tab: DockTab::Agent,
            height: HEIGHT,
        }
    }
}

impl Dock {
    pub(super) fn restore(settings: &Settings) -> Self {
        Self {
            open: settings.get("dockOpen").unwrap_or_default(),
            tab: settings.get("dockTab").unwrap_or_default(),
            height: settings.get("dockHeight").unwrap_or(HEIGHT),
        }
    }

    pub(super) fn view(&self) -> DockView {
        DockView {
            open: self.open,
            tab: self.tab,
            height: self.height,
        }
    }
}

pub(crate) fn toggle(ctx: &Ctx) {
    change(ctx, |dock| dock.open = !dock.open);
}

pub(crate) fn pick(ctx: &Ctx, tab: DockTab) {
    change(ctx, |dock| {
        dock.open = !(dock.open && dock.tab == tab);
        dock.tab = tab;
    });
}

pub(crate) fn open_terminal(ctx: &Ctx) {
    change(ctx, |dock| {
        dock.open = true;
        dock.tab = DockTab::Term;
    });
}

pub(crate) fn set_height(ctx: &Ctx, height: u32) {
    change(ctx, |dock| dock.height = height);
}

fn change(ctx: &Ctx, change: impl FnOnce(&mut Dock)) {
    let values = ctx.update(|state| {
        let dock = &mut state.details.dock;
        change(dock);
        let values = [
            ("dockOpen", json!(dock.open)),
            ("dockTab", json!(dock.tab)),
            ("dockHeight", json!(dock.height)),
        ];
        state.details.changed = true;
        values
    });
    settings::save(ctx, values);
}
