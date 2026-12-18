//! Resolve and Pull with: bring one branch and its upstream together after both have moved on.

use super::{begin, expected_state, fetch_first, is_stopping, read_again, read_fetched};
use super::{stop, subject, Step};
use crate::api::window::DialogKind;
use crate::dialogs::plan::{self, Planned};
use crate::dialogs::Dialog;
use crate::engine::Call;
use crate::features::repository_catalog::is_blocked;
use crate::operations::run::{self, Lease};
use crate::operations::settle_receipts;
use crate::store::router::{self, FollowUp};
use crate::store::Ctx;
use gitdash_core::{Command, HistoryOp, HistoryOpts, OpResult, Repo, ResetMode, Status};
use gitdash_rules::dialog::{Choice, Confirmation};
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::operation::{BusyKind, WorkflowKind};
use gitdash_rules::remote_sync::resolution::{self, Method, Press};
use std::rc::Rc;

/// Ask how to bring them together, then push the result.
pub(crate) async fn resolve(ctx: Ctx, path: String) {
    make(ctx, path, Press::Resolve).await;
}

/// Only the half that happens here, in a way that has been chosen already.
pub(crate) async fn pull(ctx: Ctx, path: String, method: Method) {
    make(ctx, path, Press::Pull(method)).await;
}

async fn make(ctx: Ctx, path: String, press: Press) {
    let pressed = ctx.read(|state| {
        let repo = state.repo(&path)?;
        (!is_blocked(state, None)).then_some(repo)
    });
    let Some(pressed) = pressed else {
        return;
    };
    plan::plan(&ctx, |ctx| async move {
        let fresh = fetch_and_pin(&ctx, press, &pressed).await?;
        Some(Planned::ask(question(press, Rc::new(fresh))))
    })
    .await;
}

/// The repository as a fetch has just left it, when that is something to resolve. Its commits are
/// what the confirmation names and what the operation is held to.
async fn fetch_and_pin(ctx: &Ctx, press: Press, pressed: &Repo) -> Option<Repo> {
    if pressed.upstream.is_empty() {
        stop(ctx, pressed, resolution::no_upstream(pressed)).await;
        return None;
    }
    let paths = [pressed.path.clone()];
    let workflow = begin(ctx, WorkflowKind::HistoryPlanning)?;
    let results = fetch_first(ctx, &workflow, &paths).await?;
    // Any other result has said for itself why there is nothing to go on with.
    let fetched = |result: &OpResult| result.path == pressed.path && is_fetched(result);
    if !results.iter().any(fetched) {
        return None;
    }
    let fresh = match read_fetched(ctx, &paths).await? {
        Ok(fresh) => fresh,
        Err(reason) => {
            let message = resolution::not_read_again(press, pressed, &reason);
            stop(ctx, pressed, message).await;
            return None;
        }
    };
    let Some(fresh) = fresh.into_iter().find(|repo| repo.path == pressed.path) else {
        stop(ctx, pressed, resolution::disappeared(press, pressed)).await;
        return None;
    };
    if let Some(reason) = resolution::refusal(press, &fresh) {
        stop(ctx, &fresh, reason).await;
        return None;
    }
    Some(fresh)
}

fn is_fetched(result: &OpResult) -> bool {
    matches!(result.status, Status::Fetched)
}

fn question(press: Press, repo: Rc<Repo>) -> Dialog {
    let (methods, labels): (Vec<Method>, Vec<String>) =
        resolution::choices(press, &repo).into_iter().unzip();
    let confirmation = Confirmation {
        title: resolution::title(press, &repo),
        message: resolution::message(press, &repo),
        actions: labels
            .into_iter()
            .map(|label| Choice {
                label,
                danger: false,
            })
            .collect(),
        // Merge or rebase is a real choice, so Enter must not make it.
        no_default: press == Press::Resolve,
        dismiss: "Cancel".to_string(),
    };
    let kind = match press {
        Press::Pull(_) => DialogKind::PullWith,
        Press::Resolve => DialogKind::ResolveSync,
    };
    Dialog::choose(kind, confirmation, move |ctx, choice| {
        let method = methods[choice as usize];
        let push = press == Press::Resolve && resolution::pushes_after(&repo);
        let kind = match (method, push) {
            (Method::Merge, false) => WorkflowKind::Merge,
            (Method::Merge, true) => WorkflowKind::MergeThenPush,
            (Method::Rebase, false) => WorkflowKind::Rebase,
            (Method::Rebase, true) => WorkflowKind::RebaseThenPush,
        };
        if let Some(workflow) = begin(ctx, kind) {
            ctx.spawn(carry_out(ctx.clone(), press, method, repo, workflow));
        }
    })
    .when_free()
}

async fn carry_out(ctx: Ctx, press: Press, method: Method, repo: Rc<Repo>, workflow: Lease) {
    let Some((integrated, current)) = integrate(&ctx, method, &repo, &workflow).await else {
        return;
    };
    if press != Press::Resolve || !resolution::is_integrated(&integrated) {
        return;
    }
    let pushes = resolution::pushes_after(&repo);
    if pushes && is_stopping(&ctx) {
        let message = resolution::stopped_before_push(method, &integrated);
        return stop(&ctx, &repo, message).await;
    }
    let checked = resolution::check_before_push(method, &repo, &integrated, current.as_ref());
    if let Err(reason) = checked {
        return stop(&ctx, current.as_ref().unwrap_or(&repo), reason).await;
    }
    if let Some(current) = current.filter(|_| pushes) {
        push(&ctx, method, &integrated, &current, &workflow).await;
    }
}

/// The history step, and the repository as it left it. Nothing when it did not run or gave no
/// result.
async fn integrate(
    ctx: &Ctx,
    method: Method,
    repo: &Repo,
    workflow: &Lease,
) -> Option<(OpResult, Option<Repo>)> {
    let upstream = repo.upstream_local_ref.clone();
    let command = Command::History {
        operation: match method {
            Method::Merge => HistoryOp::Merge(upstream.clone()),
            Method::Rebase => HistoryOp::Rebase(upstream.clone()),
        },
        options: HistoryOpts {
            at: None,
            to: None,
            checkout: false,
            message: None,
            out: None,
            expected_branch: Some(repo.branch.clone()),
            expected_upstream: Some(upstream),
            expected_head: Some(repo.head_oid.clone()),
            expected_target: Some(repo.upstream_oid.clone()),
            expected_operation: None,
            force: false,
            mode: ResetMode::Mixed,
        },
    };
    let paths = [repo.path.clone()];
    let call = ctx.read(|state| Call::of(&state.catalog.request(command).on(paths.clone())));
    let within = Some(workflow.id());
    let done = run::command(ctx, subject(repo), call, within).await;
    let done = done.ok()?;
    router::follow(ctx, FollowUp::DetailsReceipt(Box::new(done.receipt))).await;
    router::follow(ctx, FollowUp::HistoryRewritten(repo.path.clone())).await;
    router::follow(ctx, FollowUp::RefreshDetailsOf(paths.to_vec())).await;
    // Read even after a Cancel, because the list has to show what has been done.
    let fresh = read_again(ctx, &paths).await.unwrap_or_default();
    let current = fresh.into_iter().find(|fresh| fresh.path == repo.path);
    Some((done.result?, current))
}

/// Push what the history step made, and say how both went in one message.
async fn push(ctx: &Ctx, method: Method, integrated: &OpResult, repo: &Repo, workflow: &Lease) {
    let command = Command::Push(vec![expected_state(repo)]);
    let request = ctx.read(|state| state.catalog.request(command));
    let step = Step::new(BusyKind::Pushing, request, vec![repo.path.clone()]);
    let Ok(results) = step.run_and_read_again(ctx, Some(workflow.id())).await else {
        // Only a Cancel refuses it here.
        let message = resolution::stopped_before_push(method, integrated);
        return stop(ctx, repo, message).await;
    };
    let Some(mut pushed) = results.into_iter().find(|result| result.path == repo.path) else {
        let error = ctx.read(|state| state.operations.run_error().map(str::to_string));
        let message = resolution::push_said_nothing(method, integrated, error.as_deref());
        return stop(ctx, repo, message).await;
    };
    pushed.message = resolution::pushed(method, integrated, &pushed);
    let receipt = Receipt::from(&pushed);
    ctx.update(|state| state.operations.receipts.replace(receipt.clone()));
    settle_receipts(ctx);
    router::follow(ctx, FollowUp::DetailsReceipt(Box::new(receipt))).await;
}
