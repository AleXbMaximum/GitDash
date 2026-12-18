//! One commit in full, as its expanded row shows it.

use super::graph::short_sha;
use crate::change::{file_status_label, file_status_tone, tree_lines, Filed, TreeLine};
use crate::time::{self, LocalTime};
use crate::wording;
use gitdash_core::CommitDetail;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CommitView {
    pub sha: String,
    /// Short, two spaces apart. Empty for a root commit.
    pub parents: String,
    pub author: String,
    pub date: String,
    pub message: String,
    pub files: Vec<CommitFileRow>,
    pub tree: Vec<TreeLine>,
    pub churn: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CommitFileRow {
    pub file: String,
    /// git's own letter for what happened.
    pub status: String,
    /// What the letter says in words.
    pub label: String,
    /// One lowercase word for the colour of the letter.
    pub tone: String,
    pub churn: String,
}

impl Filed for CommitFileRow {
    fn file(&self) -> &str {
        &self.file
    }
}

/// What the expanded row says instead of a commit.
pub const LOADING: &str = "Loading commit…";
pub const UNREADABLE: &str =
    "Couldn't read this commit — collapse the row and open it again to retry";

pub fn view(detail: &CommitDetail, local: &dyn Fn(i64) -> LocalTime) -> CommitView {
    let parents: Vec<&str> = detail.parents.iter().map(|sha| short_sha(sha)).collect();
    let insertions = detail.files.iter().map(|file| file.insertions).sum();
    let deletions = detail.files.iter().map(|file| file.deletions).sum();
    let files: Vec<CommitFileRow> = detail
        .files
        .iter()
        .map(|file| {
            // History may carry a similarity score (`R100`); the letter is its first character.
            let letter = file.status.get(..1).unwrap_or("");
            CommitFileRow {
                file: file.file.clone(),
                status: file.status.clone(),
                label: file_status_label(letter),
                tone: file_status_tone(letter),
                churn: if file.binary {
                    "binary".to_string()
                } else {
                    wording::churn(file.insertions, file.deletions)
                },
            }
        })
        .collect();
    CommitView {
        sha: detail.sha.clone(),
        parents: parents.join("  "),
        author: format!("{} <{}>", detail.author, detail.email),
        date: if detail.time > 0 {
            time::absolute(local(detail.time))
        } else {
            String::new()
        },
        message: if detail.body.is_empty() {
            detail.subject.clone()
        } else {
            format!("{}\n\n{}", detail.subject, detail.body)
        },
        tree: tree_lines(&files),
        files,
        churn: wording::churn(insertions, deletions),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitdash_core::CommitFile;

    #[test]
    fn a_file_says_what_happened_to_it_in_words_and_one_tone() {
        let at = |_| LocalTime {
            year: 2026,
            month: 1,
            day: 2,
            hour: 3,
            minute: 4,
        };
        let file = |status: &str| CommitFile {
            file: "a.rs".to_string(),
            status: status.to_string(),
            ..CommitFile::default()
        };
        let detail = CommitDetail {
            files: vec![file("M"), file("R100"), file("T"), file("?")],
            ..CommitDetail::default()
        };
        let seen: Vec<(String, String)> = view(&detail, &at)
            .files
            .into_iter()
            .map(|file| (file.label, file.tone))
            .collect();
        let expected: Vec<(&str, &str)> = vec![
            ("Modified", "modified"),
            ("Renamed", "renamed"),
            ("Type changed", "type"),
            ("?", "?"),
        ];
        assert_eq!(
            seen,
            expected
                .into_iter()
                .map(|(label, tone)| (label.to_string(), tone.to_string()))
                .collect::<Vec<_>>()
        );
    }
}
