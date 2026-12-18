//! The one working-copy file open for editing in Details.
//!
//! # Who keeps the text
//!
//! The client keeps the whole buffer: what was read from disk, the editor's text, and whether
//! they differ. The interface keeps only a draft of the text it is drawing, which it sends with
//! every change. Three things decided this:
//!
//! - A page can reload, and a hidden window's page can be thrown away. Text kept only in the page
//!   would go with it; text the client has comes back with everything else when the page attaches.
//! - Whether the buffer is unsaved decides what Details may do: step to another repository, close,
//!   or move on after a commit. Those decisions are the client's, so the fact they read is too.
//! - Saving needs a lease, the exact bytes that were read, and the bytes to write. All of them are
//!   here, so a save never trusts a copy the page sent with it.
//!
//! The text is not sent back to the page as it is typed: the page already has it. It is sent with
//! a new `revision` when the client replaces it (a file opened, saved or closed) and to a page
//! that attaches, so a body of up to a megabyte crosses only when it changed. An edit names the
//! revision it was typed over, and one typed over an older revision is dropped. A save that lands
//! replaces nothing the page shows, so it keeps the revision, and text typed while it ran stays.
//!
//! A buffer with unsaved changes stays when Details moves to another repository by any other
//! way than the guarded ones, and is shown again when Details comes back to its repository. It is
//! never thrown away except by an answer that says so.

#[cfg(test)]
mod tests;

use crate::api::file_editor::{FileDocumentView, FileEditorView, FileText};
use crate::api::window::DialogKind;
use crate::dialogs::Dialog;
use crate::features::repository_catalog::scan;
use crate::operations::run::Lease;
use crate::operations::{Holding, LeaseId};
use crate::ports::working_file::{
    WorkingFileLineEnding, WorkingFileSaveCapability, WorkingFileSaveWarning, WorkingFileSnapshot,
};
use crate::store::router;
use crate::store::{Ctx, State};
use gitdash_rules::dialog::Confirmation;
use gitdash_rules::file_editor::{self as rules, editor_words, encoding_label, Leaving};
use gitdash_rules::repository::identity::folder_name;

struct Document {
    repo_path: String,
    path: String,
    utf8_bom: bool,
    line_ending: WorkingFileLineEnding,
    capability: WorkingFileSaveCapability,
    /// The editor text of the file as last read or saved.
    baseline: String,
    text: String,
    /// The exact contents a save expects to find, so it never writes over a change made outside.
    expected_on_disk: String,
    /// What a save that met a later outside change still means to write.
    pending: Option<String>,
}

impl Document {
    fn from_snapshot(repo_path: &str, snapshot: WorkingFileSnapshot) -> Self {
        let baseline = rules::editable_text(&snapshot.content, snapshot.utf8_bom);
        Self {
            repo_path: repo_path.to_string(),
            path: snapshot.path,
            utf8_bom: snapshot.utf8_bom,
            line_ending: snapshot.line_ending,
            capability: snapshot.save_capability,
            text: baseline.clone(),
            baseline,
            expected_on_disk: snapshot.content,
            pending: None,
        }
    }

    fn dirty(&self) -> bool {
        self.pending.is_some() || self.text != self.baseline
    }

    fn save_blocked(&self) -> Option<String> {
        let unavailable = match &self.capability {
            WorkingFileSaveCapability::GuardedAtomic => None,
            WorkingFileSaveCapability::Unavailable { reason } => Some(reason.as_str()),
        };
        rules::save_blocked(
            unavailable,
            self.line_ending == WorkingFileLineEnding::Mixed,
        )
    }

    fn on_disk(&self) -> String {
        let crlf = self.line_ending == WorkingFileLineEnding::Crlf;
        rules::disk_content(&self.text, self.utf8_bom, crlf)
    }
}

#[derive(Default)]
pub(crate) struct FileEditor {
    document: Option<Document>,
    loading: bool,
    saving: bool,
    error: Option<String>,
    warning: Option<String>,
    /// Goes up with each open and close, so an answer for an earlier one lands nowhere.
    opening: u32,
    /// Goes up each time the client replaces the text.
    revision: u32,
    edits: u64,
    changed: bool,
    text_changed: bool,
}

impl FileEditor {
    pub(crate) fn stamp(&self) -> (u32, u64) {
        (self.revision, self.edits)
    }

    pub(crate) fn quit_prompt(&self) -> Option<(Confirmation, bool)> {
        let file = self.document.as_ref().filter(|file| file.dirty())?;
        let can_save = file.save_blocked().is_none();
        let name = rules::in_repository(&file.path, &file.repo_path);
        let q = rules::leave_question(Leaving::Quit, &name, "", can_save);
        Some((
            Confirmation {
                title: q.title,
                message: q.message,
                actions: q.actions,
                no_default: true,
                dismiss: "Cancel".into(),
            },
            can_save,
        ))
    }

    pub(crate) fn save_failed(&self) -> bool {
        self.error.is_some() || self.warning.is_some()
    }

    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    /// Everything again, the text included, for a page that has just attached.
    pub(crate) fn touch_all(&mut self) {
        self.changed = true;
        self.text_changed = true;
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.document.as_ref().is_some_and(Document::dirty)
    }

    pub(crate) fn is_saving(&self) -> bool {
        self.saving
    }

    /// Whether the editor takes the diff's place: only over the repository its file is in, so a
    /// buffer kept from another one is never edited or saved under this one's name.
    fn is_shown(&self, open: Option<&str>) -> bool {
        match &self.document {
            Some(document) => open == Some(document.repo_path.as_str()),
            None => self.loading || self.error.is_some(),
        }
    }

    fn replace_text(&mut self) {
        self.revision += 1;
        self.text_changed = true;
        self.changed = true;
    }

    /// `open` is the repository open in Details.
    pub(crate) fn take_view(&mut self, open: Option<&str>) -> Option<FileEditorView> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let document = self.document.as_ref().map(|document| {
            let byte_len = u32::try_from(
                document
                    .pending
                    .as_ref()
                    .map_or_else(|| document.on_disk().len(), String::len),
            )
            .unwrap_or(u32::MAX);
            FileDocumentView {
                repo_path: document.repo_path.clone(),
                path: document.path.clone(),
                byte_len,
                utf8_bom: document.utf8_bom,
                line_ending: document.line_ending,
                revision: self.revision,
                encoding: encoding_label(
                    line_ending_label(document.line_ending),
                    byte_len,
                    document.utf8_bom,
                ),
            }
        });
        let save_blocked = self.document.as_ref().and_then(Document::save_blocked);
        Some(FileEditorView {
            shown: self.is_shown(open),
            dirty: self.is_dirty(),
            words: editor_words(
                save_blocked.is_some(),
                self.is_dirty(),
                self.saving,
                self.warning.is_some(),
            ),
            save_blocked,
            document,
            loading: self.loading,
            saving: self.saving,
            error: self.error.clone(),
            warning: self.warning.clone(),
        })
    }

    pub(crate) fn take_text(&mut self) -> Option<FileText> {
        if !std::mem::take(&mut self.text_changed) {
            return None;
        }
        Some(FileText {
            revision: self.revision,
            text: self.document.as_ref().map(|document| document.text.clone()),
        })
    }

    fn close(&mut self) {
        self.opening += 1;
        self.document = None;
        self.loading = false;
        self.error = None;
        self.warning = None;
        self.replace_text();
    }
}

/// Details now shows another repository, or none. A clean buffer goes with it; an unsaved one
/// stays (see the module notes).
pub(crate) fn details_replaced(state: &mut State) {
    let editor = &mut state.file_editor;
    if !editor.is_dirty() && !editor.saving {
        editor.close();
    }
    editor.touch();
}

fn open_repository(state: &State) -> Option<String> {
    state.details.opened().map(|(_, repo)| repo.path.clone())
}

/// An unsaved file of this repository is on screen and says why another cannot be opened. One kept
/// from another repository is not, so it is asked about.
pub(crate) fn request_open(ctx: &Ctx, path: String) {
    let elsewhere = ctx.read(|state| {
        let editor = &state.file_editor;
        let document = editor.document.as_ref().filter(|_| !editor.saving)?;
        let here = open_repository(state)?;
        (document.dirty() && document.repo_path != here).then_some(())
    });
    match elsewhere {
        Some(()) => leave(ctx, Leave::ToFile(path)),
        None => ctx.spawn(open(ctx.clone(), path)),
    }
}

async fn open(ctx: Ctx, path: String) {
    let started = ctx.update(|state| {
        let repo_path = open_repository(state)?;
        let editor = &mut state.file_editor;
        if let Some(document) = &editor.document {
            if document.repo_path == repo_path && document.path == path {
                return None;
            }
        }
        if editor.saving {
            editor.error = Some(rules::SAVE_RUNNING.to_string());
            editor.touch();
            return None;
        }
        if let Some(document) = editor.document.as_ref().filter(|document| document.dirty()) {
            editor.error = Some(rules::another_file_unsaved(&document.path));
            editor.touch();
            return None;
        }
        editor.close();
        editor.loading = true;
        Some((repo_path, editor.opening))
    });
    let Some((repo_path, opening)) = started else {
        return;
    };
    let (root, relative) = (repo_path.clone(), path);
    let read = ctx
        .blocking(move |ports| ports.working_file.read(&root, &relative))
        .await;
    ctx.update(|state| {
        let editor = &mut state.file_editor;
        if editor.opening != opening {
            return;
        }
        editor.loading = false;
        match read {
            Ok(snapshot) => editor.document = Some(Document::from_snapshot(&repo_path, snapshot)),
            Err(error) => editor.error = Some(error),
        }
        editor.replace_text();
    });
}

/// The page's text, typed over `revision`. Dropped when the client has replaced the text since.
/// During a save it is kept as unsaved: the page already shows it, and the save writes what was
/// there when it started.
pub(crate) fn edit(ctx: &Ctx, revision: u32, text: String) {
    ctx.update(|state| {
        let editor = &mut state.file_editor;
        if revision != editor.revision {
            return;
        }
        let Some(document) = editor.document.as_mut() else {
            return;
        };
        if document.save_blocked().is_some() || document.text == text {
            return;
        }
        editor.edits += 1;
        document.text = text;
        if document.pending.is_some() {
            document.pending = Some(document.on_disk());
        }
        editor.error = None;
        editor.touch();
    });
}

/// Save the buffer under a lease, then read the repository again inside it. True when the
/// buffer is clean afterwards with nothing to warn about, so whoever asked may go on.
///
/// `parent` is a lease the caller already holds, so a holder saving is not blocked by itself.
/// Reads take no lease, so a read under way never fails a save.
pub(crate) async fn save(ctx: &Ctx, parent: Option<LeaseId>) -> bool {
    struct Submitted {
        repo_path: String,
        path: String,
        expected: String,
        text: String,
        content: String,
        opening: u32,
    }
    let submitted = ctx.update(|state| {
        let editor = &mut state.file_editor;
        let document = editor.document.as_ref()?;
        if editor.saving {
            return None;
        }
        if !document.dirty() {
            return Some(Err(true));
        }
        if let Some(reason) = document.save_blocked() {
            editor.error = Some(reason);
            editor.touch();
            return Some(Err(false));
        }
        let submitted = Submitted {
            repo_path: document.repo_path.clone(),
            path: document.path.clone(),
            expected: document.expected_on_disk.clone(),
            text: document.text.clone(),
            content: document
                .pending
                .clone()
                .unwrap_or_else(|| document.on_disk()),
            opening: editor.opening,
        };
        editor.saving = true;
        editor.error = None;
        editor.warning = None;
        editor.touch();
        Some(Ok(submitted))
    });
    let submitted = match submitted {
        None => return false,
        Some(Err(go_on)) => return go_on,
        Some(Ok(submitted)) => submitted,
    };
    let Ok(lease) = Lease::take(ctx, parent, Holding::Transaction) else {
        ctx.update(|state| {
            let editor = &mut state.file_editor;
            editor.saving = false;
            editor.error = Some(rules::OTHER_RUNNING.to_string());
            editor.touch();
        });
        return false;
    };
    let (root, relative, expected, content) = (
        submitted.repo_path.clone(),
        submitted.path.clone(),
        submitted.expected.clone(),
        submitted.content.clone(),
    );
    let saved = ctx
        .blocking(move |ports| {
            ports
                .working_file
                .save(&root, &relative, &expected, &content)
        })
        .await;
    let mut messages = Vec::new();
    if saved.is_ok() {
        messages = refresh(ctx, &submitted.repo_path, lease.id()).await;
    }
    drop(lease);
    ctx.update(|state| {
        let editor = &mut state.file_editor;
        editor.saving = false;
        editor.touch();
        let receipt = match saved {
            Ok(receipt) => receipt,
            Err(error) => {
                editor.error = Some(error);
                return false;
            }
        };
        let mut said: Vec<String> = receipt.warnings.iter().map(warning_text).collect();
        said.extend(messages);
        let warning = rules::warning(&said);
        let mut clean = warning.is_none();
        let before = editor
            .document
            .take_if(|_| editor.opening == submitted.opening);
        if let Some(before) = before {
            let changed_after = receipt
                .warnings
                .contains(&WorkingFileSaveWarning::ChangedAfterSave);
            let typed_since = before.text != submitted.text;
            let mut document = Document::from_snapshot(&submitted.repo_path, receipt.snapshot);
            if changed_after || typed_since {
                document.utf8_bom = before.utf8_bom;
                document.line_ending = before.line_ending;
                document.text = before.text.clone();
            }
            if changed_after {
                // The outside change becomes the next exact guard, while what the editor holds
                // stays unsaved over it, even where both look the same.
                document.pending = Some(if typed_since {
                    document.on_disk()
                } else {
                    submitted.content
                });
            }
            let replaced = document.text != before.text;
            clean = clean && !document.dirty();
            editor.document = Some(document);
            editor.error = None;
            editor.warning = warning;
            if replaced {
                editor.replace_text();
            }
        }
        clean
    })
}

fn warning_text(warning: &WorkingFileSaveWarning) -> String {
    match warning {
        WorkingFileSaveWarning::DirectoryDurabilityUnconfirmed { message }
        | WorkingFileSaveWarning::ReadBackFailed { message } => message.clone(),
        WorkingFileSaveWarning::ChangedAfterSave => rules::CHANGED_AFTER_SAVE.to_string(),
    }
}

/// Read the saved repository again, inside the save's lease. Each failure is one sentence.
async fn refresh(ctx: &Ctx, repo_path: &str, lease: LeaseId) -> Vec<String> {
    let mut messages = Vec::new();
    let number = ctx.read(|state| {
        let (number, repo) = state.details.opened()?;
        (repo.path == repo_path).then_some(number)
    });
    if let Some(number) = number {
        if let Some(error) = router::refresh_details(ctx, number).await {
            messages.push(rules::detail_not_refreshed(&error));
        }
    }
    match scan::reprobe_saying_why(ctx, vec![repo_path.to_string()], Some(lease)).await {
        Ok(true) => {}
        Ok(false) => messages.push(rules::status_not_refreshed(None)),
        Err(error) => messages.push(rules::status_not_refreshed(Some(&error))),
    }
    messages
}

/// Where a request to leave the file goes once it may.
#[derive(Clone, Debug)]
pub(crate) enum Leave {
    /// Open this repository in Details.
    To(String),
    /// Open this file of the repository in Details. The unsaved one is in another repository.
    ToFile(String),
    CloseDetails,
    /// Back to the diff, Details staying where it is.
    ToDiff,
}

/// Leave the file, asking first when its buffer is unsaved. Nothing happens while it saves.
pub(crate) fn leave(ctx: &Ctx, leave: Leave) {
    let question = ctx.update(|state| {
        let editor = &state.file_editor;
        if editor.saving {
            return Some(None);
        }
        let document = editor
            .document
            .as_ref()
            .filter(|document| document.dirty())?;
        let here = open_repository(state)?;
        let left = if document.repo_path == here {
            document.path.clone()
        } else {
            rules::in_repository(&document.path, name_of(state, &document.repo_path))
        };
        let (leaving, to) = match &leave {
            Leave::To(path) => {
                let name = name_of(state, path);
                (Leaving::Elsewhere, name.to_string())
            }
            Leave::ToFile(path) => (Leaving::Elsewhere, path.clone()),
            Leave::CloseDetails => (Leaving::Details, String::new()),
            Leave::ToDiff => (Leaving::ToDiff, String::new()),
        };
        let can_save = document.save_blocked().is_none();
        Some(Some((
            rules::leave_question(leaving, &left, &to, can_save),
            can_save,
        )))
    });
    match question {
        Some(None) => {}
        None => go(ctx, leave),
        Some(Some((question, can_save))) => {
            let confirmation = Confirmation {
                title: question.title,
                message: question.message,
                actions: question.actions,
                no_default: true,
                dismiss: "Cancel".to_string(),
            };
            let kind = match leave {
                Leave::ToDiff => DialogKind::CloseFile,
                Leave::To(_) | Leave::ToFile(_) | Leave::CloseDetails => DialogKind::UnsavedFile,
            };
            let dialog = Dialog::choose(kind, confirmation, move |ctx, choice| {
                if can_save && choice == 0 {
                    let ctx = ctx.clone();
                    ctx.clone().spawn(async move {
                        if save(&ctx, None).await {
                            go(&ctx, leave);
                        } else {
                            show_buffer(&ctx);
                        }
                    });
                } else {
                    ctx.update(|state| state.file_editor.close());
                    go(ctx, leave);
                }
            });
            ctx.update(|state| state.dialogs.open(dialog));
        }
    }
}

fn name_of<'a>(state: &'a State, path: &'a str) -> &'a str {
    let repo = state.catalog.repo(path);
    repo.map_or(path, |repo| folder_name(repo))
}

/// Why a save failed is said beside its buffer, so go to the repository that has it.
pub(crate) fn show_buffer(ctx: &Ctx) {
    let elsewhere = ctx.read(|state| {
        let document = state.file_editor.document.as_ref()?;
        let here = open_repository(state);
        (here.as_ref() != Some(&document.repo_path)).then(|| document.repo_path.clone())
    });
    if let Some(path) = elsewhere {
        router::open_details(ctx, &path);
    }
}

fn go(ctx: &Ctx, leave: Leave) {
    match leave {
        Leave::To(path) => router::open_details(ctx, &path),
        Leave::ToFile(path) => ctx.spawn(open(ctx.clone(), path)),
        Leave::CloseDetails => router::close_details(ctx),
        Leave::ToDiff => ctx.update(|state| state.file_editor.close()),
    }
}

fn line_ending_label(line_ending: WorkingFileLineEnding) -> &'static str {
    match line_ending {
        WorkingFileLineEnding::None => "No line endings",
        WorkingFileLineEnding::Lf => "LF",
        WorkingFileLineEnding::Crlf => "CRLF",
        WorkingFileLineEnding::Mixed => "Mixed endings",
    }
}
