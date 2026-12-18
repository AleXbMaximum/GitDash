//! The stash of the repository open in Details.

use crate::features::stashes;
use crate::store::Ctx;
use gitdash_rules::stashes::{StashRow, StashWords};
use serde::{Deserialize, Serialize};
use specta::Type;

/// The stash of the opening of Details it names. Another opening has not read its stash yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct StashesView {
    pub opening: u32,
    /// Newest first.
    pub rows: Vec<StashRow>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// There are changes to put aside.
    pub can_push: bool,
    pub words: StashWords,
}

/// Putting an entry back. Dropping one asks first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum StashMove {
    /// Keeps the entry.
    Apply,
    /// Removes it.
    Pop,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StashesIntent {
    LoadStashes,
    /// Asks what goes in and for a label.
    AskStashPush,
    MoveStash {
        action: StashMove,
        sha: String,
    },
    /// Asks first, reading out the files.
    AskDropStash {
        sha: String,
    },
    /// Asks first, reading out the entries.
    AskDropAllStashes,
}

impl StashesIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::LoadStashes => ctx.spawn(stashes::load(ctx.clone())),
            Self::AskStashPush => stashes::ask_push(ctx),
            Self::MoveStash { action, sha } => stashes::act(ctx, action, sha),
            Self::AskDropStash { sha } => stashes::ask_drop(ctx, sha),
            Self::AskDropAllStashes => stashes::ask_drop_all(ctx),
        }
    }
}
