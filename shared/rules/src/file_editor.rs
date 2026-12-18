//! What the file editor decides and says about one working-copy file.
//!
//! The editor shows text with `\n` line breaks and no byte-order mark; the disk keeps whatever the
//! file had. [`editable_text`] and [`disk_content`] convert between the two, and a file whose
//! endings are mixed is never converted, because no single rule could write it back unchanged.

use crate::dialog::Choice;
use serde::Serialize;
use specta::Type;

pub const MIXED_ENDINGS: &str = "Mixed line endings are read-only in GitDash; open this file in your external editor to preserve them exactly.";
pub const SAVE_RUNNING: &str =
    "Wait for the current file save to finish before opening another file.";
pub const OTHER_RUNNING: &str = "Another repository operation is still running.";
pub const NOT_SAVED: &str = "The file was not saved.";
pub const CHANGED_AFTER_SAVE: &str = "The file was replaced, then changed again outside GitDash. The editor kept your submitted text as unsaved changes over the latest disk version.";
pub const STATUS_NOT_REFRESHED: &str =
    "The file was saved, but repository status could not be refreshed.";

/// Why the buffer may not be saved: the host's reason, or endings no rule can keep.
pub fn save_blocked(unavailable: Option<&str>, mixed_endings: bool) -> Option<String> {
    match unavailable {
        Some(reason) => Some(reason.to_string()),
        None => mixed_endings.then(|| MIXED_ENDINGS.to_string()),
    }
}

/// The text the editor shows for these exact file contents.
pub fn editable_text(content: &str, utf8_bom: bool) -> String {
    let content = match content.strip_prefix('\u{feff}') {
        Some(rest) if utf8_bom => rest,
        _ => content,
    };
    content.replace("\r\n", "\n").replace('\r', "\n")
}

/// The bytes a save writes for the editor's text, in the file's own shape.
pub fn disk_content(text: &str, utf8_bom: bool, crlf: bool) -> String {
    let text = if crlf {
        text.replace('\n', "\r\n")
    } else {
        text.to_string()
    };
    if utf8_bom {
        format!("\u{feff}{text}")
    } else {
        text
    }
}

pub fn another_file_unsaved(path: &str) -> String {
    format!("Save or close {path} before editing another file.")
}

pub fn detail_not_refreshed(error: &str) -> String {
    format!("The file was saved, but the detail view could not be refreshed: {error}")
}

pub fn status_not_refreshed(error: Option<&str>) -> String {
    match error {
        Some(error) => {
            format!("The file was saved, but repository status could not be refreshed: {error}")
        }
        None => STATUS_NOT_REFRESHED.to_string(),
    }
}

/// One sentence of everything a save warned about, or none.
pub fn warning(messages: &[String]) -> Option<String> {
    (!messages.is_empty()).then(|| messages.join(" "))
}

/// An unsaved file named from outside its repository.
pub fn in_repository(path: &str, repo: &str) -> String {
    format!("{path} in {repo}")
}

/// What the editor's frame says, from what the buffer is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct EditorWords {
    pub back: String,
    /// "Edit", or "View" when the buffer cannot be saved.
    pub mode: String,
    pub save: String,
    pub save_help: String,
    pub status: String,
    pub status_note: String,
    pub loading: String,
    pub open_failed: String,
    pub unavailable: String,
}

pub fn editor_words(read_only: bool, dirty: bool, saving: bool, has_warning: bool) -> EditorWords {
    let status = if read_only {
        "Read-only working copy"
    } else if dirty {
        "Unsaved changes"
    } else if has_warning {
        "Working copy saved with warnings"
    } else {
        "Working copy saved"
    };
    let note = if read_only {
        "This buffer cannot be saved in GitDash."
    } else {
        "Save updates the working copy only; it does not stage the file."
    };
    EditorWords {
        back: "Back to diff".into(),
        mode: if read_only { "View" } else { "Edit" }.into(),
        save: if saving { "Saving…" } else { "Save" }.into(),
        save_help: "Save the working file".into(),
        status: status.into(),
        status_note: note.into(),
        loading: "Loading file…".into(),
        open_failed: "Couldn't open the file".into(),
        unavailable: "The file is unavailable.".into(),
    }
}

/// The file's line endings and the size a save would write, as the editor's title says them.
pub fn encoding_label(line_ending: &str, bytes: u32, utf8_bom: bool) -> String {
    let digits = bytes.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let bom = if utf8_bom { " · UTF-8 BOM" } else { "" };
    format!("{line_ending} · {grouped} bytes{bom}")
}

/// Where leaving the file would go: another repository or file, closing Details, or back to the
/// diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    Quit,
    Elsewhere,
    Details,
    ToDiff,
}

/// The question asked before an unsaved buffer is left. Its first action, Save, is offered only
/// when saving is possible; the last always leaves without saving.
pub struct LeaveQuestion {
    pub title: String,
    pub message: String,
    pub actions: Vec<Choice>,
}

pub fn leave_question(leaving: Leaving, path: &str, to: &str, can_save: bool) -> LeaveQuestion {
    let (title, message, save, discard) = match leaving {
        Leaving::Elsewhere => (
            format!("Open {to} with unsaved file changes?"),
            format!("Save {path} before moving on, or discard only the editor buffer. Save updates the working copy and does not stage it."),
            "Save and open",
            "Open without saving",
        ),
        Leaving::Quit => (
            "Quit GitDash with unsaved file changes?".to_string(),
            format!("Save {path} before quitting? Saving updates the working copy without staging it."),
            "Save and quit",
            "Quit without saving",
        ),
        Leaving::Details => (
            "Close repository details with unsaved file changes?".to_string(),
            format!("Save {path} before closing, or discard only the editor buffer. Save updates the working copy and does not stage it."),
            "Save and close",
            "Close without saving",
        ),
        Leaving::ToDiff => (
            "Close this file with unsaved changes?".to_string(),
            format!("Save {path} before returning to the diff, or discard only the editor buffer. The working-tree file is unchanged until Save succeeds."),
            "Save and close",
            "Discard editor changes",
        ),
    };
    let mut actions = Vec::new();
    if can_save {
        actions.push(Choice {
            label: save.into(),
            danger: false,
        });
    }
    actions.push(Choice {
        label: discard.into(),
        danger: true,
    });
    LeaveQuestion {
        title,
        message,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_and_the_disk_agree_on_every_shape() {
        for (content, bom, crlf, text) in [
            ("a\nb", false, false, "a\nb"),
            ("a\r\nb\r\n", false, true, "a\nb\n"),
            ("\u{feff}a\nb", true, false, "a\nb"),
            ("\u{feff}a\r\nb", true, true, "a\nb"),
            ("no ending", false, false, "no ending"),
        ] {
            assert_eq!(editable_text(content, bom), text, "{content:?}");
            assert_eq!(disk_content(text, bom, crlf), content, "{content:?}");
        }
        // A lone carriage return reads as a line break; a BOM the snapshot does not report stays.
        assert_eq!(editable_text("a\rb", false), "a\nb");
        assert_eq!(editable_text("\u{feff}a", false), "\u{feff}a");
    }

    #[test]
    fn the_frame_says_what_the_buffer_is_and_groups_the_size() {
        assert_eq!(
            encoding_label("LF", 1_234_567, true),
            "LF · 1,234,567 bytes · UTF-8 BOM"
        );
        assert_eq!(encoding_label("CRLF", 12, false), "CRLF · 12 bytes");
        let words =
            |read_only, dirty, warning| editor_words(read_only, dirty, false, warning).status;
        assert_eq!(words(true, true, true), "Read-only working copy");
        assert_eq!(words(false, true, false), "Unsaved changes");
        assert_eq!(
            words(false, false, true),
            "Working copy saved with warnings"
        );
        assert_eq!(words(false, false, false), "Working copy saved");
        assert_eq!(editor_words(false, true, true, false).save, "Saving…");
    }

    #[test]
    fn the_host_reason_comes_before_mixed_endings() {
        assert_eq!(
            save_blocked(Some("read only"), true).as_deref(),
            Some("read only")
        );
        assert_eq!(save_blocked(None, true).as_deref(), Some(MIXED_ENDINGS));
        assert_eq!(save_blocked(None, false), None);
    }

    #[test]
    fn a_blocked_save_is_not_offered_on_the_way_out() {
        let labels = |question: LeaveQuestion| -> Vec<String> {
            question
                .actions
                .into_iter()
                .map(|action| action.label)
                .collect()
        };
        assert_eq!(
            labels(leave_question(Leaving::Elsewhere, "a.txt", "b", true)),
            ["Save and open", "Open without saving"]
        );
        assert_eq!(
            labels(leave_question(Leaving::Details, "a.txt", "", false)),
            ["Close without saving"]
        );
        assert_eq!(
            labels(leave_question(Leaving::ToDiff, "a.txt", "", true)),
            ["Save and close", "Discard editor changes"]
        );
    }
}
