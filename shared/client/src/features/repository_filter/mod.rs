//! What the user chose about the list: how it is arranged, what it shows, and which repositories
//! a batch acts on.

#[cfg(test)]
mod tests;

use crate::settings;
use crate::store::{Ctx, State};
use gitdash_core::Repo;
use gitdash_rules::repository::state::can_update;
use gitdash_rules::repository_filter::choices::{
    Density, Layout, SortOrder, StatusFilter, ViewMode,
};
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Filter {
    pub(crate) view: ViewMode,
    pub(crate) sort: SortOrder,
    pub(crate) layout: Layout,
    pub(crate) density: Density,
    pub(crate) search: String,
    pub(crate) statuses: Vec<StatusFilter>,
    pub(crate) show_hidden: bool,
    pub(crate) pinned: HashSet<String>,
    pub(crate) keep_pinned: bool,
    pub(crate) hidden: HashSet<String>,
    /// Repositories the user took out of batches. Everything else that can be updated is selected,
    /// so a repository found for the first time takes part without being asked about.
    excluded: HashSet<String>,
    changed: bool,
}

/// What can be chosen about the list as a whole.
pub(crate) enum Choice {
    View(ViewMode),
    Sort(SortOrder),
    Layout(Layout),
    Density(Density),
    KeepPinned(bool),
    Search(String),
    ToggleStatus(StatusFilter, bool),
    ClearStatuses,
    ShowHidden(bool),
}

impl Filter {
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub(crate) fn is_selected(&self, repo: &Repo) -> bool {
        can_update(repo) && !self.excluded.contains(&repo.path)
    }

    pub(crate) fn selected(&self, repos: &[Arc<Repo>]) -> HashSet<String> {
        let selected = repos.iter().filter(|repo| self.is_selected(repo));
        selected.map(|repo| repo.path.clone()).collect()
    }
}

pub(crate) fn restore(state: &mut State) {
    let settings = &state.settings;
    let paths = |key| -> HashSet<String> { settings.get(key).unwrap_or_default() };
    state.filter = Filter {
        view: settings.get("viewMode").unwrap_or_default(),
        sort: settings.get("sortOrder").unwrap_or_default(),
        layout: settings.get("layoutMode").unwrap_or_default(),
        density: settings.get("listDensity").unwrap_or_default(),
        pinned: paths("pinned"),
        keep_pinned: settings.get("keepPinned").unwrap_or(true),
        hidden: paths("hidden"),
        excluded: paths("excluded"),
        changed: true,
        ..Filter::default()
    };
}

pub(crate) fn choose(ctx: &Ctx, choice: Choice) {
    let kept = change(ctx, |filter| {
        match choice {
            Choice::View(view) => filter.view = view,
            Choice::Sort(sort) => filter.sort = sort,
            Choice::Layout(layout) => filter.layout = layout,
            Choice::Density(density) => filter.density = density,
            Choice::KeepPinned(on) => filter.keep_pinned = on,
            // These choices are about what the user is looking for now.
            Choice::Search(search) => {
                filter.search = search;
                return None;
            }
            Choice::ToggleStatus(status, additive) => {
                status.toggle(&mut filter.statuses, additive);
                return None;
            }
            Choice::ClearStatuses => {
                filter.statuses.clear();
                return None;
            }
            Choice::ShowHidden(show) => {
                filter.show_hidden = show;
                return None;
            }
        }
        Some([
            ("viewMode", json!(filter.view)),
            ("sortOrder", json!(filter.sort)),
            ("layoutMode", json!(filter.layout)),
            ("listDensity", json!(filter.density)),
            ("keepPinned", json!(filter.keep_pinned)),
        ])
    });
    if let Some(values) = kept {
        settings::save(ctx, values);
    }
}

pub(crate) fn pin(ctx: &Ctx, path: String, on: bool) {
    let pinned = change(ctx, |filter| put(&mut filter.pinned, path, on));
    settings::save(ctx, [("pinned", json!(pinned))]);
}

pub(crate) fn hide(ctx: &Ctx, path: String, on: bool) {
    let hidden = change(ctx, |filter| put(&mut filter.hidden, path, on));
    settings::save(ctx, [("hidden", json!(hidden))]);
}

/// Put repositories into batches, or take them out.
pub(crate) fn select(ctx: &Ctx, paths: Vec<String>, on: bool) {
    let excluded = change(ctx, |filter| {
        for path in paths {
            if on {
                filter.excluded.remove(&path);
            } else {
                filter.excluded.insert(path);
            }
        }
        sorted(&filter.excluded)
    });
    settings::save(ctx, [("excluded", json!(excluded))]);
}

fn change<T>(ctx: &Ctx, change: impl FnOnce(&mut Filter) -> T) -> T {
    ctx.update(|state| {
        state.filter.changed = true;
        change(&mut state.filter)
    })
}

fn put(paths: &mut HashSet<String>, path: String, on: bool) -> Vec<String> {
    if on {
        paths.insert(path);
    } else {
        paths.remove(&path);
    }
    sorted(paths)
}

/// In a fixed order, so that the settings file changes only where something did.
fn sorted(paths: &HashSet<String>) -> Vec<String> {
    let mut sorted: Vec<String> = paths.iter().cloned().collect();
    sorted.sort();
    sorted
}
