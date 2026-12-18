//! The work trees of the repository open in Details.

use crate::features::worktrees;
use crate::store::Ctx;
use gitdash_rules::worktrees::{WorktreeRow, WorktreeWords};
use serde::{Deserialize, Serialize};
use specta::Type;

/// The work trees of the opening of Details it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WorktreesView {
    pub opening: u32,
    pub rows: Vec<WorktreeRow>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub words: WorktreeWords,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorktreesIntent {
    LoadWorktrees,
    AskAddWorktree,
    /// Asks first; its second action discards uncommitted work.
    AskRemoveWorktree {
        path: String,
    },
    /// Clears the registrations whose directory is gone. Removes no files.
    PruneWorktrees,
}

impl WorktreesIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::LoadWorktrees => ctx.spawn(worktrees::load(ctx.clone())),
            Self::AskAddWorktree => worktrees::ask_add(ctx),
            Self::AskRemoveWorktree { path } => worktrees::ask_remove(ctx, path),
            Self::PruneWorktrees => worktrees::prune(ctx),
        }
    }
}
