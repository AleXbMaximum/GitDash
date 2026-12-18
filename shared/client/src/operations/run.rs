//! Running changes under a lease, and keeping their receipts.

use super::gate::{self, Failure};
use super::{settle_receipts, Holding, LeaseId, Refusal};
use crate::engine::{self, Call};
use crate::store::router::{self, FollowUp};
use crate::store::Ctx;
use gitdash_core::{OpResult, Reason, Status};
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::operation::BusyKind;
use std::sync::{Arc, Mutex};

/// The right to change repositories, given back when this is dropped.
pub(crate) struct Lease {
    ctx: Ctx,
    id: LeaseId,
}

impl Lease {
    pub(crate) fn take(
        ctx: &Ctx,
        parent: Option<LeaseId>,
        holding: Holding,
    ) -> Result<Self, Refusal> {
        let id = ctx.update(|state| state.operations.take(parent, holding))?;
        Ok(Self {
            ctx: ctx.clone(),
            id,
        })
    }

    pub(crate) fn id(&self) -> LeaseId {
        self.id
    }

    /// Keep the lease past the work that took it, as a test that stands for another holder must.
    #[cfg(test)]
    pub(crate) fn into_id(self) -> LeaseId {
        let id = self.id;
        std::mem::forget(self);
        id
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.ctx.update(|state| state.operations.end(self.id));
    }
}

/// The repository a single command is about, for the receipt it leaves.
#[derive(Clone, Debug)]
pub(crate) struct Subject {
    pub(crate) path: String,
    pub(crate) rel: String,
}

pub(crate) struct CommandRun {
    /// What the engine answered. `None` when it failed without an answer.
    pub(crate) result: Option<OpResult>,
    /// What the user is told, which always exists once the command has started.
    pub(crate) receipt: Receipt,
}

/// Run one command on one repository and keep its receipt.
///
/// `parent` is a workflow to run inside, or a transaction to run as part of. `Err` means the lock
/// refused it and nothing ran.
pub(crate) async fn command(
    ctx: &Ctx,
    subject: Subject,
    call: Call,
    parent: Option<LeaseId>,
) -> Result<CommandRun, Refusal> {
    let within = parent.filter(|parent| ctx.read(|state| state.operations.is_transaction(*parent)));
    let own = match within {
        Some(_) => None,
        None => Some(Lease::take(ctx, parent, Holding::Transaction)?),
    };
    let lease = within.or(own.as_ref().map(Lease::id));

    let redactor = call.redactor();
    let (result, said) = match gate::call(ctx, call, lease).await {
        Ok(output) => (
            engine::receipt(&output.stdout, &redactor),
            output.stderr.trim().to_string(),
        ),
        Err(Failure::Refused(refusal)) => return Err(refusal),
        Err(Failure::Engine(message)) => (None, message),
    };
    // The engine can decide not to act and still exit well, for example while another copy holds
    // its lock. Its words are then all there is to show for a confirmed press.
    let receipt = match &result {
        Some(result) => Receipt::from(result),
        None => failed(
            &subject,
            if said.is_empty() {
                "The engine returned no result and said nothing".to_string()
            } else {
                said
            },
        ),
    };
    ctx.update(|state| state.operations.receipts.record(receipt.clone()));
    settle_receipts(ctx);
    if result.as_ref().is_some_and(refused_sign_in) {
        router::follow(ctx, FollowUp::SignInRefused).await;
    }
    Ok(CommandRun { result, receipt })
}

pub(crate) struct Batch {
    pub(crate) kind: BusyKind,
    pub(crate) total: u32,
    /// False for a step whose results only feed the next step.
    pub(crate) keep_receipts: bool,
    /// Repositories whose old receipts are about to be wrong.
    pub(crate) clear: Vec<String>,
}

/// Run one streamed batch. The results are complete even when the engine failed partway.
pub(crate) async fn batch(
    ctx: &Ctx,
    batch: Batch,
    call: Call,
    parent: Option<LeaseId>,
) -> Result<Vec<OpResult>, Refusal> {
    let lease = Lease::take(
        ctx,
        parent,
        Holding::Run {
            kind: batch.kind,
            done: 0,
            total: batch.total,
        },
    )?;
    let id = lease.id();
    ctx.update(|state| {
        state.operations.begin_run_report();
        state.operations.receipts.clear(&batch.clear);
    });

    let results = Arc::new(Mutex::new(Vec::new()));
    let arrived = results.clone();
    let keep = batch.keep_receipts;
    let outcome = gate::stream(ctx, call, id, move |ctx, object| {
        if !object["path"].is_string() {
            return;
        }
        let result = match serde_json::from_value::<OpResult>(object) {
            Ok(result) => result,
            Err(error) => {
                // Only an engine from another build does this. Its work is done either way, so say
                // that the picture is incomplete.
                let message = format!("The engine sent a result GitDash can't read: {error}");
                ctx.update(|state| state.operations.fail_run(message));
                return;
            }
        };
        let receipt = keep.then(|| Receipt::from(&result));
        ctx.update(|state| state.operations.report(id, receipt));
        if let Ok(mut arrived) = arrived.lock() {
            arrived.push(result);
        }
    })
    .await;

    match outcome {
        Ok(_) => {}
        Err(Failure::Refused(refusal)) => return Err(refusal),
        Err(Failure::Engine(message)) => {
            ctx.update(|state| state.operations.fail_run(message));
        }
    }
    drop(lease);
    if keep {
        settle_receipts(ctx);
    }
    let results = results
        .lock()
        .map(|mut results| std::mem::take(&mut *results))
        .unwrap_or_default();
    if results.iter().any(refused_sign_in) {
        router::follow(ctx, FollowUp::SignInRefused).await;
    }
    Ok(results)
}

/// Whatever became of its receipt.
pub(crate) fn refused_sign_in(result: &OpResult) -> bool {
    result.reason == Some(Reason::Auth)
}

fn failed(subject: &Subject, message: String) -> Receipt {
    Receipt::from(&OpResult::new(
        &subject.path,
        &subject.rel,
        Status::Failed,
        message,
    ))
}
