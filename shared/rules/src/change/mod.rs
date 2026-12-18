//! How a changed file is named, and the folder tree the files are drawn in.
//!
//! A file can be changed in the index and in the working tree at once, so the predicates below are
//! not exclusive and every presentation takes the side it is drawn for.

pub mod commit;
pub mod diff;
pub mod list;

use crate::name_order;
use gitdash_core::{WorkingTreeSideStatus as Side, WorkingTreeStatusEntry};
use serde::Serialize;
use specta::Type;
use std::collections::HashSet;

/// A file's two sides have separate diffs.
pub fn diff_key(staged: bool, file: &str) -> String {
    format!("{}{file}", if staged { "staged:" } else { "work:" })
}

pub fn has_index_change(change: &WorkingTreeStatusEntry) -> bool {
    change.index_status != Side::None
}

pub fn has_working_tree_change(change: &WorkingTreeStatusEntry) -> bool {
    change.worktree_status != Side::None
}

pub fn is_conflicted(change: &WorkingTreeStatusEntry) -> bool {
    change.conflict_kind != gitdash_core::WorkingTreeConflictKind::None
}

/// Every status letter Git uses. History may carry a similarity score (`R100`), so callers pass
/// its first character; an unknown letter is shown as it is.
pub fn file_status_label(letter: &str) -> String {
    match letter {
        "M" => "Modified",
        "A" => "Added",
        "D" => "Deleted",
        "R" => "Renamed",
        "C" => "Copied",
        "T" => "Type changed",
        "U" => "Conflict",
        other => return other.to_string(),
    }
    .to_string()
}

/// One word, because it is a class-name suffix: "Type changed" whole would add a stray class.
pub fn file_status_tone(letter: &str) -> String {
    let label = file_status_label(letter);
    label.split(' ').next().unwrap_or("").to_lowercase()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub badge: &'static str,
    pub label: &'static str,
    pub tone: &'static str,
}

const fn side_presentation(side: Side) -> Presentation {
    let (badge, label, tone) = match side {
        Side::None => ("", "Unchanged", "unchanged"),
        Side::New => ("N", "New", "added"),
        Side::Added => ("A", "Added", "added"),
        Side::Modified => ("M", "Modified", "modified"),
        Side::Deleted => ("D", "Deleted", "deleted"),
        Side::Renamed => ("R", "Renamed", "renamed"),
        Side::Copied => ("C", "Copied", "copied"),
        Side::TypeChanged => ("T", "Type changed", "type"),
        Side::Unmerged => ("U", "Conflict", "conflict"),
    };
    Presentation { badge, label, tone }
}

/// A conflict is shown as one on both sides, whatever the two columns say.
pub fn presentation(change: &WorkingTreeStatusEntry, staged: bool) -> Presentation {
    let side = if is_conflicted(change) {
        Side::Unmerged
    } else if staged {
        change.index_status
    } else {
        change.worktree_status
    };
    side_presentation(side)
}

pub fn file_name(path: &str) -> &str {
    path.split('/')
        .rfind(|segment| !segment.is_empty())
        .unwrap_or(path)
}

/// Anything drawn in a change tree is filed under its path.
pub trait Filed {
    fn file(&self) -> &str;
}

impl Filed for WorkingTreeStatusEntry {
    fn file(&self) -> &str {
        &self.file
    }
}

impl<T: Filed> Filed for &T {
    fn file(&self) -> &str {
        (**self).file()
    }
}

/// One folder level. The root has no name and is never folded into its only folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeNode<T> {
    pub name: String,
    pub dirs: Vec<ChangeNode<T>>,
    pub files: Vec<T>,
}

pub fn change_tree<T: Filed>(changes: Vec<T>) -> ChangeNode<T> {
    let mut root = ChangeNode {
        name: String::new(),
        dirs: Vec::new(),
        files: Vec::new(),
    };
    for change in changes {
        let segments: Vec<String> = change
            .file()
            .split('/')
            .filter(|segment| !segment.is_empty())
            .map(str::to_string)
            .collect();
        let mut node = &mut root;
        for segment in segments.iter().take(segments.len().saturating_sub(1)) {
            let at = match node.dirs.iter().position(|dir| &dir.name == segment) {
                Some(at) => at,
                None => {
                    node.dirs.push(ChangeNode {
                        name: segment.clone(),
                        dirs: Vec::new(),
                        files: Vec::new(),
                    });
                    node.dirs.len() - 1
                }
            };
            node = &mut node.dirs[at];
        }
        node.files.push(change);
    }
    for dir in &mut root.dirs {
        compact(dir);
    }
    sort(&mut root);
    root
}

/// A folder that holds nothing but one folder is drawn as one row, `a/b`.
fn compact<T>(node: &mut ChangeNode<T>) {
    while node.files.is_empty() && node.dirs.len() == 1 {
        let only = node.dirs.pop().expect("one folder");
        node.name = format!("{}/{}", node.name, only.name);
        node.dirs = only.dirs;
        node.files = only.files;
    }
    for dir in &mut node.dirs {
        compact(dir);
    }
}

fn sort<T: Filed>(node: &mut ChangeNode<T>) {
    node.dirs
        .sort_by_cached_key(|dir| name_order::key(&dir.name));
    node.files
        .sort_by_cached_key(|file| name_order::key(file.file()));
    for dir in &mut node.dirs {
        sort(dir);
    }
}

/// One line of a tree laid flat, in the order it is drawn: a folder, then what is in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TreeLine {
    pub name: String,
    pub depth: u32,
    /// The place of the file in the list beside the tree. A folder has none.
    pub file: Option<u32>,
}

struct Placed<'a> {
    file: &'a str,
    at: u32,
}

impl Filed for Placed<'_> {
    fn file(&self) -> &str {
        self.file
    }
}

pub fn tree_lines<T: Filed>(files: &[T]) -> Vec<TreeLine> {
    let placed = (0u32..).zip(files).map(|(at, file)| Placed {
        file: file.file(),
        at,
    });
    let mut lines = Vec::new();
    lay_flat(&change_tree(placed.collect()), 0, &mut lines);
    lines
}

fn lay_flat(node: &ChangeNode<Placed>, depth: u32, lines: &mut Vec<TreeLine>) {
    for dir in &node.dirs {
        lines.push(TreeLine {
            name: dir.name.clone(),
            depth,
            file: None,
        });
        lay_flat(dir, depth + 1, lines);
    }
    for placed in &node.files {
        lines.push(TreeLine {
            name: file_name(placed.file).to_string(),
            depth,
            file: Some(placed.at),
        });
    }
}

/// The exact Git paths an action on some rows names: a move names both its paths, and no path is
/// named twice. An action on a folder names these rather than the folder, so it never reaches a
/// file the folder gained after it was drawn, or one from another section.
pub fn selection_paths(changes: &[&WorkingTreeStatusEntry]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for change in changes {
        let paths = if change.from.is_empty() {
            vec![&change.file]
        } else {
            vec![&change.from, &change.file]
        };
        for path in paths {
            if seen.insert(path.clone()) {
                files.push(path.clone());
            }
        }
    }
    files
}

/// Every file below a folder, in the order the tree shows them: its folders first.
pub fn node_files<T>(node: &ChangeNode<T>) -> Vec<&T> {
    let mut files = Vec::new();
    for dir in &node.dirs {
        files.extend(node_files(dir));
    }
    files.extend(node.files.iter());
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    struct File(&'static str);

    impl Filed for File {
        fn file(&self) -> &str {
            self.0
        }
    }

    #[test]
    fn a_tree_laid_flat_names_each_file_by_its_place_in_the_list() {
        let lines = tree_lines(&[File("z.ts"), File("src/ui/b.ts"), File("src/ui/a.ts")]);
        let seen: Vec<_> = lines
            .iter()
            .map(|line| (line.depth, line.name.as_str(), line.file))
            .collect();
        assert_eq!(
            seen,
            [
                (0, "src/ui", None),
                (1, "a.ts", Some(2)),
                (1, "b.ts", Some(1)),
                (0, "z.ts", Some(0)),
            ]
        );
    }
}
