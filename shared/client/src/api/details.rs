//! The repository that is open in Details.

use super::file_editor::OpenFileIntent;
use super::history::HistoryIntent;
use super::stashes::StashesIntent;
use super::working_tree::WorkingTreeIntent;
use super::worktrees::WorktreesIntent;
use crate::store::Ctx;
use crate::window::details;
use gitdash_core::FileDiff;
use gitdash_rules::change::diff::{diff_words, DiffPaneWords, DiffWords};
use gitdash_rules::change::diff_key;
use gitdash_rules::details::{DockTab, Frame, Source, Step, Tab};
use gitdash_rules::operation::receipt::Receipt;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DetailsView {
    pub transfer_generation: u32,
    /// Goes up with each opening. What an interface keeps about the open repository itself belongs
    /// to one number.
    pub number: u32,
    pub path: String,
    pub frame: Frame,
    pub previous: Step,
    pub next: Step,
    pub source: Source,
    pub tab: Tab,
    /// The stash entry whose files are shown.
    pub stash: Option<String>,
    /// What the last thing done here left behind. The list's own receipt can be older.
    pub receipt: Option<Receipt>,
    pub loading: bool,
    pub error: Option<String>,
    pub diffs: DiffsView,
    pub graph: GraphView,
    /// Said instead of "no changes" when this was the last repository with any.
    pub nothing_left: Option<String>,
    /// Goes up when something outside this window changed the repository. Anything read from it
    /// before that is old.
    pub outside_changes: u32,
    pub dock: DockView,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DiffsView {
    pub words: DiffPaneWords,
    /// Lines added and removed over every file shown, empty when there are none.
    pub churn: String,
    pub loading: bool,
    /// Why there is nothing to show. Without it, nothing has been read yet.
    pub error: Option<String>,
    /// The file to have in view.
    pub target: Option<String>,
    /// Goes up each time a file is asked for, the same one twice included.
    pub focus_stamp: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GraphView {
    pub growing: bool,
    /// The whole history is there.
    pub complete: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DockView {
    pub open: bool,
    pub tab: DockTab,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FileDiffEntry {
    /// The key the change list gives this file's diff, which is how a row finds it.
    pub key: String,
    pub staged: bool,
    pub file: String,
    /// The engine's patch.
    pub text: String,
    pub words: DiffWords,
}

impl FileDiffEntry {
    pub fn new(staged: bool, diff: FileDiff) -> Self {
        let words = diff_words(&diff, staged);
        Self {
            key: diff_key(staged, &diff.file),
            staged,
            file: diff.file,
            text: diff.body,
            words,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DetailsIntent {
    OpenDetails {
        path: String,
    },
    CloseDetails,
    /// Read the open repository again.
    ReloadDetails,
    ReloadDiffs,
    ShowSource {
        source: Source,
    },
    ShowTab {
        tab: Tab,
    },
    ShowStash {
        sha: Option<String>,
    },
    FocusDiff {
        key: String,
    },
    GrowGraph {
        all: bool,
    },
    ToggleDock,
    /// Choosing the tab that is open puts the dock away.
    PickDock {
        tab: DockTab,
    },
    OpenTerminal,
    SetDockHeight {
        height: u32,
    },
    /// Act on the repository that was open when this was pressed. One that arrives after Details
    /// has moved on is dropped: it was meant for what the user was looking at.
    InDetails {
        /// [`DetailsView::number`] as it was drawn.
        opening: u32,
        act: DetailsAct,
    },
}

/// What acts on the open repository without naming it. Only [`DetailsIntent::InDetails`] carries
/// these, so none can reach another repository.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(untagged)]
pub enum DetailsAct {
    History(HistoryIntent),
    Stashes(StashesIntent),
    WorkingTree(WorkingTreeIntent),
    Worktrees(WorktreesIntent),
    OpenFile(OpenFileIntent),
}

impl DetailsAct {
    fn perform(self, ctx: &Ctx) {
        match self {
            Self::History(intent) => intent.perform(ctx),
            Self::Stashes(intent) => intent.perform(ctx),
            Self::WorkingTree(intent) => intent.perform(ctx),
            Self::Worktrees(intent) => intent.perform(ctx),
            Self::OpenFile(intent) => intent.perform(ctx),
        }
    }
}

impl From<HistoryIntent> for DetailsAct {
    fn from(intent: HistoryIntent) -> Self {
        Self::History(intent)
    }
}

impl From<StashesIntent> for DetailsAct {
    fn from(intent: StashesIntent) -> Self {
        Self::Stashes(intent)
    }
}

impl From<OpenFileIntent> for DetailsAct {
    fn from(intent: OpenFileIntent) -> Self {
        Self::OpenFile(intent)
    }
}

impl From<WorkingTreeIntent> for DetailsAct {
    fn from(intent: WorkingTreeIntent) -> Self {
        Self::WorkingTree(intent)
    }
}

impl From<WorktreesIntent> for DetailsAct {
    fn from(intent: WorktreesIntent) -> Self {
        Self::Worktrees(intent)
    }
}

impl DetailsIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        match self {
            Self::OpenDetails { path } => details::open(ctx, &path),
            Self::CloseDetails => details::close(ctx),
            Self::ReloadDetails => ctx.spawn(details::refresh(here)),
            Self::ReloadDiffs => ctx.spawn(details::load_diffs(here)),
            Self::ShowSource { source } => details::show_source(ctx, source),
            Self::ShowTab { tab } => details::show_tab(ctx, tab),
            Self::ShowStash { sha } => details::show_stash(ctx, sha),
            Self::FocusDiff { key } => details::focus_diff(ctx, key),
            Self::GrowGraph { all } => details::grow_graph(ctx, all),
            Self::ToggleDock => details::dock::toggle(ctx),
            Self::PickDock { tab } => details::dock::pick(ctx, tab),
            Self::OpenTerminal => details::dock::open_terminal(ctx),
            Self::SetDockHeight { height } => details::dock::set_height(ctx, height),
            Self::InDetails { opening, act } => {
                let open = ctx.read(|state| state.details.opened().map(|(number, _)| number));
                if open == Some(opening) {
                    act.perform(ctx);
                }
            }
        }
    }
}
