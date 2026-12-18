//! The window itself, and the one dialog that can be open over it.

use crate::dialogs::{self, Reply};
use crate::store::Ctx;
use crate::window::{shortcut, visibility};
use gitdash_rules::dialog::{Confirmation, Countdown, Prompt};
use gitdash_rules::git_log::GitLogWords;
use gitdash_rules::remote_sync::plan_view::PlanView;
use gitdash_rules::repository_trust::TrustQuestion;
use gitdash_rules::working_tree::discard::DiscardDialog;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct WindowView {
    /// Comes back on only once the list has been read again.
    pub visible: bool,
    pub shortcut: GlobalShortcut,
}

/// The shortcut that brings the window forward from any app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GlobalShortcut {
    /// The user wants it. Each shell registers it with its system and reports how that went.
    pub on: bool,
    pub keys: String,
    /// Why it does not work although it is wanted.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DialogView {
    /// Names this one opening. An answer to another number is ignored.
    pub number: u32,
    /// Goes up when an answer came too early to be taken, so the dialog can be answered again.
    pub attempt: u32,
    #[serde(rename = "defaultChoice")]
    pub default_choice: Option<u32>,
    pub kind: DialogKind,
    pub content: DialogContent,
    /// What happens if the user does nothing. Gone for good once the dialog had to wait.
    pub countdown: Option<Countdown>,
    /// False while its answer would start an operation and something else runs. An answer given
    /// meanwhile leaves it open.
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum DialogKind {
    AmendCommit,
    UndoCommit,
    NewWorkspace,
    RenameWorkspace,
    WorkspaceContains,
    DeleteWorkspace,
    AutoStash,
    Push,
    Sync,
    ResolveSync,
    PullWith,
    Publish,
    PublishProject,
    Trust,
    NewBranch,
    Clone,
    Exported,
    Restore,
    RestoreReport,
    GitLog,
    NativeCli,
    NativeCliLaunching,
    NativeCliError,
    StashPush,
    StashDrop,
    StashDropAll,
    WorktreeAdd,
    WorktreeRemove,
    AgentCommands,
    AgentProjectSettings,
    AddAgentEndpoint,
    Discard,
    /// Closing the editor, with text in it that was never saved.
    CloseFile,
    /// Leaving Details, or opening something else in it, with unsaved text in the editor.
    UnsavedFile,
    QuitWaiting,
    Branch,
    Tag,
    CheckoutCommit,
    DeleteTag,
    CherryPick,
    Revert,
    Merge,
    Rebase,
    Reset,
    RenameBranch,
    DeleteRemoteBranch,
    DeleteBranch,
    Resume,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DialogContent {
    Prompt {
        prompt: Prompt,
    },
    Confirm {
        confirmation: Confirmation,
    },
    GitLog {
        words: GitLogWords,
    },
    Trust {
        question: TrustQuestion,
    },
    /// A discard, Undo or Forget, with its exact paths. Answered by the place of an action.
    Discard {
        dialog: Box<DiscardDialog>,
    },
    /// What Push or Sync found to do. Its action is choice 0.
    Plan {
        plan: PlanView,
    },
    /// Drawn from the Publish project view.
    PublishProject,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WindowIntent {
    /// `texts` answers a question that asks for some, one per field; `choice` is the place of
    /// the action pressed among the dialog's peers.
    AnswerDialog {
        number: u32,
        attempt: u32,
        texts: Vec<String>,
        choice: u32,
    },
    CloseDialog {
        number: u32,
        attempt: u32,
    },
    SetWindowVisible {
        on: bool,
    },
    SetGlobalShortcut {
        on: bool,
    },
    /// How registering the shortcut went: an error, or none.
    ReportGlobalShortcut {
        error: Option<String>,
    },
}

impl WindowIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        match self {
            Self::AnswerDialog {
                number,
                attempt,
                texts,
                choice,
            } => {
                if ctx.read(|s| s.dialogs.matches(number, attempt)) {
                    dialogs::answer(ctx, number, Reply { texts, choice });
                }
            }
            Self::CloseDialog { number, attempt } => {
                if ctx.read(|s| s.dialogs.matches(number, attempt)) {
                    dialogs::close(ctx, number);
                }
            }
            Self::SetWindowVisible { on } => ctx.spawn(visibility::set_visible(here, on)),
            Self::SetGlobalShortcut { on } => shortcut::set_on(ctx, on),
            Self::ReportGlobalShortcut { error } => shortcut::report(ctx, error),
        }
    }
}
