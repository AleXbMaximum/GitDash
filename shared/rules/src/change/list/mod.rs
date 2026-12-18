//! The change list as Details draws it: three sections, each a folder tree.
//!
//! Two sections rather than a "commit this" checkbox per file, because the engine's commit takes
//! the whole index, files added in a terminal included. **Staged** is what a commit takes whenever
//! it is not empty, and everything else sits below it in one list. A conflicted path has an
//! unmerged index entry, so it is in the index, but no commit can include it while it stays that
//! way: listed under Staged it read as done, and unstaging it dropped Git's record of the
//! conflict. Conflicts get their own section, above both, because they are the thing to do next.
//!
//! Every action on a row or a folder carries the exact paths it names (`paths`), fixed when the
//! list was made, so it never reaches a file the folder gained later or one from another section.

use super::commit::{commit_facts, same_inputs, CommitFacts};
use super::{
    change_tree, diff_key, file_name, has_index_change, has_working_tree_change, is_conflicted,
    node_files, presentation, selection_paths, ChangeNode,
};
use gitdash_core::{Repo, RepoDetail, WorkingTreeStatusEntry};
use serde::Serialize;
use specta::Type;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangeList {
    /// Only the sections that have files, in the order drawn.
    pub sections: Vec<ChangeSection>,
    /// Every file row's diff key, in the order drawn. The first is focused when the diff shown is
    /// none of them.
    pub keys: Vec<String>,
    /// Conflicted files by either account. The overview and the detail can be one read apart, and
    /// a conflict missed lets "Commit all changes" mark every conflict resolved, so both count.
    pub conflicted: u32,
    /// Why nothing may be committed while `conflicted` is not zero.
    pub conflict_help: String,
    /// What the commit box says and may do.
    pub commit: CommitFacts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum SectionKind {
    Conflicts,
    Staged,
    Changes,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangeSection {
    pub action: u32,
    pub kind: SectionKind,
    pub title: String,
    /// A sentence under the title, for a section whose name does not say what to do with it.
    pub note: Option<String>,
    pub count: u32,
    /// Its rows show the index side. An action on them unstages.
    pub staged: bool,
    /// Its rows may be discarded.
    pub discardable: bool,
    /// "Stage" or "Unstage".
    pub verb: String,
    /// What "… all" names.
    pub paths: Vec<String>,
    pub folders: Vec<ChangeFolder>,
    pub files: Vec<ChangeRow>,
}

/// A folder of one section. A chain of folders that hold nothing but one folder is one row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangeFolder {
    pub action: u32,
    /// From the repository's top, which is also how a folded folder is remembered.
    pub path: String,
    pub name: String,
    pub paths: Vec<String>,
    /// The title of its stage or unstage action.
    pub act_title: String,
    pub folders: Vec<ChangeFolder>,
    pub files: Vec<ChangeRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangeRow {
    pub action: u32,
    /// Its diff's key.
    pub key: String,
    pub file: String,
    /// Its full path, and where it moved from.
    pub title: String,
    pub name: String,
    pub badge: String,
    pub label: String,
    /// A class-name suffix.
    pub tone: String,
    pub paths: Vec<String>,
    /// The title of its stage or unstage button.
    pub act_title: String,
}

/// Whether [`change_list`] would say the same of both readings. Cheaper than making the list, and
/// far cheaper than sending one of thousands of files again because a branch was fetched.
pub fn same_list(before: (&Repo, &RepoDetail), now: (&Repo, &RepoDetail)) -> bool {
    before.1.index_identity == now.1.index_identity
        && before.1.changes == now.1.changes
        && before.0.conflicts == now.0.conflicts
        && before.0.sequencer.is_empty() == now.0.sequencer.is_empty()
        && same_inputs(before, now)
}

pub fn change_list(repo: &Repo, detail: &RepoDetail) -> ChangeList {
    let changes = &detail.changes;
    // A conflicted path can carry state on both sides. It is listed once, in Conflicts.
    let conflicts: Vec<_> = changes.iter().filter(|c| is_conflicted(c)).collect();
    let staged: Vec<_> = changes
        .iter()
        .filter(|c| has_index_change(c) && !is_conflicted(c))
        .collect();
    let unstaged: Vec<_> = changes
        .iter()
        .filter(|c| has_working_tree_change(c) && !is_conflicted(c))
        .collect();

    // During a stopped operation the staged rows are resolutions, and unstaging one puts HEAD's
    // side back in the index while the file keeps the merged text. The engine refuses this for a
    // file still conflicted; for one already resolved it is a legitimate act, so it is said.
    let staged_note = (!repo.sequencer.is_empty() && !staged.is_empty()).then(|| {
        "Unstaging here puts HEAD's side back in the index — your resolution stays only in the file"
            .to_string()
    });
    let sections = [
        (
            SectionKind::Conflicts,
            "Conflicts",
            Some("Resolve each file, then stage it to mark it resolved".to_string()),
            conflicts.clone(),
            false,
        ),
        (SectionKind::Staged, "Staged", staged_note, staged, true),
        (SectionKind::Changes, "Changes", None, unstaged, false),
    ];
    let sections: Vec<ChangeSection> = sections
        .into_iter()
        .filter(|(.., rows, _)| !rows.is_empty())
        .map(|(kind, title, note, rows, staged)| section(kind, title, note, &rows, staged))
        .collect();

    let mut keys = Vec::new();
    for section in &sections {
        collect_keys(&section.folders, &section.files, &mut keys);
    }
    let conflicted: HashSet<&str> = repo
        .conflicts
        .iter()
        .map(String::as_str)
        .chain(conflicts.iter().map(|change| change.file.as_str()))
        .collect();
    let conflicted = conflicted.len() as u32;
    let conflict_help = format!(
        "Resolve the {conflicted} conflicted file(s) first — staging one marks it resolved"
    );
    let staged_count = sections
        .iter()
        .find(|section| section.kind == SectionKind::Staged)
        .map_or(0, |section| section.count);
    let commit = commit_facts(
        repo,
        detail,
        staged_count,
        sections.is_empty(),
        conflicted,
        &conflict_help,
    );
    ChangeList {
        sections,
        keys,
        conflicted,
        conflict_help,
        commit,
    }
}

fn section(
    kind: SectionKind,
    title: &str,
    note: Option<String>,
    rows: &[&WorkingTreeStatusEntry],
    staged: bool,
) -> ChangeSection {
    let verb = if staged { "Unstage" } else { "Stage" };
    let tree = change_tree(rows.to_vec());
    let (folders, files) = level(&tree, "", staged, verb);
    ChangeSection {
        action: 0,
        kind,
        title: title.to_string(),
        note,
        count: rows.len() as u32,
        staged,
        discardable: kind == SectionKind::Changes,
        verb: verb.to_string(),
        paths: selection_paths(rows),
        folders,
        files,
    }
}

fn level(
    node: &ChangeNode<&WorkingTreeStatusEntry>,
    parent: &str,
    staged: bool,
    verb: &str,
) -> (Vec<ChangeFolder>, Vec<ChangeRow>) {
    let folders = node
        .dirs
        .iter()
        .map(|dir| {
            let path = if parent.is_empty() {
                dir.name.clone()
            } else {
                format!("{parent}/{}", dir.name)
            };
            let below: Vec<&WorkingTreeStatusEntry> =
                node_files(dir).into_iter().copied().collect();
            let paths = selection_paths(&below);
            let (folders, files) = level(dir, &path, staged, verb);
            let count = paths.len();
            ChangeFolder {
                action: 0,
                act_title: format!(
                    "{verb} Tree for {count} explicit path{} under {path}",
                    if count == 1 { "" } else { "s" }
                ),
                name: dir.name.clone(),
                path,
                paths,
                folders,
                files,
            }
        })
        .collect();
    let files = node
        .files
        .iter()
        .map(|change| row(change, staged, verb))
        .collect();
    (folders, files)
}

fn row(change: &WorkingTreeStatusEntry, staged: bool, verb: &str) -> ChangeRow {
    let shown = presentation(change, staged);
    ChangeRow {
        action: 0,
        key: diff_key(staged, &change.file),
        file: change.file.clone(),
        title: if change.from.is_empty() {
            change.file.clone()
        } else {
            format!("{} → {}", change.from, change.file)
        },
        name: file_name(&change.file).to_string(),
        badge: shown.badge.to_string(),
        label: shown.label.to_string(),
        tone: shown.tone.to_string(),
        paths: selection_paths(&[change]),
        act_title: if is_conflicted(change) && verb == "Stage" {
            "Staging a conflicted file marks it resolved".to_string()
        } else {
            format!("{verb} {}", change.file)
        },
    }
}

fn collect_keys(folders: &[ChangeFolder], files: &[ChangeRow], keys: &mut Vec<String>) {
    for folder in folders {
        collect_keys(&folder.folders, &folder.files, keys);
    }
    keys.extend(files.iter().map(|row| row.key.clone()));
}

#[cfg(test)]
mod tests;
