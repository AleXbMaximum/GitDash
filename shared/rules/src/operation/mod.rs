//! What several operations say.

pub mod divergence;
pub mod progress;
pub mod receipt;
pub mod sequencer;

use serde::{Deserialize, Serialize};
use specta::Type;

/// What a running batch is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum BusyKind {
    Pulling,
    Pushing,
    Syncing,
    Fetching,
    Switching,
    Restoring,
}

impl BusyKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pulling => "Pulling",
            Self::Pushing => "Pushing",
            Self::Syncing => "Syncing",
            Self::Fetching => "Fetching",
            Self::Switching => "Switching",
            Self::Restoring => "Cloning",
        }
    }
}

/// Which operation of several steps is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "kebab-case")]
pub enum WorkflowKind {
    PushPlanning,
    PushPlan,
    HistoryPlanning,
    SyncPlanning,
    SyncPlan,
    Merge,
    Rebase,
    /// A merge or a rebase whose last step pushes the result.
    MergeThenPush,
    RebaseThenPush,
}

impl WorkflowKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::SyncPlanning => "Building the exact Sync plan…",
            Self::SyncPlan => "Applying the confirmed Sync plan…",
            Self::PushPlanning => "Building the exact Push plan…",
            Self::PushPlan => "Applying the confirmed Push plan…",
            Self::HistoryPlanning => "Fetching the exact Merge/Rebase state…",
            Self::Merge => "Merging this repository locally…",
            Self::Rebase => "Rebasing this repository locally…",
            Self::MergeThenPush => "Merging before the final Sync step…",
            Self::RebaseThenPush => "Rebasing before the final Sync step…",
        }
    }
}
