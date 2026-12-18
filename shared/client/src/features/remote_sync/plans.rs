//! Push and Sync: fetch, show what that makes possible, then do exactly that.

use super::{begin, each_once, expected_state, fetch_first, is_stopping, read_fetched, Step};
use crate::api::window::{DialogContent, DialogKind};
use crate::dialogs::plan::{self, Planned};
use crate::dialogs::{Dialog, Reply};
use crate::features::repository_catalog::is_blocked;
use crate::operations::run::Lease;
use crate::store::Ctx;
use gitdash_core::{Command, DirtyTree, Repo};
use gitdash_rules::dialog::Countdown;
use gitdash_rules::operation::{BusyKind, WorkflowKind};
use gitdash_rules::remote_sync::plan::{Fetched, Plan, Press, NOTHING_SAID};
use gitdash_rules::remote_sync::plan_view::{all_level, PlanView};
use std::rc::Rc;

/// The user asked to push or sync these. A plan with nothing in it to decide is carried out, and
/// any other is shown.
pub(crate) async fn make(ctx: Ctx, press: Press, paths: Vec<String>) {
    let pressed: Vec<Repo> = ctx.read(|state| {
        let paths = each_once(paths);
        let repos = paths.iter().filter_map(|path| state.repo(path));
        repos.collect()
    });
    // Asked before the plan is, because a press that comes to nothing must not make the plan that
    // is on its way out of date.
    if pressed.is_empty() || ctx.read(|state| is_blocked(state, None)) {
        return;
    }
    plan::plan(&ctx, |ctx| async move {
        let plan = Rc::new(decide(&ctx, press, pressed).await?);
        let dialog = confirmation(plan.clone());
        Some(if plan.applies_at_once() {
            Planned::routine(dialog, move |ctx| start(ctx, plan))
        } else {
            Planned::ask(dialog)
        })
    })
    .await;
}

/// `None` when the user stopped it.
async fn decide(ctx: &Ctx, press: Press, pressed: Vec<Repo>) -> Option<Plan> {
    let paths = paths(&pressed);
    let workflow = begin(
        ctx,
        match press {
            Press::SyncSelected { .. } => WorkflowKind::SyncPlanning,
            _ => WorkflowKind::PushPlanning,
        },
    )?;
    let results = fetch_first(ctx, &workflow, &paths).await?;
    let error = ctx.read(|state| state.operations.run_error().map(str::to_string));
    let fresh = read_fetched(ctx, &paths).await?;
    let by_path = |result: gitdash_core::OpResult| (result.path.clone(), result);
    let fetched = Fetched {
        pressed,
        fresh: fresh.map(|repos| {
            let repos = repos.into_iter();
            repos.map(|repo| (repo.path.clone(), repo)).collect()
        }),
        results: results.into_iter().map(by_path).collect(),
        no_result: error.unwrap_or_else(|| NOTHING_SAID.to_string()),
    };
    Some(Plan::of(press, &fetched))
}

fn confirmation(plan: Rc<Plan>) -> Dialog {
    let kind = match plan.press {
        Press::PushOne | Press::PushSelected => DialogKind::Push,
        Press::SyncOne | Press::SyncSelected { .. } => DialogKind::Sync,
    };
    if let Some(report) = all_level(&plan) {
        return Dialog::confirm(kind, report, |_| {}).ending(Countdown::to_close());
    }
    let view = PlanView::of(&plan);
    let routine = plan.is_routine();
    let dialog = Dialog::new(
        kind,
        DialogContent::Plan { plan: view },
        move |ctx, _: Reply| {
            start(ctx, plan);
        },
    );
    if routine {
        dialog.when_free().ending(Countdown::to_act())
    } else {
        dialog.when_free()
    }
}

/// Carry a plan out. False when there is nothing in it, or something else took the lease first.
fn start(ctx: &Ctx, plan: Rc<Plan>) -> bool {
    if !plan.has_work() {
        return false;
    }
    let kind = match plan.press {
        Press::SyncSelected { .. } => WorkflowKind::SyncPlan,
        _ => WorkflowKind::PushPlan,
    };
    let workflow = begin(ctx, kind);
    let started = workflow.is_some();
    if let Some(workflow) = workflow {
        ctx.spawn(carry_out(ctx.clone(), plan, workflow));
    }
    started
}

/// Exactly the repositories in the plan, each only while it is still as the plan shows it.
async fn carry_out(ctx: Ctx, plan: Rc<Plan>, workflow: Lease) {
    let pulls: Vec<&Repo> = plan.pulls().collect();
    if !pulls.is_empty() {
        let expected = pulls.iter().map(|repo| expected_state(repo)).collect();
        let mut request = ctx.read(|state| state.catalog.request(Command::Pull(expected)));
        request.dirty_tree = match plan.press {
            Press::SyncSelected { auto_stash: true } => DirtyTree::Stash,
            _ => DirtyTree::Protect,
        };
        let step = Step::new(BusyKind::Pulling, request, paths(pulls));
        let pulled = step.run_and_read_again(&ctx, Some(workflow.id())).await;
        if pulled.is_err() || is_stopping(&ctx) {
            return;
        }
    }
    let pushes: Vec<&Repo> = plan.pushes().collect();
    if !pushes.is_empty() {
        let expected = pushes.iter().map(|repo| expected_state(repo)).collect();
        let mut request = ctx.read(|state| state.catalog.request(Command::Push(expected)));
        request.push_read_only = plan.press == Press::PushOne;
        let step = Step::new(BusyKind::Pushing, request, paths(pushes));
        let _ = step.run_and_read_again(&ctx, Some(workflow.id())).await;
    }
}

fn paths<'a>(repos: impl IntoIterator<Item = &'a Repo>) -> Vec<String> {
    repos.into_iter().map(|repo| repo.path.clone()).collect()
}
