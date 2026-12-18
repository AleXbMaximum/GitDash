//! The repositories GitDash knows, and keeping what it says about them true.

pub(crate) mod checkout;
pub(crate) mod local_changes;
pub(crate) mod scan;
#[cfg(test)]
mod tests;

use crate::api::repository_catalog::CatalogView;
use crate::operations::LeaseId;
use crate::ports::desktop::DesktopEnvironment;
use crate::settings;
use crate::store::{Ctx, State};
use gitdash_core::{Command, Repo, Request};
use gitdash_rules::repository_catalog::folders::FolderScope;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Catalog {
    /// Where to look for repositories, as the user chose them.
    folders: Vec<String>,
    /// Where the last scan found repositories. Asking about them again is much cheaper than looking
    /// for them again, so they are kept between runs.
    known: Vec<String>,
    /// One `Arc` per reading of a repository, so that a reading that says the same keeps its own.
    repos: Vec<Arc<Repo>>,
    pending: Vec<String>,
    // Failed roots wait for a deliberate retry or the next launch.
    failed: Vec<String>,
    scanning: bool,
    /// A scan has finished since the app started.
    scanned: bool,
    error: Option<String>,
    /// What the engine said about its last scan, such as folders it did not look inside.
    notes: String,
    watch: local_changes::Watch,
    changed: bool,
    repos_changed: bool,
}

impl Catalog {
    pub(crate) fn folders(&self) -> &[String] {
        &self.folders
    }

    pub(crate) fn repos(&self) -> &[Arc<Repo>] {
        &self.repos
    }

    pub(crate) fn repo(&self, path: &str) -> Option<&Arc<Repo>> {
        self.repos.iter().find(|repo| repo.path == path)
    }

    pub(crate) fn is_scanning(&self) -> bool {
        self.scanning
    }

    pub(crate) fn has_scanned(&self) -> bool {
        self.scanned
    }

    /// As if a scan had started, which makes a small read wait for it.
    #[cfg(test)]
    pub(crate) fn pretend_scanning(&mut self, on: bool) {
        self.scanning = on;
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// A request about every folder. The engine names a repository relative to the folder it is in.
    pub(crate) fn request(&self, command: Command) -> Request {
        Request::new(&self.folders, command)
    }

    pub(crate) fn touch_all(&mut self) {
        self.changed = true;
        self.repos_changed = true;
    }

    /// Whether any repository changed, came or went since this was last asked.
    pub(crate) fn take_repos_changed(&mut self) -> bool {
        std::mem::take(&mut self.repos_changed)
    }

    pub(crate) fn take_view(&mut self) -> Option<CatalogView> {
        std::mem::take(&mut self.changed).then(|| CatalogView {
            scope: FolderScope::of(
                &self.folders,
                self.watch.is_on(),
                DesktopEnvironment::current().platform,
            ),
            folders: self.folders.clone(),
            watching: self.watch.is_on(),
            scanning: self.scanning,
            scanned: self.scanned,
            found: self.repos.len() as u32,
            error: self.error.clone(),
            notes: gitdash_rules::repository::scan_folder::scan_notes(&self.notes, &self.failed),
        })
    }

    fn set_repos(&mut self, fresh: Vec<Repo>) {
        let mut before: HashMap<&str, &Arc<Repo>> = HashMap::new();
        before.extend(self.repos.iter().map(|repo| (repo.path.as_str(), repo)));
        let keep = |repo: Repo| match before.get(repo.path.as_str()) {
            Some(same) if ***same == repo => (*same).clone(),
            _ => Arc::new(repo),
        };
        let repos: Vec<Arc<Repo>> = fresh.into_iter().map(keep).collect();
        let same = repos.len() == self.repos.len()
            && repos
                .iter()
                .zip(&self.repos)
                .all(|(a, b)| Arc::ptr_eq(a, b));
        if !same {
            self.repos = repos;
            self.repos_changed = true;
        }
    }

    /// Take the new readings of repositories that are still in the list.
    fn update_repos(&mut self, fresh: &[Repo]) {
        for repo in fresh {
            let Some(known) = self.repos.iter_mut().find(|known| known.path == repo.path) else {
                continue;
            };
            if **known != *repo {
                *known = Arc::new(repo.clone());
                self.repos_changed = true;
            }
        }
    }
}

pub(crate) fn restore(state: &mut State, default_folder: &str) {
    let folders = state.settings.get("roots");
    state.catalog.folders = folders.unwrap_or_else(|| vec![default_folder.to_string()]);
    state.catalog.known = state.settings.get("repoPaths").unwrap_or_default();
    let mut pending: Vec<String> = state.settings.get("pendingRoots").unwrap_or_default();
    pending.retain(|path| state.catalog.folders.contains(path));
    state.catalog.pending = pending;
    let watching = state.settings.get("watchLocal").unwrap_or(true);
    state.catalog.watch.set_on(watching);
    state.catalog.changed = true;
}

fn save(ctx: &Ctx) {
    let values = ctx.read(|state| {
        let catalog = &state.catalog;
        [
            ("pendingRoots", json!(catalog.pending)),
            ("roots", json!(catalog.folders)),
            ("repoPaths", json!(catalog.known)),
            ("watchLocal", json!(catalog.watch.is_on())),
        ]
    });
    settings::save(ctx, values);
}

/// Whether something else has to finish first. A scan counts, because what it lands would describe
/// repositories as they were before the change.
pub(crate) fn is_blocked(state: &State, lease: Option<LeaseId>) -> bool {
    state.catalog.scanning || state.operations.blocks(lease)
}
