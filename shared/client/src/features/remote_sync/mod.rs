//! Asking the remotes what is new, and bringing the branches here and there level with them.

pub(crate) mod checks;
pub(crate) mod plans;
pub(crate) mod resolution;
#[cfg(test)]
mod tests;

use super::repository_catalog::{is_blocked, scan};
use crate::api::window::DialogKind;
use crate::dialogs::{self, Dialog};
use crate::engine::Call;
use crate::operations::run::{self, Batch, Lease, Subject};
use crate::operations::{settle_receipts, Holding, LeaseId, Refusal};
use crate::settings;
use crate::store::router::{self, FollowUp};
use crate::store::{Ctx, State};
use checks::Checks;
use gitdash_core::{
    Command, DirtyTree, ExpectedState, OpResult, PushAccess, Repo, Request, Status,
};
use gitdash_rules::commands::WindowCommand;
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::operation::{BusyKind, WorkflowKind};
use gitdash_rules::remote_sync::auto_stash;
use gitdash_rules::remote_sync::plan::Press;
use gitdash_rules::repository::state::{sync_situation, SyncSituation};
use serde_json::json;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct RemoteSync {
    pub(crate) auto_stash: bool,
    /// When a check that downloads nothing last found a repository's picture of its remote still
    /// true, in seconds since 1970.
    pub(crate) up_to_date_at: HashMap<String, i64>,
    pub(crate) checks: Checks,
    changed: bool,
}

impl RemoteSync {
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

pub(crate) fn restore(state: &mut State) {
    state.remote_sync.auto_stash = state.settings.get("autoStash").unwrap_or_default();
    state.remote_sync.checks = Checks::restore(&state.settings);
}

pub(crate) fn ask_for_auto_stash(ctx: &Ctx) {
    let question = auto_stash::question();
    dialogs::ask(ctx, |_| {
        let turn_on = |ctx: &Ctx| set_auto_stash(ctx, true);
        Some(Dialog::confirm(DialogKind::AutoStash, question, turn_on))
    });
}

pub(crate) fn set_auto_stash(ctx: &Ctx, on: bool) {
    ctx.update(|state| {
        state.remote_sync.auto_stash = on;
        state.remote_sync.changed = true;
    });
    settings::save(ctx, [("autoStash", json!(on))]);
}

/// Consult the same transfer state that drew the footer before routing a shortcut.
pub(crate) fn in_details(ctx: &Ctx, command: WindowCommand, opening: u32, generation: u32) {
    use crate::ports::desktop::DesktopEnvironment;
    use gitdash_rules::details::FrameActions;
    let Some(path) = ctx.read(|s| {
        let (number, repo) = s.details.opened()?;
        if number != opening || !s.matches_transfer(&repo.path, generation) || !available(s) {
            return None;
        }
        let FrameActions::Transfer(actions) = FrameActions::of(
            repo,
            s.remote_sync.auto_stash,
            DesktopEnvironment::current().platform,
        ) else {
            return None;
        };
        (command != WindowCommand::Push || actions.can_push).then(|| repo.path.clone())
    }) else {
        return;
    };

    let here = ctx.clone();
    match command {
        WindowCommand::Push => ctx.spawn(plans::make(here, Press::PushOne, vec![path])),
        WindowCommand::Pull => ctx.spawn(pull(here, path)),
        WindowCommand::SaveOrSync => ctx.spawn(sync(here, path)),
        _ => (),
    }
}

fn available(state: &State) -> bool {
    dialogs::is_free(state) && !dialogs::has_modal(state)
}

pub(crate) fn batch(ctx: &Ctx, command: Option<WindowCommand>, generation: u32) {
    use gitdash_rules::repository_filter::batch::BatchScope;
    use WindowCommand::*;
    let Some((paths, auto_stash)) = ctx.update(|s| {
        if !available(s) || s.details.is_open() {
            return None;
        }
        let view = s.batch_listing(generation)?;
        let scope = match command {
            Some(command) => {
                view.batch_commands
                    .iter()
                    .find(|c| c.command == command && c.available)?
                    .scope
            }
            None if view.batch.fetch.available => BatchScope::Selected,
            None => return None,
        };
        let paths = match scope {
            BatchScope::Selected => &view.targets.selected,
            BatchScope::Pushable => &view.targets.pushable,
            BatchScope::AllPushable => &view.targets.all_pushable,
            BatchScope::AllVisible => &view.targets.all_visible,
        };
        Some((paths.clone(), view.batch.auto_stash))
    }) else {
        return;
    };
    let here = ctx.clone();
    match command {
        None => ctx.spawn(fetch(here, paths)),
        Some(Push | PushAllVisible) => ctx.spawn(plans::make(here, Press::PushSelected, paths)),
        Some(Pull | PullAllVisible) => ctx.spawn(pull_selected(here, paths)),
        Some(SaveOrSync | SyncAllVisible) => {
            ctx.spawn(plans::make(here, Press::SyncSelected { auto_stash }, paths))
        }
        _ => (),
    }
}

/// Download what these repositories' remotes have, without touching a branch or a file.
pub(crate) async fn fetch(ctx: Ctx, paths: Vec<String>) {
    let request = ctx.read(|state| state.catalog.request(Command::Fetch));
    transfer(ctx, BusyKind::Fetching, request, paths).await;
}

/// Pull one repository. Work that is not committed stays in place, and Git refuses if it is in the
/// way.
pub(crate) async fn pull(ctx: Ctx, path: String) {
    pull_with(ctx, vec![path], DirtyTree::Try).await;
}

/// Pull several, where one with work that is not committed is left alone.
pub(crate) async fn pull_selected(ctx: Ctx, paths: Vec<String>) {
    pull_with(ctx, paths, DirtyTree::Protect).await;
}

async fn pull_with(ctx: Ctx, paths: Vec<String>, without_stash: DirtyTree) {
    let paths = each_once(paths);
    let Some(request) = ctx.read(|state| {
        let expected = paths
            .iter()
            .map(|p| state.repo(p).map(|repo| expected_state(&repo)))
            .collect::<Option<Vec<_>>>()?;
        let mut request = state.catalog.request(Command::Pull(expected));
        request.fetch_before_pull = true;
        request.dirty_tree = if state.remote_sync.auto_stash {
            DirtyTree::Stash
        } else {
            without_stash
        };
        Some(request)
    }) else {
        return;
    };
    transfer(ctx, BusyKind::Pulling, request, paths).await;
}

/// What Sync on one repository comes to, which is whatever it is waiting for.
pub(crate) async fn sync(ctx: Ctx, path: String) {
    let situation = ctx.read(|state| state.repo(&path).map(|repo| sync_situation(&repo)));
    match situation {
        None => {}
        Some(SyncSituation::Diverged) => resolution::resolve(ctx, path).await,
        Some(SyncSituation::Push) => {
            plans::make(ctx, Press::SyncOne, vec![path]).await;
        }
        Some(_) => pull(ctx, path).await,
    }
}

/// Ask every remote of one repository, not only the one its branch follows.
pub(crate) async fn fetch_all_remotes(ctx: Ctx, path: String) {
    run_on(ctx, path, Command::FetchAllRemotes).await;
}

/// Keep what the user says about a remote, which decides what a push may be offered for.
pub(crate) async fn set_push_access(ctx: Ctx, path: String, access: PushAccess) {
    run_on(ctx, path, Command::PushAccess(access)).await;
}

/// One command on one repository, which says in Details how it went.
async fn run_on(ctx: Ctx, path: String, command: Command) {
    let call = ctx.read(|state| {
        let subject = subject(&state.repo(&path)?);
        let call = Call::of(&state.catalog.request(command).on([path.clone()]));
        (!is_blocked(state, None)).then_some((subject, call))
    });
    let Some((subject, call)) = call else {
        return;
    };
    let Ok(done) = run::command(&ctx, subject, call, None).await else {
        return;
    };
    router::follow(&ctx, FollowUp::DetailsReceipt(Box::new(done.receipt))).await;
    scan::reprobe(&ctx, vec![path], None).await;
}

/// The engine refuses a whole batch that names a repository twice.
fn each_once(mut paths: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    paths
}

/// One batch that stands alone.
async fn transfer(ctx: Ctx, kind: BusyKind, request: Request, paths: Vec<String>) {
    if paths.is_empty() || ctx.read(|state| is_blocked(state, None)) {
        return;
    }
    let step = Step::new(kind, request, each_once(paths));
    let _ = step.run_and_read_again(&ctx, None).await;
}

/// One batch of a transfer.
struct Step {
    kind: BusyKind,
    request: Request,
    paths: Vec<String>,
    keep_receipts: bool,
}

impl Step {
    fn new(kind: BusyKind, request: Request, paths: Vec<String>) -> Self {
        Self {
            kind,
            request: request.on(paths.clone()),
            paths,
            keep_receipts: true,
        }
    }

    /// Run it. What an earlier operation said about these repositories is forgotten first, so it
    /// cannot be taken for what this one says.
    async fn run(self, ctx: &Ctx, within: Option<LeaseId>) -> Result<Vec<OpResult>, Refusal> {
        let call = Call::of(&self.request);
        router::follow(ctx, FollowUp::ForgetDetailsReceipt(self.paths.clone())).await;
        let batch = Batch {
            kind: self.kind,
            total: self.paths.len() as u32,
            keep_receipts: self.keep_receipts,
            clear: self.paths,
        };
        run::batch(ctx, batch, call, within).await
    }

    /// The same, then the list and Details as it left them.
    async fn run_and_read_again(
        self,
        ctx: &Ctx,
        within: Option<LeaseId>,
    ) -> Result<Vec<OpResult>, Refusal> {
        let results = self.run(ctx, within).await?;
        scan::refresh(ctx, within).await;
        router::follow(ctx, FollowUp::RefreshDetails).await;
        Ok(results)
    }
}

/// Hold everything else off for an operation of several steps.
fn begin(ctx: &Ctx, kind: WorkflowKind) -> Option<Lease> {
    let workflow = Holding::Workflow {
        kind,
        cancelled: false,
    };
    Lease::take(ctx, None, workflow).ok()
}

fn is_stopping(ctx: &Ctx) -> bool {
    ctx.read(|state| state.operations.is_stopping())
}

/// Fetch before anything is decided. Nothing when the user stopped it.
async fn fetch_first(ctx: &Ctx, workflow: &Lease, paths: &[String]) -> Option<Vec<OpResult>> {
    let request = ctx.read(|state| state.catalog.request(Command::Fetch));
    let step = Step::new(BusyKind::Fetching, request, paths.to_vec());
    let results = step.run(ctx, Some(workflow.id())).await.ok()?;
    (!is_stopping(ctx)).then_some(results)
}

/// The repositories as that fetch left them, or why they could not be read. Nothing when the user
/// stopped it.
async fn read_fetched(ctx: &Ctx, paths: &[String]) -> Option<Result<Vec<Repo>, String>> {
    let fresh = read_again(ctx, paths).await;
    if fresh.is_ok() && !is_stopping(ctx) {
        router::follow(ctx, FollowUp::RefreshDetailsOf(paths.to_vec())).await;
    }
    (!is_stopping(ctx)).then_some(fresh)
}

async fn read_again(ctx: &Ctx, paths: &[String]) -> Result<Vec<Repo>, String> {
    let fresh = scan::probe_for_workflow(ctx, paths.to_vec()).await;
    fresh.ok_or_else(|| {
        let reason = ctx.read(|state| state.catalog.error().map(str::to_string));
        reason.unwrap_or_default()
    })
}

/// Say why an operation went no further, in the place where its result would be.
async fn stop(ctx: &Ctx, repo: &Repo, message: String) {
    let result = OpResult::new(&repo.path, &repo.rel, Status::Manual, message);
    let receipt = Receipt::from(&result);
    ctx.update(|state| state.operations.receipts.record(receipt.clone()));
    settle_receipts(ctx);
    router::follow(ctx, FollowUp::DetailsReceipt(Box::new(receipt))).await;
}

fn subject(repo: &Repo) -> Subject {
    Subject {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
    }
}

/// What the engine compares a repository with before it changes it. Anything that moved since stops
/// that repository.
pub(crate) fn expected_state(repo: &Repo) -> ExpectedState {
    ExpectedState {
        path: repo.path.clone(),
        branch: repo.branch.clone(),
        upstream: repo.upstream_local_ref.clone(),
        remote: repo.upstream_remote.clone(),
        remote_ref: repo.upstream_remote_ref.clone(),
        head: repo.head_oid.clone(),
        target: repo.upstream_oid.clone(),
    }
}
