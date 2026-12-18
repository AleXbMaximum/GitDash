//! The commit graph of the repository open in Details, and the commit it expands.

use crate::features::history::{self, actions};
use crate::store::Ctx;
use gitdash_rules::history::actions::{MenuItem, Recovery, ResumeStep};
use gitdash_rules::history::commit::CommitView;
use gitdash_rules::history::graph::{DrawnRow, GraphWords};
use serde::{Deserialize, Serialize};
use specta::Type;

/// The graph of the opening it names. Rows before `keep` are the ones already sent for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct GraphPage {
    pub opening: u32,
    pub keep: u32,
    pub rows: Vec<DrawnRow>,
    /// How wide the lane column is.
    pub lanes: u32,
    /// HEAD, when it is outside the loaded history.
    pub pinned: Option<DrawnRow>,
    pub words: GraphWords,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub opening: u32,
    pub expanded: Option<String>,
    /// `None` while it is read, and when it could not be.
    pub commit: Option<CommitView>,
    pub loading: bool,
    pub loading_words: String,
    pub unreadable: String,
    /// The menu asked for, finished.
    pub menu: Option<HistoryMenu>,
    /// Above Details while an operation is stopped part-way through.
    pub recovery: Option<Recovery>,
}

/// The menu of a commit, or of one of its refs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct HistoryMenu {
    pub sha: String,
    pub reference: Option<String>,
    pub items: Vec<MenuItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HistoryIntent {
    /// Expand a commit, or collapse the one that is.
    ToggleCommit { sha: String },
    /// The menu of a commit, or of the ref on it that `reference` names.
    OpenHistoryMenu {
        sha: String,
        reference: Option<String>,
    },
    CloseHistoryMenu {
        sha: String,
        reference: Option<String>,
    },
    /// An item of the open menu, by its place.
    ChooseHistoryMenuItem { index: u32 },
    /// Asks before running the banner's step.
    AskResume { step: ResumeStep },
}

impl HistoryIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::ToggleCommit { sha } => ctx.spawn(history::toggle(ctx.clone(), sha)),
            Self::OpenHistoryMenu { sha, reference } => actions::open_menu(ctx, sha, reference),
            Self::CloseHistoryMenu { sha, reference } => actions::close_menu(ctx, sha, reference),
            Self::ChooseHistoryMenuItem { index } => actions::choose(ctx, index),
            Self::AskResume { step } => actions::ask_resume(ctx, step),
        }
    }
}

/// What names its repository: the list sends it too, and it holds when Details moves on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BranchIntent {
    /// The first push of the checked-out branch, at the commit the list shows.
    AskPublishBranch { path: String },
    /// A branch at the current commit.
    AskNewBranch { path: String },
    /// Where the window's save dialog said to write what the menu named.
    Archive {
        path: String,
        reference: String,
        out: String,
    },
}

impl BranchIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::AskPublishBranch { path } => actions::ask_publish(ctx, path),
            Self::AskNewBranch { path } => actions::ask_new_branch(ctx, path),
            Self::Archive {
                path,
                reference,
                out,
            } => actions::archive(ctx, &path, reference, out),
        }
    }
}
