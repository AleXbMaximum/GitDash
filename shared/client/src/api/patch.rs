//! How changes reach an interface.

use super::agent_chat::AgentView;
use super::details::{DetailsView, FileDiffEntry};
use super::file_editor::{FileEditorView, FileText};
use super::git_log::EngineLogEntry;
use super::history::{GraphPage, HistoryView};
use super::operations::OperationsView;
use super::remote_sync::RemoteChecksView;
use super::repository_catalog::CatalogView;
use super::repository_filter::ListingView;
use super::stashes::StashesView;
use super::terminal::TerminalView;
use super::window::{DialogView, WindowView};
use super::working_tree::{DiffPreviewView, WorkingTreeView};
use super::worktrees::WorktreesView;
use gitdash_rules::agent_chat::pane::AgentMark;
use gitdash_rules::agent_chat::transcript::TranscriptChange;
use gitdash_rules::change::list::ChangeList;
use gitdash_rules::credentials::sign_in::SignInView;
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::repository_catalog::row::Row;
use gitdash_rules::repository_filter::groups::Place;
use gitdash_rules::repository_publishing::view::PublishProjectView;
use serde::Serialize;
use specta::Type;
use specta_typescript::Number;

/// Everything one step changed. Apply all of it, or the copy shows two moments at once.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    /// Goes up by one with every patch.
    #[specta(type = Number)]
    pub revision: u64,
    /// Everything there is, not just what changed. Start from an empty copy.
    pub complete: bool,
    pub changes: Vec<Change>,
}

/// A value and the revision of the patch that carries every change made while producing it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Settled<T> {
    #[specta(type = Number)]
    pub revision: u64,
    pub value: T,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Change {
    Catalog {
        view: CatalogView,
    },
    /// Repositories by path. Anything not named stays as it was.
    Repositories {
        changed: Vec<Row>,
        removed: Vec<String>,
    },
    /// How each repository of the list stands in it, by path, in the same way.
    Places {
        changed: Vec<Place>,
        removed: Vec<String>,
    },
    Listing {
        view: ListingView,
    },
    /// Nothing when Details is closed.
    Details {
        view: Option<DetailsView>,
    },
    /// Nothing when the files are not known.
    OpenDiffs {
        files: Option<Vec<FileDiffEntry>>,
    },
    /// Rows' bounded diffs, each only when it has changed.
    DiffPreviews {
        changed: Vec<DiffPreviewView>,
        removed: Vec<String>,
    },
    /// The open repository's changed files as the list draws them. Nothing until it has been read.
    OpenChanges {
        list: Option<ChangeList>,
    },
    Dialog {
        view: Option<DialogView>,
    },
    /// Drawn above the dialog, if one is open. Nothing when no sign-in is.
    SignIn {
        view: Option<SignInView>,
    },
    /// Always there: the window's menu draws from it too.
    PublishProject {
        view: PublishProjectView,
    },
    Window {
        view: WindowView,
    },
    WorkingTree {
        view: WorkingTreeView,
    },
    FileEditor {
        view: FileEditorView,
    },
    FileText {
        text: FileText,
    },
    Operations {
        view: OperationsView,
    },
    /// Receipts by repository path. Anything not named stays as it was.
    Receipts {
        changed: Vec<Receipt>,
        removed: Vec<String>,
    },
    /// The drawn graph of the repository open in Details; `None` when there is none.
    Graph {
        page: Option<GraphPage>,
    },
    /// The commit expanded in that graph; `None` when nothing is open.
    History {
        view: Option<HistoryView>,
    },
    /// The stash of the repository open in Details; `None` when nothing is open.
    Stashes {
        view: Option<StashesView>,
    },
    /// The work trees of the repository open in Details; `None` when nothing is open.
    Worktrees {
        view: Option<WorktreesView>,
    },
    /// Whether the engine is asked for the Git commands behind each call.
    GitTracing {
        on: bool,
    },
    RemoteChecks {
        view: RemoteChecksView,
    },
    EngineLog {
        /// Forget the entries before these.
        restarted: bool,
        added: Vec<EngineLogEntry>,
        /// Keep only this many of the newest.
        limit: u32,
    },
    Agent {
        view: AgentView,
    },
    /// What the list shows of agents at work, by path. Anything not named stays as it was.
    AgentMarks {
        changed: Vec<AgentMark>,
        removed: Vec<String>,
    },
    /// The transcript of the repository open in Details.
    Transcript {
        change: TranscriptChange,
    },
    /// Nothing when Details is closed.
    Terminal {
        view: Option<TerminalView>,
    },
}

/// Something only the platform's shell can do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PlatformEffect {
    /// Tell the user something that belongs to no screen.
    Notice { message: String },
    /// Show a folder in the system's file manager.
    Reveal { path: String },
    /// Post a system notification, which the user can have turned off.
    Announce { title: String, body: String },
    /// Open a web page in the user's browser. Always HTTPS.
    OpenUrl { url: String },
}

/// Where a client delivers. Both are called on its own thread, in order, and must not block it.
pub trait ClientSink: Send + Sync {
    fn patch(&self, patch: Patch);
    fn effect(&self, effect: PlatformEffect);
}
