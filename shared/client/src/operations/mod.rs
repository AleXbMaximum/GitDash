//! Deciding what may change a repository, and remembering what happened.

pub(crate) mod gate;
mod holders;
mod receipts;
pub(crate) mod run;
#[cfg(test)]
mod tests;

pub(crate) use holders::{Holding, LeaseId, Refusal};

use crate::api::operations::OperationsView;
use crate::api::patch::{Change, PlatformEffect};
use crate::store::Ctx;
use gitdash_rules::operation::progress::{Progress, Running, RunningBatch};
use gitdash_rules::operation::receipt::Receipt;
use holders::Holders;
use receipts::Receipts;

#[derive(Default)]
pub(crate) struct Operations {
    pub(crate) shutdown: bool,
    holders: Holders,
    pub(crate) receipts: Receipts,
    /// Whether the view last sent said nothing runs and no scan does.
    told_free: bool,
    cancelling: bool,
    error: Option<String>,
    changed: bool,
}

impl Operations {
    pub(crate) fn take(
        &mut self,
        parent: Option<LeaseId>,
        holding: Holding,
    ) -> Result<LeaseId, Refusal> {
        if self.shutdown {
            return Err(Refusal::Busy);
        }
        let lease = self.holders.take(parent, holding)?;
        self.changed = true;
        Ok(lease)
    }

    pub(crate) fn end(&mut self, lease: LeaseId) {
        self.holders.end(lease);
        self.changed = true;
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.holders.holdings().next().is_none()
    }

    /// Whether the holder of `lease`, or nobody in particular, has to wait for someone else.
    pub(crate) fn blocks(&self, lease: Option<LeaseId>) -> bool {
        self.holders.blocks(lease)
    }

    /// The user asked the running workflow to stop, so its next step must not start.
    pub(crate) fn is_stopping(&self) -> bool {
        self.holders.is_stopping()
    }

    /// Why the last batch did not run to its end, when it did not.
    pub(crate) fn run_error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn is_transaction(&self, lease: LeaseId) -> bool {
        matches!(self.holders.holding(lease), Some(Holding::Transaction))
    }

    pub(crate) fn start_call(&mut self, lease: LeaseId) -> Result<(), Refusal> {
        self.holders.start_call(lease)
    }

    pub(crate) fn finish_call(&mut self, lease: LeaseId) {
        self.holders.finish_call(lease);
        self.changed = true;
    }

    pub(crate) fn begin_run_report(&mut self) {
        self.error = None;
        self.changed = true;
    }

    pub(crate) fn report(&mut self, lease: LeaseId, receipt: Option<Receipt>) {
        self.holders.advance(lease);
        if let Some(receipt) = receipt {
            self.receipts.record(receipt);
        }
        self.changed = true;
    }

    pub(crate) fn fail_run(&mut self, error: String) {
        self.error = Some(error);
        self.changed = true;
    }

    pub(crate) fn touch_all(&mut self) {
        self.changed = true;
        self.receipts.touch_all();
    }

    /// `free` is whether nothing runs and the list is not being read.
    pub(crate) fn take_changes(&mut self, free: bool) -> impl Iterator<Item = Change> {
        let changed = std::mem::take(&mut self.changed) || free != self.told_free;
        self.told_free = free;
        let operations = changed.then(|| Change::Operations {
            view: self.view(free),
        });
        operations.into_iter().chain(self.receipts.take_change())
    }

    fn view(&self, free: bool) -> OperationsView {
        let mut running = Running {
            workflow_stopping: self.holders.is_stopping(),
            cancelling: self.cancelling,
            ..Running::default()
        };
        let mut transaction = false;
        for holding in self.holders.holdings() {
            match holding {
                Holding::Workflow { kind, .. } => running.workflow = Some(*kind),
                Holding::Transaction => transaction = true,
                Holding::Run { kind, done, total } => {
                    running.batch = Some(RunningBatch {
                        kind: *kind,
                        done: *done,
                        total: *total,
                    });
                }
            }
        }
        OperationsView {
            workflow: running.workflow,
            workflow_stopping: running.workflow_stopping,
            transaction,
            run: running.batch.map(|batch| batch.kind),
            progress: Progress::of(&running),
            error: self.error.clone(),
            free,
        }
    }
}

/// Show the folder the engine writes its log to. Only the engine knows where that is.
pub(crate) async fn open_run_log(ctx: Ctx) {
    let call = crate::engine::Call::from_arguments(vec!["--log-dir".to_string()]);
    let effect = match gate::call(&ctx, call, None).await {
        Ok(output) => PlatformEffect::Reveal {
            path: output.stdout.trim().to_string(),
        },
        Err(failure) => PlatformEffect::Notice {
            message: failure.to_string(),
        },
    };
    ctx.effect(effect);
}

/// Let finished receipts expire, now that the operation that produced them is over.
pub(crate) fn settle_receipts(ctx: &Ctx) {
    let now = ctx.elapsed();
    if !ctx.update(|state| state.operations.receipts.settle(now)) {
        return;
    }
    let later = ctx.clone();
    ctx.spawn(async move {
        later.sleep(receipts::KEPT).await;
        let now = later.elapsed();
        later.update(|state| state.operations.receipts.expire(now));
    });
}

/// Stop what is running. A workflow stops before its next step, so nothing is left half done; a
/// single batch has no next step, so its engine is told to stop now.
pub(crate) async fn cancel(ctx: Ctx) {
    let stopping = ctx.update(|state| {
        let operations = &mut state.operations;
        if operations.holders.stop_workflow() {
            operations.changed = true;
            return true;
        }
        operations.cancelling = operations
            .holders
            .holdings()
            .any(|holding| matches!(holding, Holding::Run { .. }));
        operations.changed = true;
        !operations.cancelling
    });
    if stopping {
        return;
    }
    crate::engine::cancel(&ctx).await;
    ctx.update(|state| {
        state.operations.cancelling = false;
        state.operations.changed = true;
    });
}
