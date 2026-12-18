//! The stash: what each entry says about itself, and the questions asked before changing it.
//!
//! Drop is the only operation in GitDash that genuinely loses data: stashed changes live on no
//! branch, and once deleted they are gone. So it is the one stash action with a confirmation,
//! and that confirmation reads out what is about to go.

use crate::change::{diff_key, tree_lines, Filed, TreeLine};
use crate::dialog::{Confirmation, Field, Prompt, PromptAction};
use crate::time;
use gitdash_core::{Repo, StashEntry};
use serde::Serialize;
use specta::Type;

/// One entry as the pane draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct StashRow {
    pub sha: String,
    /// `stash@{0}`.
    pub reference: String,
    pub message: String,
    pub date: String,
    pub files: Vec<StashFile>,
    pub tree: Vec<TreeLine>,
    /// What is inside decides whether to restore it far better than what it is called.
    pub files_summary: String,
    pub files_hint: String,
    /// Apply keeps the entry and Pop consumes it. The names alone do not say so, and choosing
    /// wrong costs one stray entry or one missing backup.
    pub apply_hint: String,
    pub pop_hint: String,
    pub drop_hint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct StashFile {
    pub file: String,
    /// What its diff is called in the diff pane, which shows a stash as working-tree changes.
    pub key: String,
    /// "New" for a file Git did not track: no commit has it, so the entry may be its only copy.
    pub note: String,
}

impl Filed for StashFile {
    fn file(&self) -> &str {
        &self.file
    }
}

/// What the pane says around its entries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct StashWords {
    pub drop_all_hint: String,
    pub push_hint: String,
    pub unreadable: String,
    pub reading: String,
    pub empty: String,
}

const NEW: &str = "New";

pub const NO_LIST: &str = "The engine returned no stash list.";

pub fn row(entry: &StashEntry, now_millis: i64) -> StashRow {
    let reference = &entry.reference;
    let files_summary = match entry.files.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} +{}", rest.len()),
    };
    let files: Vec<StashFile> = entry
        .files
        .iter()
        .map(|file| StashFile {
            file: file.clone(),
            key: diff_key(false, file),
            note: if entry.new_files.contains(file) {
                NEW.to_string()
            } else {
                String::new()
            },
        })
        .collect();
    StashRow {
        sha: entry.sha.clone(),
        reference: reference.clone(),
        message: entry.message.clone(),
        date: time::relative(entry.date, now_millis),
        tree: tree_lines(&files),
        files,
        files_summary,
        files_hint: entry.files.join("\n"),
        apply_hint: format!("Put these changes back and keep {reference} in the stash"),
        pop_hint: format!("Put these changes back and remove {reference}"),
        drop_hint: format!("Drop {reference} — the changes are gone for good"),
    }
}

pub fn words(dirty: bool) -> StashWords {
    StashWords {
        drop_all_hint: "Drop every stash entry at once — the changes are gone for good".to_string(),
        push_hint: if dirty {
            "Put changes aside — choose what goes in and label the entry"
        } else {
            "Nothing to stash"
        }
        .to_string(),
        unreadable: "Couldn't read the stash".to_string(),
        reading: "Reading the stash…".to_string(),
        empty: "Nothing stashed".to_string(),
    }
}

pub fn drop(entry: &StashEntry) -> Confirmation {
    Confirmation::one(
        format!("Drop {}?", entry.reference),
        format!(
            "These changes are not on any branch. Dropping the stash discards them for good.\n\n{}",
            listed(&entry.files, |file| file.clone())
        ),
        "Drop it",
        true,
    )
}

/// `entries` are the ones read out, which are what the press authorises whatever a re-read puts
/// in the list meanwhile.
pub fn drop_all(entries: &[StashEntry]) -> Confirmation {
    let count = entries.len();
    Confirmation::one(
        format!(
            "Drop all {count} stash{}?",
            if count == 1 { "" } else { "es" }
        ),
        format!(
            "These entries are not on any branch. Dropping the stash discards them all for \
             good.\n\n{}",
            listed(entries, |entry| format!(
                "{}  {}",
                entry.reference, entry.message
            ))
        ),
        "Drop all",
        true,
    )
}

/// What goes into the stash, chosen at push time: [`STAGED_ONLY`], [`INCLUDE_NEW`] or
/// [`TRACKED`]. The three are peers rather than checkboxes because two of them contradict each
/// other, and a pair of ticked boxes saying opposite things is what the engine's parser refuses.
pub fn push(repo: &Repo) -> Prompt {
    let tracked = repo.staged + repo.unstaged > 0;
    let dirty = tracked || repo.untracked > 0;
    let branch = &repo.branch;
    let action = |label: &str, hint: &str, allowed: bool| PromptAction {
        label: label.to_string(),
        hint: Some(hint.to_string()),
        disabled: !allowed,
    };
    Prompt {
        title: format!("Stash changes on {branch}?"),
        message: [
            "Tracked puts away staged and unstaged edits; New files stay where they are.",
            "Include New adds files Git does not yet track.",
            "Staged only puts away exactly the index and leaves everything else in place.",
            "Apply or Pop brings a stash back later.",
        ]
        .join("\n"),
        fields: vec![Field {
            label: Some("Stash label".to_string()),
            placeholder: format!("Label (optional — git says \"WIP on {branch}\")"),
            initial: String::new(),
            required: false,
        }],
        actions: vec![
            action(
                "Staged only",
                if repo.staged == 0 {
                    "Nothing is staged"
                } else {
                    "git stash push --staged"
                },
                repo.staged > 0,
            ),
            action("Include New", "Stash tracked changes and New files", dirty),
            action(
                "Stash tracked",
                if tracked {
                    "git stash push"
                } else {
                    "No tracked changes to stash"
                },
                tracked,
            ),
        ],
    }
}

pub const STAGED_ONLY: u32 = 0;
pub const INCLUDE_NEW: u32 = 1;
pub const TRACKED: u32 = 2;

const SHOWN: usize = 8;

fn listed<T>(items: &[T], say: impl Fn(&T) -> String) -> String {
    let shown: Vec<String> = items
        .iter()
        .take(SHOWN)
        .map(|item| format!("· {}", say(item)))
        .collect();
    let shown = shown.join("\n");
    if items.len() > SHOWN {
        format!("{shown}\n· and {} more", items.len() - SHOWN)
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(files: &[&str]) -> StashEntry {
        StashEntry {
            index: 0,
            reference: "stash@{0}".to_string(),
            sha: "s".to_string(),
            message: "WIP".to_string(),
            date: 0,
            files: files.iter().map(|file| file.to_string()).collect(),
            new_files: Vec::new(),
        }
    }

    #[test]
    fn a_new_file_says_so_and_a_drop_reads_it_out() {
        let entry = StashEntry {
            new_files: vec!["b.rs".to_string()],
            ..entry(&["a.rs", "b.rs"])
        };
        let notes: Vec<String> = row(&entry, 0).files.into_iter().map(|f| f.note).collect();
        assert_eq!(notes, ["", "New"]);
        assert!(drop(&entry).message.ends_with("· a.rs\n· b.rs"));
    }

    #[test]
    fn a_drop_reads_out_what_goes() {
        let ten: Vec<String> = (1..=10).map(|n| format!("f{n}")).collect();
        let ten: Vec<&str> = ten.iter().map(String::as_str).collect();
        let cases: [(&[&str], &str, &str); 3] = [
            (&[], "", ""),
            (&["a.rs"], "· a.rs", "a.rs"),
            (&ten, "· f8\n· and 2 more", "f1 +9"),
        ];
        for (files, tail, summary) in cases {
            let entry = entry(files);
            assert!(drop(&entry).message.ends_with(tail), "{files:?}");
            assert_eq!(row(&entry, 0).files_summary, summary, "{files:?}");
        }
        let two = [entry(&[]), entry(&[])];
        assert_eq!(drop_all(&two).title, "Drop all 2 stashes?");
        assert_eq!(drop_all(&two[..1]).title, "Drop all 1 stash?");
    }
}
