//! Discard, its Undo, and forgetting a recovery: each planned, shown, confirmed, then shown again.
//!
//! A plan's confirmation token is the engine's permission to write exactly what was reviewed. It
//! lives only in the answer of the dialog that shows the plan, and goes to the engine and nowhere
//! else: not into a view, a receipt or the engine log (which hides it).

use super::{refresh, target, Target};
use crate::api::window::{DialogContent, DialogKind};
use crate::dialogs::plan::{self, Planned};
use crate::dialogs::{Dialog, Reply};
use crate::engine::Call;
use crate::operations::gate;
use crate::operations::run::Lease;
use crate::operations::Holding;
use crate::store::{Ctx, State};
use gitdash_core::{
    Command, DiscardConfirmation, DiscardOperation as Operation, DiscardOperationResult,
    DiscardRecoveryDropResult, DiscardRecoveryDropStatus, DiscardRecoveryInventory,
    DiscardRecoveryMode as Mode, DiscardRecoverySummary, DiscardStatus, Request,
};
use gitdash_rules::working_tree::discard::{self as rules, DiscardDialog, Surface, Workflow};
use serde::de::DeserializeOwned;

use crate::api::working_tree::{InventoryPhase, RecoveriesView};

#[derive(Default)]
pub(crate) struct Discard {
    /// Set while a plan is read or carried out.
    flow: Option<Flow>,
    flows: u32,
    recoveries: Recoveries,
}

#[derive(Clone, Copy)]
struct Flow {
    number: u32,
    /// Goes up with every flow, so a late end cannot close a newer one.
    id: u32,
}

#[derive(Default)]
struct Recoveries {
    repo: Option<String>,
    read: u32,
    phase: InventoryPhase,
    list: Vec<DiscardRecoverySummary>,
    error: Option<String>,
}

impl Discard {
    pub(crate) fn is_busy(&self) -> bool {
        self.flow.is_some()
    }

    pub(crate) fn recoveries_view(&self) -> RecoveriesView {
        let recoveries = &self.recoveries;
        RecoveriesView {
            phase: recoveries.phase,
            error: recoveries
                .error
                .as_deref()
                .map(|error| rules::inventory_refresh_failed(error, !recoveries.list.is_empty())),
            recoveries: recoveries.list.iter().map(rules::recovery_view).collect(),
        }
    }
}

pub(super) fn details_replaced(state: &mut State) {
    let discard = &mut state.working_tree.discard;
    discard.flow = None;
    discard.recoveries = Recoveries {
        read: discard.recoveries.read + 1,
        ..Recoveries::default()
    };
    state.working_tree.touch();
    state.dialogs.close_kind(DialogKind::Discard);
}

/// A plan the user is looking at. The token is in `review`.
#[derive(Clone)]
pub(super) struct Reviewed {
    pub(super) number: u32,
    pub(super) review: DiscardOperationResult,
    /// What the title calls the paths.
    pub(super) label: String,
}

fn show(state: &mut State, dialog: DiscardDialog, on_answer: impl FnOnce(&Ctx, u32) + 'static) {
    let actions = dialog.actions.len() as u32;
    let content = DialogContent::Discard {
        dialog: Box::new(dialog),
    };
    let dialog = Dialog::new(DialogKind::Discard, content, move |ctx, reply: Reply| {
        if reply.choice < actions {
            on_answer(ctx, reply.choice);
        }
    });
    state.dialogs.open(dialog);
}

fn report(state: &mut State, workflow: Workflow, message: &str) {
    show(
        state,
        rules::error_dialog(Some(workflow), message),
        |_, _| {},
    );
}

/// Start a flow, or say why one cannot start. The progress dialog goes up first, so the plan the
/// caller then starts is the newest thing in front of the user.
fn begin(ctx: &Ctx, workflow: Workflow, paths: usize, applying: bool) -> Option<(Target, Flow)> {
    ctx.update(|state| {
        if state.working_tree.discard.flow.is_some() {
            return None;
        }
        let target = target(state)?;
        if !applying && (state.catalog.is_scanning() || !state.operations.is_idle()) {
            report(state, workflow, rules::BUSY);
            return None;
        }
        state.working_tree.discard.flows += 1;
        let id = state.working_tree.discard.flows;
        let flow = Flow {
            number: target.number,
            id,
        };
        state.working_tree.discard.flow = Some(flow);
        state.working_tree.touch();
        show(
            state,
            rules::progress_dialog(workflow, applying, paths),
            |_, _| {},
        );
        Some((target, flow))
    })
}

/// End a flow. False when Details has moved on since it began, and nothing may be shown.
fn end(state: &mut State, flow: Flow) -> bool {
    let discard = &mut state.working_tree.discard;
    let current = discard
        .flow
        .is_some_and(|now| now.id == flow.id && now.number == flow.number);
    if current {
        discard.flow = None;
        state.working_tree.touch();
    }
    current
}

/// The engine's answer: its JSON, or what stands in for an empty one, or why there is none.
async fn ask<T: DeserializeOwned + Send + 'static>(
    ctx: &Ctx,
    call: Call,
    lease: &Lease,
    missing: T,
) -> Result<T, String> {
    let output = gate::call(ctx, call, Some(lease.id()))
        .await
        .map_err(|failure| failure.to_string())?;
    let text = output.stdout.trim();
    if text.is_empty() {
        return Ok(missing);
    }
    serde_json::from_str(text)
        .map_err(|error| format!("The engine sent an answer GitDash can't read: {error}"))
}

fn missing_result(repo: &str, operation: Operation, mode: Option<Mode>) -> DiscardOperationResult {
    DiscardOperationResult {
        operation,
        recovery_mode: mode,
        repo: repo.to_string(),
        status: DiscardStatus::Failed,
        message: "The discard engine returned no operation result.".to_string(),
        ..DiscardOperationResult::default()
    }
}

fn request(ctx: &Ctx, path: &str, command: Command, dry_run: bool) -> Request {
    ctx.read(|state| {
        let mut request = state.catalog.request(command).on([path.to_string()]);
        request.dry_run = dry_run;
        request
    })
}

/// Plan a discard of exactly these paths. `label` names them in the dialog's title.
pub(crate) async fn request_discard(ctx: Ctx, paths: Vec<String>, label: String) {
    if paths.is_empty() {
        return;
    }
    let count = paths.len();
    let command = Command::Discard {
        paths,
        confirmation: None,
    };
    request_plan(ctx, Operation::Discard, command, count, label).await;
}

pub(crate) async fn request_undo(ctx: Ctx, recovery_id: String) {
    if recovery_id.is_empty() {
        return;
    }
    let unsealed = ctx.update(|state| {
        let discard = &state.working_tree.discard;
        let known = discard.recoveries.list.iter();
        let unsealed = discard.flow.is_none()
            && known
                .filter(|recovery| recovery.recovery_id == recovery_id)
                .any(|recovery| !recovery.sealed);
        if unsealed {
            report(state, Workflow::Undo, rules::UNSEALED);
        }
        unsealed
    });
    if !unsealed {
        let command = Command::UndoDiscard {
            recovery_id: recovery_id.clone(),
            confirmation_token: None,
        };
        request_plan(ctx, Operation::Undo, command, 0, recovery_id).await;
    }
}

async fn request_plan(
    ctx: Ctx,
    operation: Operation,
    command: Command,
    paths: usize,
    label: String,
) {
    let workflow = Workflow::from(operation);
    let Some((target, flow)) = begin(&ctx, workflow, paths, false) else {
        return;
    };
    let call = Call::of(&request(&ctx, &target.repo.path, command, false));
    plan::plan(&ctx, move |ctx| async move {
        // Held while the plan is read, so nothing changes the tree between the plan and its review.
        let lease = Lease::take(&ctx, None, Holding::Transaction);
        let answer = match &lease {
            Ok(lease) => {
                let missing = missing_result(&target.repo.path, operation, None);
                ask(&ctx, call, lease, missing).await
            }
            Err(_) => Err(rules::OTHER_RUNNING.to_string()),
        };
        drop(lease);
        if !ctx.update(|state| end(state, flow)) {
            return None;
        }
        let review = answer.and_then(|plan| {
            rules::planned(&plan, &target.repo.path, operation)?;
            Ok(plan)
        });
        let (dialog, reviewed) = match review {
            Err(message) => (rules::error_dialog(Some(workflow), &message), None),
            Ok(review) => {
                let dialog = rules::review_dialog(&review, &label, None);
                let reviewed = Reviewed {
                    number: target.number,
                    review,
                    label,
                };
                (dialog, Some(reviewed))
            }
        };
        Some(Planned::ask(review_answer(dialog, reviewed)))
    })
    .await;
    ctx.update(|state| end(state, flow));
}

fn review_answer(dialog: DiscardDialog, reviewed: Option<Reviewed>) -> Dialog {
    let actions = dialog.actions.len() as u32;
    let content = DialogContent::Discard {
        dialog: Box::new(dialog),
    };
    Dialog::new(DialogKind::Discard, content, move |ctx, reply: Reply| {
        let Some(reviewed) = reviewed.filter(|_| reply.choice < actions) else {
            return;
        };
        let mode = match reviewed.review.operation {
            Operation::Discard if reply.choice == 0 => Some(Mode::Omit),
            Operation::Discard => Some(Mode::Create),
            Operation::Undo => None,
        };
        ctx.spawn(confirm(ctx.clone(), reviewed, mode));
    })
}

/// Carry out a reviewed plan with the recovery mode chosen for it.
pub(super) async fn confirm(ctx: Ctx, reviewed: Reviewed, mode: Option<Mode>) {
    let Reviewed {
        number,
        review,
        label,
    } = reviewed;
    let allowed = ctx.read(|state| {
        let target = target(state)?;
        let allowed = target.number == number
            && rules::may_confirm(&review, &target.repo.path, mode)
            && !state.working_tree.is_busy();
        allowed.then_some(target)
    });
    if allowed.is_none() {
        return;
    }
    let operation = review.operation;
    let workflow = Workflow::from(operation);
    let Some((target, flow)) = begin(&ctx, workflow, review.paths.len(), true) else {
        return;
    };
    let read = begin_inventory(&ctx, &target.repo.path);
    let command = match (operation, mode) {
        (Operation::Discard, Some(recovery_mode)) => Command::Discard {
            paths: review.paths.iter().map(|path| path.path.clone()).collect(),
            confirmation: Some(DiscardConfirmation {
                token: review.confirmation_token.clone(),
                recovery_mode,
            }),
        },
        _ => Command::UndoDiscard {
            recovery_id: review.recovery_id.clone(),
            confirmation_token: Some(review.confirmation_token.clone()),
        },
    };
    let call = Call::of(&request(&ctx, &target.repo.path, command, false));
    let Ok(lease) = Lease::take(&ctx, None, Holding::Transaction) else {
        ctx.update(|state| {
            if end(state, flow) {
                fail_inventory(state, read, rules::INVENTORY_BUSY);
                report(state, workflow, rules::OTHER_RUNNING);
            }
        });
        return;
    };
    let missing = missing_result(&target.repo.path, operation, mode);
    let answer = ask(&ctx, call, &lease, missing).await;
    let failures = refresh(&ctx, &target, lease.id()).await;
    let inventory = read_inventory(&ctx, &target.repo.path).await;
    drop(lease);

    ctx.update(|state| {
        if !end(state, flow) {
            return;
        }
        publish_inventory(state, read, &target.repo.path, inventory);
        let warning = rules::refresh_warning(workflow, &failures);
        let result = match answer {
            Ok(result) => result,
            Err(message) => {
                let message = match &warning {
                    Some(warning) => format!("{message} {warning}"),
                    None => message,
                };
                return report(state, workflow, &message);
            }
        };
        match rules::confirmed(&result, &target.repo.path, operation, mode) {
            Err(message) => report(state, workflow, &message),
            Ok(Surface::Review) => {
                let dialog = rules::review_dialog(&result, &label, warning.as_deref());
                let reviewed = Reviewed {
                    number,
                    review: result,
                    label,
                };
                state.dialogs.open(review_answer(dialog, Some(reviewed)));
            }
            Ok(Surface::Receipt) => {
                let dialog = rules::receipt_dialog(&result, warning.as_deref());
                let recovery_id = result.recovery_id;
                show(state, dialog, move |ctx, _| {
                    ctx.spawn(request_undo(ctx.clone(), recovery_id));
                });
            }
        }
    });
}

pub(crate) async fn request_forget(ctx: Ctx, recovery_id: String) {
    let recovery = ctx.read(|state| {
        let known = state.working_tree.discard.recoveries.list.iter();
        known
            .into_iter()
            .find(|recovery| recovery.recovery_id == recovery_id)
            .cloned()
    });
    let Some(recovery) = recovery else {
        return;
    };
    let Some((target, flow)) = begin(&ctx, Workflow::Forget, recovery.paths.len(), false) else {
        return;
    };
    let call = Call::of(&request(
        &ctx,
        &target.repo.path,
        drop_command(&recovery),
        true,
    ));
    plan::plan(&ctx, move |ctx| async move {
        let lease = Lease::take(&ctx, None, Holding::Transaction);
        let answer = match &lease {
            Ok(lease) => {
                let missing = missing_drop(&target.repo.path, &recovery);
                ask(&ctx, call, lease, missing).await
            }
            Err(_) => Err(rules::OTHER_RUNNING.to_string()),
        };
        drop(lease);
        if !ctx.update(|state| end(state, flow)) {
            return None;
        }
        let plan = answer.and_then(|plan| {
            rules::planned_drop(&target.repo.path, &recovery, &plan).map(|()| plan)
        });
        let dialog = match plan {
            Err(message) => {
                let dialog = rules::error_dialog(Some(Workflow::Forget), &message);
                Dialog::new(
                    DialogKind::Discard,
                    DialogContent::Discard {
                        dialog: Box::new(dialog),
                    },
                    |_, _: Reply| {},
                )
            }
            Ok(plan) => forget_answer(target.number, recovery, plan, None),
        };
        Some(Planned::ask(dialog))
    })
    .await;
    ctx.update(|state| end(state, flow));
}

fn drop_command(recovery: &DiscardRecoverySummary) -> Command {
    Command::DropDiscardRecovery {
        recovery_id: recovery.recovery_id.clone(),
        expected_recovery_oid: recovery.expected_recovery_oid.clone(),
    }
}

fn missing_drop(repo: &str, recovery: &DiscardRecoverySummary) -> DiscardRecoveryDropResult {
    DiscardRecoveryDropResult {
        repo: repo.to_string(),
        recovery_id: recovery.recovery_id.clone(),
        expected_recovery_oid: recovery.expected_recovery_oid.clone(),
        status: DiscardRecoveryDropStatus::Refused,
        message: "The discard engine returned no recovery result.".to_string(),
    }
}

fn forget_answer(
    number: u32,
    recovery: DiscardRecoverySummary,
    plan: DiscardRecoveryDropResult,
    warning: Option<&str>,
) -> Dialog {
    let dialog = rules::drop_review_dialog(&plan, &recovery, warning);
    let ready = plan.status == DiscardRecoveryDropStatus::Ready;
    let content = DialogContent::Discard {
        dialog: Box::new(dialog),
    };
    Dialog::new(DialogKind::Discard, content, move |ctx, reply: Reply| {
        if ready && reply.choice == 0 {
            ctx.spawn(confirm_forget(ctx.clone(), number, recovery, plan));
        }
    })
}

async fn confirm_forget(
    ctx: Ctx,
    number: u32,
    recovery: DiscardRecoverySummary,
    plan: DiscardRecoveryDropResult,
) {
    let allowed = ctx.read(|state| {
        let target = target(state)?;
        let allowed = target.number == number
            && plan.status == DiscardRecoveryDropStatus::Ready
            && rules::drop_contract_error(&target.repo.path, &recovery, &plan).is_none()
            && !state.working_tree.is_busy();
        allowed.then_some(())
    });
    if allowed.is_none() {
        return;
    }
    let Some((target, flow)) = begin(&ctx, Workflow::Forget, recovery.paths.len(), true) else {
        return;
    };
    let read = begin_inventory(&ctx, &target.repo.path);
    let call = Call::of(&request(
        &ctx,
        &target.repo.path,
        drop_command(&recovery),
        false,
    ));
    let Ok(lease) = Lease::take(&ctx, None, Holding::Transaction) else {
        ctx.update(|state| {
            if end(state, flow) {
                fail_inventory(state, read, rules::INVENTORY_BUSY);
                report(state, Workflow::Forget, rules::OTHER_RUNNING);
            }
        });
        return;
    };
    let missing = missing_drop(&target.repo.path, &recovery);
    let answer = ask(&ctx, call, &lease, missing).await;
    let inventory = read_inventory(&ctx, &target.repo.path).await;
    drop(lease);
    ctx.update(|state| {
        if !end(state, flow) {
            return;
        }
        publish_inventory(state, read, &target.repo.path, inventory);
        let result = match answer {
            Ok(result) => result,
            Err(message) => return report(state, Workflow::Forget, &message),
        };
        match rules::confirmed_drop(&target.repo.path, &recovery, &result) {
            Err(message) => report(state, Workflow::Forget, &message),
            Ok(Surface::Review) => {
                state
                    .dialogs
                    .open(forget_answer(number, recovery, result, None));
            }
            Ok(Surface::Receipt) => {
                let dialog = rules::drop_receipt_dialog(&result, &recovery, None);
                show(state, dialog, |_, _| {});
            }
        }
    });
}

pub(crate) async fn load_recoveries(ctx: Ctx) {
    let Some(path) = ctx.read(|state| target(state).map(|target| target.repo.path.clone())) else {
        return;
    };
    let read = begin_inventory(&ctx, &path);
    let inventory = read_inventory(&ctx, &path).await;
    ctx.update(|state| publish_inventory(state, read, &path, inventory));
}

fn begin_inventory(ctx: &Ctx, path: &str) -> u32 {
    ctx.update(|state| {
        let recoveries = &mut state.working_tree.discard.recoveries;
        recoveries.read += 1;
        if recoveries.repo.as_deref() != Some(path) {
            recoveries.list.clear();
        }
        recoveries.repo = Some(path.to_string());
        recoveries.phase = InventoryPhase::Loading;
        recoveries.error = None;
        let read = recoveries.read;
        state.working_tree.touch();
        read
    })
}

async fn read_inventory(ctx: &Ctx, path: &str) -> Result<DiscardRecoveryInventory, String> {
    let request = request(ctx, path, Command::ListDiscardRecoveries, false);
    let inventory = gate::read::<DiscardRecoveryInventory>(ctx, &request).await?;
    Ok(inventory.unwrap_or_default())
}

fn publish_inventory(
    state: &mut State,
    read: u32,
    path: &str,
    inventory: Result<DiscardRecoveryInventory, String>,
) {
    let recoveries = &mut state.working_tree.discard.recoveries;
    if recoveries.read != read || recoveries.repo.as_deref() != Some(path) {
        return;
    }
    match inventory.and_then(|inventory| rules::inventory(path, &inventory)) {
        Ok(list) => {
            recoveries.list = list;
            recoveries.phase = InventoryPhase::Ready;
            recoveries.error = None;
        }
        Err(error) => {
            recoveries.phase = InventoryPhase::Error;
            recoveries.error = Some(error);
        }
    }
    state.working_tree.touch();
}

fn fail_inventory(state: &mut State, read: u32, message: &str) {
    let path = state.working_tree.discard.recoveries.repo.clone();
    if let Some(path) = path {
        publish_inventory(state, read, &path, Err(message.to_string()));
    }
}
