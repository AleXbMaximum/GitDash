//! The list, put together from everything it depends on.
//!
//! It is derived at the end of a turn, and only when something it depends on changed. What an
//! interface already has is remembered, so a patch holds only what is different.

use super::state::State;
use crate::api::patch::Change;
use crate::api::repository_filter::{BatchTargets, ListingView};
use crate::ports::desktop::DesktopEnvironment;
use crate::window::details;
use gitdash_core::Repo;
use gitdash_rules::repository::freshness;
use gitdash_rules::repository::state::can_update;
use gitdash_rules::repository_catalog::empty::{EmptyList, Situation};
use gitdash_rules::repository_catalog::row::Row;
use gitdash_rules::repository_filter::bar::{Chosen, FilterBar};
use gitdash_rules::repository_filter::batch::BatchBar;
use gitdash_rules::repository_filter::groups::{GroupView, Marks, Place};
use gitdash_rules::repository_filter::listing::{Input, Listing};
use gitdash_rules::time::Now;
use gitdash_rules::workspaces::bar::{self, WorkspaceBar};
use std::collections::{HashMap, HashSet};

#[derive(PartialEq, Eq)]
struct TransferIdentity {
    target: gitdash_core::ExpectedState,
    remote_url: String,
    access: gitdash_core::PushAccess,
    auto_stash: bool,
}

#[derive(Default)]
pub(super) struct Derived {
    repositories: Told<Row>,
    places: Told<Place>,
    listing: Latest<ListingView>,
    batch_generation: u32,
    workspace_generation: u32,
    transfer_serial: u32,
    transfers: HashMap<String, (TransferIdentity, u32)>,
    batch_versions: Vec<u32>,
    resend_listing: bool,
    details: Latest<Option<crate::api::details::DetailsView>>,
    /// Every repository in the list as it is drawn, from the top.
    pub(super) order: Vec<String>,
    #[cfg(test)]
    pub(super) listings_built: u32,
}

impl Derived {
    /// An interface has just started and has nothing.
    pub(super) fn forget_told(&mut self) {
        self.repositories = Told::default();
        self.places = Told::default();
        self.listing = Latest::default();
        self.details = Latest::default();
    }
}

impl State {
    pub(super) fn derive(&mut self, now: &Now) -> Vec<Change> {
        let repos_changed = self.catalog.take_repos_changed();
        let remote_changed = self.remote_sync.take_changed();
        let accounts_changed = self.credentials.take_accounts_changed();
        let times_are_old = self.window.take_times_are_old();
        let catalog = self.catalog.take_view();
        let rows_changed = repos_changed || remote_changed || times_are_old || accounts_changed;
        // Each is asked, because asking is also what marks it as dealt with.
        let listing_changed = [
            repos_changed,
            remote_changed,
            accounts_changed,
            catalog.is_some(),
            self.filter.take_changed(),
            self.workspaces.take_changed(),
            self.operations.receipts.take_problems_changed(),
        ]
        .contains(&true);

        if repos_changed {
            self.details.adopt(self.catalog.repos());
        }
        let mut changes: Vec<Change> = Vec::new();
        changes.extend(catalog.map(|view| Change::Catalog { view }));
        if rows_changed {
            changes.extend(self.tell_repositories(now));
        }
        let resend = std::mem::take(&mut self.derived.resend_listing);
        if listing_changed {
            changes.extend(self.tell_listing());
        }
        if resend
            && !changes
                .iter()
                .any(|change| matches!(change, Change::Listing { .. }))
        {
            if let Some(view) = self.derived.listing.0.clone() {
                changes.push(Change::Listing { view });
            }
        }
        if self.details.take_changed() || rows_changed || listing_changed {
            self.details.remember(&self.derived.order);
            let view = details::view(self, &self.derived.order, now.millis);
            let view = self.derived.details.tell(view);
            changes.extend(view.map(|view| Change::Details { view }));
        }
        changes.extend(self.details.take_records());
        if self.publishing.take_changed() || repos_changed {
            let view = crate::features::repository_publishing::view(self);
            changes.push(Change::PublishProject { view });
        }
        changes
    }

    pub(crate) fn transfer_generation(&self, path: &str) -> u32 {
        self.derived.transfers.get(path).map_or(0, |(_, v)| *v)
    }

    pub(crate) fn matches_transfer(&self, path: &str, version: u32) -> bool {
        version != 0 && version == self.transfer_generation(path)
    }

    fn tell_repositories(&mut self, now: &Now) -> Option<Change> {
        let remote_sync = &self.remote_sync;
        let accounts = self.credentials.accounts();
        let old = std::mem::take(&mut self.derived.transfers);
        let repository = |repo: &std::sync::Arc<Repo>| {
            let checked = remote_sync.up_to_date_at.get(&repo.path);
            let checked_at = freshness::checked_at(repo, checked.copied().unwrap_or_default());
            let identity = TransferIdentity {
                target: crate::features::remote_sync::expected_state(repo),
                remote_url: repo.remote_url.clone(),
                access: repo.push_access,
                auto_stash: remote_sync.auto_stash,
            };
            let generation = match old.get(&repo.path) {
                Some((before, version)) if before == &identity => *version,
                _ => {
                    self.derived.transfer_serial += 1;
                    self.derived.transfer_serial
                }
            };
            self.derived
                .transfers
                .insert(repo.path.clone(), (identity, generation));
            let mut row = Row::of(repo, checked_at, remote_sync.auto_stash, accounts, now);
            row.transfer_generation = generation;
            (repo.path.clone(), row)
        };
        let now = self.catalog.repos().iter().map(repository).collect();
        let (changed, removed) = self.derived.repositories.tell(now)?;
        Some(Change::Repositories { changed, removed })
    }

    fn tell_listing(&mut self) -> Vec<Change> {
        let (mut view, places) = self.listing();
        let order: Vec<String> = places.iter().map(|place| place.path.clone()).collect();

        let derived = &mut self.derived;
        derived.order = order;
        #[cfg(test)]
        {
            derived.listings_built += 1;
        }
        let places = places.into_iter().map(|place| (place.path.clone(), place));
        let places = derived.places.tell(places.collect());
        let places = places.map(|(changed, removed)| Change::Places { changed, removed });
        if !derived.listing.0.as_ref().is_some_and(|old| {
            old.active_workspace == view.active_workspace
                && old.targets.workspace == view.targets.workspace
        }) {
            derived.workspace_generation += 1;
        }
        view.workspace_generation = derived.workspace_generation;
        let versions: Vec<_> = view
            .targets
            .all_visible
            .iter()
            .chain(&view.targets.selected)
            .map(|p| derived.transfers[p].1)
            .collect();
        if versions != derived.batch_versions
            || !derived.listing.0.as_ref().is_some_and(|old| {
                old.targets == view.targets
                    && old.batch.auto_stash == view.batch.auto_stash
                    && old.search == view.search
                    && old.active_workspace == view.active_workspace
                    && old.filter.keep_pinned == view.filter.keep_pinned
                    && old.filter.statuses == view.filter.statuses
                    && old.filter.more_statuses == view.filter.more_statuses
                    && old.filter.hidden == view.filter.hidden
            })
        {
            derived.batch_generation += 1;
        }
        derived.batch_versions = versions;
        view.batch_generation = derived.batch_generation;
        let listing = derived.listing.tell(view);
        let listing = listing.map(|view| Change::Listing { view });
        places.into_iter().chain(listing).collect()
    }

    fn listing(&self) -> (ListingView, Vec<Place>) {
        let (filter, workspaces) = (&self.filter, &self.workspaces);
        let platform = DesktopEnvironment::current().platform;
        let all: Vec<&Repo> = self.catalog.repos().iter().map(AsRef::as_ref).collect();
        let active = workspaces.active();
        let repos = match active {
            Some(workspace) => bar::contents(workspace, &all),
            None => all.clone(),
        };
        let selected = filter.selected(self.catalog.repos());
        let listing = Listing::of(&Input {
            repos: repos.clone(),
            hidden: &filter.hidden,
            show_hidden: filter.show_hidden,
            search: &filter.search,
            statuses: &filter.statuses,
            problems: self.operations.receipts.problems(),
            view: filter.view,
            sort: filter.sort,
            pinned: &filter.pinned,
            keep_pinned: filter.keep_pinned,
            selected: &selected,
            auto_stash: self.remote_sync.auto_stash,
        });
        let hidden = repos
            .iter()
            .filter(|repo| filter.hidden.contains(&repo.path));
        let chosen = Chosen {
            view: filter.view,
            sort: filter.sort,
            layout: filter.layout,
            statuses: &filter.statuses,
            show_hidden: filter.show_hidden,
            density: filter.density,
        };
        let workspace_bar = WorkspaceBar::of(&bar::Input {
            workspaces: workspaces.all(),
            active: workspaces.active_id(),
            repos: &all,
            hidden: &filter.hidden,
            show_hidden: filter.show_hidden,
            actionable: &listing.actionable,
        });
        let places = Place::all_of(
            &listing,
            Marks {
                selected: &selected,
                pinned: &filter.pinned,
                hidden: &filter.hidden,
                workspaces: workspaces.all(),
            },
        );
        let view = ListingView {
            groups: GroupView::all_of(&listing, &selected, self.credentials.accounts()),
            empty: EmptyList::of(&Situation {
                error: self.catalog.error(),
                scanning: self.catalog.is_scanning(),
                scanned: self.catalog.has_scanned(),
                folders: self.catalog.folders(),
                repositories: all.len(),
                workspace: active.map(|workspace| (workspace.name.as_str(), repos.len())),
                visible: listing.visible.len(),
            }),
            filter: FilterBar::of(&listing, hidden.count(), chosen, platform),
            layout: filter.layout,
            density: filter.density,
            search: filter.search.clone(),
            batch: BatchBar::of(&listing, self.remote_sync.auto_stash, platform),
            batch_generation: 0,
            workspace_generation: 0,
            batch_commands: gitdash_rules::repository_filter::batch::BatchCommand::for_listing(
                &listing,
            ),
            targets: BatchTargets {
                selected: paths(&listing.actionable),
                pushable: paths(&listing.pushable),
                all_visible: paths(&listing.updatable),
                all_pushable: paths(&listing.pushable_visible),
                workspace: active.map(|_| paths(&repos)).unwrap_or_default(),
            },
            workspaces: workspace_bar,
            active_workspace: workspaces.active_id().to_string(),
        };
        (view, places)
    }

    /// What each batch would act on, as the user sees it now.
    pub(crate) fn batch_listing(&mut self, generation: u32) -> Option<&ListingView> {
        let view = self.derived.listing.0.as_ref()?;
        if view.batch_generation != generation {
            self.derived.resend_listing = true;
            return None;
        }
        Some(view)
    }

    pub(crate) fn workspace_export(&self, version: u32) -> Option<Vec<String>> {
        let view = self.derived.listing.0.as_ref()?;
        (!view.active_workspace.is_empty() && version == view.workspace_generation)
            .then(|| view.targets.workspace.clone())
    }

    pub(crate) fn targets(&self) -> BatchTargets {
        let listing = self.derived.listing.0.as_ref();
        listing
            .map(|listing| listing.targets.clone())
            .unwrap_or_default()
    }

    pub(crate) fn group(&self, id: &str) -> Option<&GroupView> {
        let listing = self.derived.listing.0.as_ref()?;
        listing.groups.iter().find(|group| group.id == id)
    }

    pub(crate) fn matches_status(&self, path: &str) -> bool {
        self.derived
            .places
            .0
            .get(path)
            .is_some_and(|place| place.outside_status_help.is_none())
    }

    pub(crate) fn selectable(&self, path: &str) -> bool {
        self.matches_status(path) && self.catalog.repo(path).is_some_and(|repo| can_update(repo))
    }

    /// What can be selected in one group.
    pub(crate) fn selectable_in(&self, group: &str) -> Vec<String> {
        let paths = self.group(group).map(|group| &group.paths);
        let mut paths = paths.cloned().unwrap_or_default();
        paths.retain(|path| self.selectable(path));
        paths
    }

    /// Every repository that is not hidden, in every workspace.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &Repo> {
        let filter = &self.filter;
        let shown = |repo: &&Repo| filter.show_hidden || !filter.hidden.contains(&repo.path);
        self.catalog.repos().iter().map(AsRef::as_ref).filter(shown)
    }

    /// The selected repositories a workspace does not hold yet.
    pub(crate) fn selected_outside(&self, workspace: &str) -> Vec<String> {
        let Some(workspace) = self.workspaces.get(workspace) else {
            return Vec::new();
        };
        let mut paths = self.targets().selected;
        paths.retain(|path| {
            let repo = self.catalog.repo(path);
            repo.is_some_and(|repo| !workspace.holds(repo))
        });
        paths
    }
}

fn paths(repos: &[&Repo]) -> Vec<String> {
    repos.iter().map(|repo| repo.path.clone()).collect()
}

/// Values by path, as an interface has them.
struct Told<T>(HashMap<String, T>);

impl<T> Default for Told<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<T: Clone + PartialEq> Told<T> {
    /// What to send so that the interface has `now`, or nothing when it does already.
    fn tell(&mut self, now: Vec<(String, T)>) -> Option<(Vec<T>, Vec<String>)> {
        let present: HashSet<&str> = now.iter().map(|(path, _)| path.as_str()).collect();
        let gone = self
            .0
            .keys()
            .filter(|path| !present.contains(path.as_str()));
        let mut removed: Vec<String> = gone.cloned().collect();
        removed.sort();
        for path in &removed {
            self.0.remove(path);
        }
        let mut changed = Vec::new();
        for (path, value) in now {
            if self.0.get(&path) != Some(&value) {
                changed.push(value.clone());
                self.0.insert(path, value);
            }
        }
        (!changed.is_empty() || !removed.is_empty()).then_some((changed, removed))
    }
}

/// One value, as an interface has it.
struct Latest<T>(Option<T>);

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Clone + PartialEq> Latest<T> {
    fn tell(&mut self, now: T) -> Option<T> {
        if self.0.as_ref() == Some(&now) {
            return None;
        }
        self.0 = Some(now.clone());
        Some(now)
    }
}
