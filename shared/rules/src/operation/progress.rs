//! The line that stands where the batch selection does, while something runs.

use super::{BusyKind, WorkflowKind};
use crate::wording::repositories;
use serde::Serialize;
use specta::Type;

/// What is running. A workflow can have a batch inside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Running {
    pub workflow: Option<WorkflowKind>,
    /// The workflow was asked to stop and is finishing its current step.
    pub workflow_stopping: bool,
    pub batch: Option<RunningBatch>,
    /// The batch was asked to stop.
    pub cancelling: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunningBatch {
    pub kind: BusyKind,
    pub done: u32,
    pub total: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub text: String,
    /// For a screen reader, which would read a running count aloud with every repository.
    pub announcement: String,
    /// Repositories finished and expected, where they are counted.
    pub bar: Option<ProgressBar>,
    pub stop: Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ProgressBar {
    pub done: u32,
    pub total: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Stop {
    pub label: String,
    pub help: String,
    pub available: bool,
}

impl Progress {
    pub fn of(running: &Running) -> Option<Self> {
        let stop = Stop::of(running);
        if let Some(RunningBatch { kind, done, total }) = running.batch {
            let kind = kind.label();
            return Some(Self {
                text: format!("{kind} {done}/{total}"),
                announcement: format!("{kind} {}", repositories(total.into())),
                bar: Some(ProgressBar {
                    done,
                    total: total.max(1),
                }),
                stop,
            });
        }
        let workflow = running.workflow?.label();
        Some(Self {
            text: workflow.to_string(),
            announcement: workflow.to_string(),
            bar: None,
            stop,
        })
    }
}

impl Stop {
    fn of(running: &Running) -> Self {
        let in_workflow = running.workflow.is_some();
        let stopping = if in_workflow {
            running.workflow_stopping
        } else {
            running.cancelling
        };
        let label = match (in_workflow, stopping) {
            (true, true) => "Stopping after this step…",
            (true, false) => "Stop after current step",
            (false, true) => "Stopping…",
            (false, false) => "Stop",
        };
        let help = match (in_workflow, running.batch.is_some()) {
            (true, true) => "Let the current workflow step finish, then skip every remaining step.",
            (true, false) => {
                "Let the current local read or history step finish, then skip every remaining step."
            }
            (false, _) => {
                "Signal the engine to stop. Finished repositories keep their results; inspect the \
                 in-flight repository after it stops."
            }
        };
        Self {
            label: label.to_string(),
            help: help.to_string(),
            available: !stopping,
        }
    }
}
