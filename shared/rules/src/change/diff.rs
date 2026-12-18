//! What a file's diff says besides its text: the note that stands where the text would be, the
//! churn and the cut. The text itself, and how its lines are coloured, are the interface's.

use crate::wording;
use gitdash_core::{FileDiff, FileDiffStatus};
use serde::Serialize;
use specta::Type;

pub const BINARY: &str = "Binary file — no text diff";
pub const NEW_TOO_LARGE: &str = "New file — text diff exceeds the display limit";
pub const NEW_EMPTY: &str = "New file — no textual content";
pub const NO_TEXTUAL_CHANGES: &str = "No textual changes";
pub const CUT: &str = "… truncated — the rest is too large to show here";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DiffWords {
    /// Said instead of the text, when there is none to show.
    pub note: Option<String>,
    /// Lines added and removed, empty when there are none.
    pub churn: String,
    /// Said after the text when the engine stopped at its size limit.
    pub cut: Option<String>,
    /// What the staged mark means, for the indexed side of a file.
    pub staged_help: Option<String>,
}

pub const STAGED_HELP: &str = "The indexed side — this is what a commit would include";

pub fn diff_words(diff: &FileDiff, staged: bool) -> DiffWords {
    let churn = wording::churn(diff.insertions as i64, diff.deletions as i64);
    let note = if diff.binary {
        Some(BINARY)
    } else if diff.body.is_empty() {
        Some(match (diff.status, diff.truncated) {
            (FileDiffStatus::New, true) => NEW_TOO_LARGE,
            (FileDiffStatus::New, false) => NEW_EMPTY,
            _ => NO_TEXTUAL_CHANGES,
        })
    } else {
        None
    };
    DiffWords {
        cut: (note.is_none() && diff.truncated).then(|| CUT.to_string()),
        note: note.map(str::to_string),
        churn,
        staged_help: staged.then(|| STAGED_HELP.to_string()),
    }
}

/// Lines added and removed over every file of one pane.
pub fn total_churn<'a>(diffs: impl IntoIterator<Item = &'a FileDiff>) -> String {
    let (insertions, deletions) = diffs.into_iter().fold((0, 0), |(added, removed), diff| {
        (
            added + diff.insertions as i64,
            removed + diff.deletions as i64,
        )
    });
    wording::churn(insertions, deletions)
}

/// The diff pane's own sentences, which do not depend on a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DiffPaneWords {
    pub failed: String,
    /// Under `failed` when the engine gave no reason.
    pub no_reason: String,
    pub clean: String,
}

impl Default for DiffPaneWords {
    fn default() -> Self {
        Self {
            failed: "Couldn't read the diff".into(),
            no_reason: "No reason was reported — try again.".into(),
            clean: "The working tree is clean".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(status: FileDiffStatus, body: &str, binary: bool, truncated: bool) -> FileDiff {
        FileDiff {
            file: "a".into(),
            status,
            insertions: 3,
            deletions: 0,
            binary,
            truncated,
            body: body.into(),
        }
    }

    #[test]
    fn a_diff_with_no_text_says_why_and_one_with_text_says_only_when_it_was_cut() {
        use FileDiffStatus::{Modified, New};
        // These sentences were `DiffBody.tsx`'s, and are kept word for word.
        let cases = [
            (
                "binary",
                diff(Modified, "", true, false),
                Some(BINARY),
                None,
            ),
            (
                "binary with a body",
                diff(Modified, "x", true, true),
                Some(BINARY),
                None,
            ),
            (
                "a new file too large",
                diff(New, "", false, true),
                Some(NEW_TOO_LARGE),
                None,
            ),
            (
                "a new empty file",
                diff(New, "", false, false),
                Some(NEW_EMPTY),
                None,
            ),
            (
                "a modified file, no text",
                diff(Modified, "", false, false),
                Some(NO_TEXTUAL_CHANGES),
                None,
            ),
            ("text", diff(Modified, "@@\n+a", false, false), None, None),
            (
                "cut text",
                diff(Modified, "@@\n+a", false, true),
                None,
                Some(CUT),
            ),
        ];
        for (name, diff, note, cut) in cases {
            let words = diff_words(&diff, false);
            assert_eq!(words.note.as_deref(), note, "{name}");
            assert_eq!(words.cut.as_deref(), cut, "{name}");
            assert_eq!(words.churn, "+3", "{name}");
            assert_eq!(words.staged_help, None, "{name}");
            assert_eq!(
                diff_words(&diff, true).staged_help.as_deref(),
                Some(STAGED_HELP),
                "{name}"
            );
        }
        let two = [
            diff(Modified, "x", false, false),
            diff(Modified, "y", false, false),
        ];
        assert_eq!(total_churn(&two), "+6");
        assert_eq!(total_churn(&[]), "");
    }
}
