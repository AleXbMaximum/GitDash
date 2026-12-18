//! Staging, committing and discarding in the repository open in Details.

use crate::features::working_tree::{self, discard, preview};
use crate::store::Ctx;
use gitdash_rules::change::diff::DiffWords;
use gitdash_rules::working_tree::discard::RecoveryView;
use gitdash_rules::working_tree::summary;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WorkingTreeView {
    pub signoff: bool,
    /// Goes up each time a commit made here succeeds. The message box empties when it does.
    pub committed: u32,
    /// A discard, Undo or Forget is being planned or carried out, so nothing else may change the
    /// tree.
    pub busy: bool,
    pub recoveries: RecoveriesView,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RecoveriesView {
    pub phase: InventoryPhase,
    /// Why the list could not be read. What is still listed may then be old.
    pub error: Option<String>,
    pub recoveries: Vec<RecoveryView>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum InventoryPhase {
    #[default]
    Idle,
    Loading,
    Ready,
    Error,
}

/// A repository row's bounded diff, sent when it changes and dropped with `removed`.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DiffPreviewView {
    pub path: String,
    pub phase: PreviewPhase,
    pub message: Option<String>,
    /// Files previewed.
    pub count: u32,
    pub files: Vec<PreviewedFile>,
    /// Said when some changed files are left out.
    pub footer: Option<String>,
    /// Said while it is read, and when it has no file to show.
    pub reading: String,
    pub none: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum PreviewPhase {
    Loading,
    Ready,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PreviewedFile {
    /// Names where a moved file came from.
    pub title: String,
    pub staged: bool,
    /// The engine's patch.
    pub text: String,
    pub words: DiffWords,
}

/// What a commit takes from the working tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum CommitScope {
    /// Exactly the index.
    Staged,
    /// Stage everything first.
    All,
    /// The index if anything is staged at the moment of writing, otherwise everything.
    StagedElseAll,
}

/// Each acts on the repository open in Details, so each is sent through
/// [`super::details::DetailsIntent::InDetails`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkingTreeIntent {
    /// Invalidate a question about a previous draft without copying text on every edit.
    CommitDraftChanged,
    ApplyChange {
        action: u32,
        discard: bool,
    },
    /// Plans first, then asks.
    UndoDiscard {
        recovery_id: String,
    },
    /// Plans first, then asks.
    ForgetDiscardRecovery {
        recovery_id: String,
    },
    LoadDiscardRecoveries,
    Commit {
        message: String,
        scope: CommitScope,
        amend: bool,
    },
    /// `parent` is the commit the confirmation named. The engine stops when the branch is no
    /// longer one commit past it.
    UndoLastCommit {
        parent: String,
    },
    SetSignoff {
        on: bool,
    },
    /// The editor would not open a file of the change list. `error` is what the shell was told.
    EditorFailed {
        file: String,
        error: String,
    },
}

impl WorkingTreeIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        match self {
            Self::ApplyChange { action, discard } => {
                working_tree::actions::perform(ctx, action, discard)
            }
            Self::UndoDiscard { recovery_id } => {
                ctx.spawn(discard::request_undo(here, recovery_id));
            }
            Self::ForgetDiscardRecovery { recovery_id } => {
                ctx.spawn(discard::request_forget(here, recovery_id));
            }
            Self::LoadDiscardRecoveries => ctx.spawn(discard::load_recoveries(here)),
            Self::CommitDraftChanged => ctx.update(working_tree::cancel_rewrite),
            Self::Commit {
                message,
                scope,
                amend: false,
            } => ctx.spawn(working_tree::commit(here, message, scope, None)),
            Self::Commit {
                message,
                scope: CommitScope::Staged,
                amend: true,
            } => working_tree::ask_rewrite(ctx, working_tree::Rewrite::Amend(message)),
            Self::Commit { amend: true, .. } => (),
            Self::UndoLastCommit { parent } => {
                working_tree::ask_rewrite(ctx, working_tree::Rewrite::Undo(parent))
            }
            Self::SetSignoff { on } => working_tree::set_signoff(ctx, on),
            Self::EditorFailed { file, error } => {
                crate::window::details::set_error(ctx, summary::editor_failed(&file, &error));
            }
        }
    }
}

/// The diff preview of a repository in the list.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DiffPreviewIntent {
    /// Reads nothing that is read or being read, except to retry a failure.
    LoadDiffPreview { path: String },
}

impl DiffPreviewIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::LoadDiffPreview { path } => preview::load(ctx, path),
        }
    }
}
