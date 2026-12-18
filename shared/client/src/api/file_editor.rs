//! The working-copy file open for editing in Details.

use crate::features::file_editor::{self, Leave};
use crate::ports::working_file::WorkingFileLineEnding;
use crate::store::Ctx;
use gitdash_rules::file_editor::EditorWords;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FileEditorView {
    /// The editor takes the place of the diff. Not over another repository than its file's.
    pub shown: bool,
    pub document: Option<FileDocumentView>,
    pub loading: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub warning: Option<String>,
    /// The buffer differs from the file, or a save still means to write over a later change.
    pub dirty: bool,
    /// Why the buffer is read-only here. Set before any edit, Windows' answer included.
    pub save_blocked: Option<String>,
    pub words: EditorWords,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FileDocumentView {
    /// The repository the file is in. Details may be showing another one, and then it is not
    /// [`FileEditorView::shown`].
    pub repo_path: String,
    pub path: String,
    /// What a save would write now.
    pub byte_len: u32,
    pub utf8_bom: bool,
    pub line_ending: WorkingFileLineEnding,
    /// The revision of the text an edit is typed over. See [`FileText`].
    pub revision: u32,
    /// The endings and size a save would write, as the title says them.
    pub encoding: String,
}

/// The editor's text, sent only when the client replaced it, or to a page that attaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FileText {
    pub revision: u32,
    /// None when no file is open.
    pub text: Option<String>,
}

/// For the repository open in Details, so it is sent through
/// [`super::details::DetailsIntent::InDetails`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OpenFileIntent {
    /// Asks first when a file of another repository is still unsaved.
    OpenFile { path: String },
}

impl OpenFileIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::OpenFile { path } => file_editor::request_open(ctx, path),
        }
    }
}

/// What acts on the buffer, which names its own repository, or leaves it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FileEditorIntent {
    /// The whole text, typed over `revision`.
    EditFile {
        revision: u32,
        text: String,
    },
    SaveFile,
    /// Back to the diff; asks first when the buffer is unsaved.
    CloseFile,
    /// Open another repository in Details, or close Details when `to` is null; asks first when
    /// the buffer is unsaved.
    LeaveDetails {
        to: Option<String>,
    },
}

impl FileEditorIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::EditFile { revision, text } => file_editor::edit(ctx, revision, text),
            Self::SaveFile => {
                let here = ctx.clone();
                ctx.spawn(async move {
                    file_editor::save(&here, None).await;
                });
            }
            Self::CloseFile => file_editor::leave(ctx, Leave::ToDiff),
            Self::LeaveDetails { to } => {
                file_editor::leave(ctx, to.map_or(Leave::CloseDetails, Leave::To));
            }
        }
    }
}
