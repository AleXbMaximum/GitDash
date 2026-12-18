//! Finding repositories, and asking about the known ones again.

use super::{is_blocked, local_changes, save, Catalog};
use crate::operations::{gate, LeaseId};
use crate::store::Ctx;
use gitdash_core::{Command, Repo, Request};
use gitdash_rules::repository::scan_folder;
use std::collections::HashSet;

/// What a scan does with repositories it did not find.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Others {
    Keep,
    Forget,
}

/// The first reading. Looking for repositories happens only when none are known.
pub(crate) async fn start(ctx: Ctx) {
    if ctx.read(|state| state.catalog.known.is_empty() && !state.catalog.folders.is_empty()) {
        rescan(&ctx, Others::Forget, None).await;
    } else {
        refresh(&ctx, None).await;
    }
}

pub(crate) fn add_folders(ctx: &Ctx, folders: Vec<String>) {
    ctx.update(|state| {
        let catalog = &mut state.catalog;
        for path in folders.into_iter().filter(|path| !path.is_empty()) {
            let folder = scan_folder::normalized(&path);
            let existing = catalog
                .folders
                .iter()
                .find(|known| scan_folder::same(known, &folder));
            let folder = existing.cloned().unwrap_or_else(|| {
                catalog.folders.push(folder.clone());
                catalog.changed = true;
                folder
            });
            catalog.failed.retain(|root| root != &folder);
            if !catalog.pending.contains(&folder) {
                catalog.pending.push(folder);
            }
        }
    });
    save(ctx);
}

/// Called after each turn, including the one releasing a cancelled operation's lease.
pub(crate) fn drain(ctx: &Ctx) {
    let roots = ctx.read(|state| {
        let catalog = &state.catalog;
        if !catalog.scanned
            || catalog.pending.is_empty()
            || is_blocked(state, None)
            || state.operations.shutdown
        {
            return Vec::new();
        }
        catalog
            .pending
            .iter()
            .filter(|p| !catalog.failed.contains(p))
            .cloned()
            .collect()
    });
    if !roots.is_empty() {
        let here = ctx.clone();
        ctx.spawn(async move { look_in(&here, roots, Others::Keep, None).await });
    }
}

pub(crate) fn remove_folder(ctx: &Ctx, folder: &str) {
    let removed = ctx.update(|state| {
        let catalog = &mut state.catalog;
        let before = catalog.folders.len();
        catalog.folders.retain(|known| known != folder);
        if catalog.folders.len() == before {
            return false;
        }
        catalog.pending.retain(|known| known != folder);
        catalog.failed.retain(|known| known != folder);
        let folders = &catalog.folders;
        catalog
            .known
            .retain(|path| scan_folder::is_inside(path, folders));
        let count = catalog.repos.len();
        catalog
            .repos
            .retain(|repo| scan_folder::is_inside(&repo.path, folders));
        catalog.repos_changed |= catalog.repos.len() != count;
        catalog.changed = true;
        true
    });
    if removed {
        save(ctx);
        ctx.spawn(local_changes::follow(ctx.clone()));
    }
}

/// Rescan, as the user asks for it.
pub(crate) async fn rescan_all(ctx: Ctx) {
    if ctx.read(|state| is_blocked(state, None)) {
        ctx.update(|state| state.catalog.failed.clear());
        return;
    }
    rescan(&ctx, Others::Forget, None).await;
}

/// Look through every folder. With a lease, as the last step of the operation that holds it.
pub(crate) async fn rescan(ctx: &Ctx, others: Others, lease: Option<LeaseId>) {
    let folders = ctx.read(|state| state.catalog.folders.clone());
    look_in(ctx, folders, others, lease).await;
}

async fn look_in(ctx: &Ctx, folders: Vec<String>, others: Others, lease: Option<LeaseId>) {
    let started = ctx.update(|state| {
        if is_blocked(state, lease) || folders.is_empty() {
            return false;
        }
        state.catalog.error = None;
        state.catalog.begin_scan()
    });
    if !started {
        return;
    }
    #[derive(serde::Deserialize)]
    struct ScanReport {
        repositories: Vec<Repo>,
        unavailable: Vec<usize>,
    }
    let mut list = Request::new(&folders, Command::Interactive(Vec::new()));
    list.scan_report = true;
    let answer = gate::read_with_notes::<ScanReport>(ctx, &list)
        .await
        .and_then(|(report, notes)| {
            report
                .filter(|r| r.unavailable.iter().all(|i| *i < folders.len()))
                .map(|report| (report, notes))
                .ok_or_else(|| scan_folder::INVALID_REPORT.to_string())
        });
    finish(ctx, |catalog| {
        let mut unavailable = Vec::new();
        for (index, folder) in folders.iter().enumerate() {
            if !catalog.folders.contains(folder) {
                continue;
            }
            catalog.failed.retain(|p| p != folder);
            if answer
                .as_ref()
                .is_ok_and(|(report, _)| !report.unavailable.contains(&index))
            {
                catalog.pending.retain(|p| p != folder);
            } else {
                unavailable.push(folder.clone());
                if !catalog.pending.contains(folder) {
                    catalog.pending.push(folder.clone());
                }
                catalog.failed.push(folder.clone());
            }
        }
        let (report, notes) = answer?;
        catalog.notes = notes;
        let mut found = report.repositories;
        if others == Others::Forget && !unavailable.is_empty() {
            let paths: HashSet<_> = found.iter().map(|r| r.path.clone()).collect();
            found.extend(
                catalog
                    .repos
                    .iter()
                    .filter(|r| {
                        !paths.contains(&r.path) && scan_folder::is_inside(&r.path, &unavailable)
                    })
                    .map(|r| (**r).clone()),
            );
        }
        catalog.land(found, others);
        Ok(())
    });
}

/// Ask about every known repository. With a lease, as the last step of the operation that holds it.
pub(crate) async fn refresh(ctx: &Ctx, lease: Option<LeaseId>) {
    let request = ctx.update(|state| {
        if is_blocked(state, lease) || state.catalog.known.is_empty() {
            state.catalog.scanned = true;
            state.catalog.changed = true;
            return None;
        }
        state.catalog.begin_scan();
        let catalog = &state.catalog;
        Some(catalog.request(Command::Probe).on(catalog.known.clone()))
    });
    let Some(request) = request else {
        return;
    };
    let answer = gate::read::<Vec<Repo>>(ctx, &request).await;
    finish(ctx, |catalog| {
        catalog.land_refresh(answer?.unwrap_or_default());
        Ok(())
    });
}

/// A scan is over, whether or not it brought an answer. After a failed one the list stays.
fn finish(ctx: &Ctx, land: impl FnOnce(&mut Catalog) -> Result<(), String>) {
    let landed = ctx.update(|state| {
        let catalog = &mut state.catalog;
        catalog.end_scan();
        let landed = land(catalog);
        if let Err(error) = &landed {
            catalog.error = Some(error.clone());
        }
        landed.is_ok()
    });
    save(ctx);
    if landed {
        ctx.spawn(local_changes::follow(ctx.clone()));
    }
}

/// Ask about a few repositories after a small change. False when that had to be skipped or failed.
pub(crate) async fn reprobe(ctx: &Ctx, paths: Vec<String>, lease: Option<LeaseId>) -> bool {
    reprobe_saying_why(ctx, paths, lease).await.unwrap_or(false)
}

/// [`reprobe`], for a caller that reports a failure: `Ok(false)` was skipped, `Err` says why
/// the engine could not answer.
pub(crate) async fn reprobe_saying_why(
    ctx: &Ctx,
    paths: Vec<String>,
    lease: Option<LeaseId>,
) -> Result<bool, String> {
    let request = ctx.read(|state| {
        let skipped = is_blocked(state, lease) || paths.is_empty() || !state.catalog.has_scanned();
        (!skipped).then(|| state.catalog.request(Command::Probe).on(paths))
    });
    let Some(request) = request else {
        return Ok(false);
    };
    let fresh = gate::read::<Vec<Repo>>(ctx, &request).await?;
    let fresh = fresh.unwrap_or_default();
    ctx.update(|state| state.catalog.update_repos(&fresh));
    Ok(true)
}

/// Ask about the repositories a confirmed operation is about to change. It must not go on from an
/// old reading, so a failure is `None`, and the list says why.
pub(crate) async fn probe_for_workflow(ctx: &Ctx, paths: Vec<String>) -> Option<Vec<Repo>> {
    let request = ctx.read(|state| state.catalog.request(Command::Probe).on(paths));
    let answer = gate::read::<Vec<Repo>>(ctx, &request).await;
    ctx.update(|state| match answer {
        Ok(fresh) => {
            let fresh = fresh.unwrap_or_default();
            state.catalog.update_repos(&fresh);
            Some(fresh)
        }
        Err(error) => {
            state.catalog.error = Some(error);
            state.catalog.changed = true;
            None
        }
    })
}

impl Catalog {
    fn begin_scan(&mut self) -> bool {
        self.scanning = true;
        self.changed = true;
        true
    }

    fn end_scan(&mut self) {
        self.scanning = false;
        self.scanned = true;
        self.changed = true;
    }

    fn land(&mut self, mut found: Vec<Repo>, others: Others) {
        // By the folders as they are now. Removing one is the only way to undo adding the wrong
        // one, and it can be done while that folder is still being looked through.
        found.retain(|repo| scan_folder::is_inside(&repo.path, &self.folders));
        let mut repos = Vec::new();
        if others == Others::Keep {
            let paths: HashSet<&str> = found.iter().map(|repo| repo.path.as_str()).collect();
            let kept = self.repos.iter();
            let kept = kept.filter(|repo| !paths.contains(repo.path.as_str()));
            repos.extend(kept.map(|repo| Repo::clone(repo)));
        }
        repos.append(&mut found);
        self.known = repos.iter().map(|repo| repo.path.clone()).collect();
        self.set_repos(repos);
    }

    fn land_refresh(&mut self, mut repos: Vec<Repo>) {
        let known: HashSet<&str> = self.known.iter().map(String::as_str).collect();
        // A scan skips the checkouts agents make, so one known from before that is forgotten here.
        // One that is no longer known left with its folder while the engine was asking.
        repos.retain(|repo| !repo.agent_checkout && known.contains(repo.path.as_str()));
        self.known = repos.iter().map(|repo| repo.path.clone()).collect();
        self.set_repos(repos);
    }
}
