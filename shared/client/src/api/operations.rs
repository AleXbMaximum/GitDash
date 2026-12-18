//! What is running, and what finished.

use crate::store::Ctx;
use gitdash_rules::operation::progress::Progress;
use gitdash_rules::operation::{BusyKind, WorkflowKind};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct OperationsView {
    pub workflow: Option<WorkflowKind>,
    /// The workflow was asked to stop and is finishing its current step.
    pub workflow_stopping: bool,
    /// One command, or a command and the refresh after it.
    pub transaction: bool,
    pub run: Option<BusyKind>,
    /// What to say while anything runs that takes a while.
    pub progress: Option<Progress>,
    /// Why the last batch could not run at all. A repository that failed has a receipt instead.
    pub error: Option<String>,
    /// Nothing runs and the list is not being read, so an operation may start.
    pub free: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OperationsIntent {
    /// Stop the running operation.
    CancelOperation,
}

impl OperationsIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        match self {
            Self::CancelOperation => ctx.spawn(crate::operations::cancel(here)),
        }
    }
}
