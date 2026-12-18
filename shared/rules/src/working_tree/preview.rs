//! The bounded diff a repository row shows when its line counts are opened.
//!
//! The scan names the changed paths; patch bodies are read only once the disclosure opens, and
//! only for a few of them, each cut short.

use gitdash_core::{Repo, WorkingTreeChange, WorkingTreeChangeCategory as Category};
use std::collections::HashSet;

pub const LIMIT: usize = 8;
pub const CONTEXT: usize = 1;
pub const MAX_BYTES: usize = 12_000;
/// Previews kept at once, and reads under way at once. A quick pointer sweep down the list must
/// not become a burst of processes.
pub const KEPT: usize = 6;
pub const AT_ONCE: usize = 2;

pub const READING: &str = "Reading a bounded diff preview…";
pub const NO_FILES: &str = "No textual diff is available.";
pub const NO_DIFF: &str = "The engine returned no working-tree diff";

/// A small sample that one large category cannot fill alone: each of new, added, modified,
/// renamed and deleted gives one path per round before any gives its next. A path named twice
/// counts once, should a hand-built list reach here.
pub fn select(changes: &[WorkingTreeChange], limit: usize) -> Vec<WorkingTreeChange> {
    let mut seen = HashSet::new();
    let order = [
        Category::New,
        Category::Added,
        Category::Modified,
        Category::Renamed,
        Category::Deleted,
    ];
    let mut buckets: Vec<Vec<&WorkingTreeChange>> = vec![Vec::new(); order.len()];
    for change in changes {
        if seen.insert(change.file.as_str()) {
            let at = order
                .iter()
                .position(|c| *c == change.category)
                .expect("a category");
            buckets[at].push(change);
        }
    }
    let mut selected = Vec::new();
    for round in 0.. {
        let mut found = false;
        for bucket in &buckets {
            if selected.len() == limit {
                return selected;
            }
            if let Some(change) = bucket.get(round) {
                selected.push((*change).clone());
                found = true;
            }
        }
        if !found || selected.len() == limit {
            break;
        }
    }
    selected
}

/// Git needs both halves of a rename to detect it within a pathspec; other changes need one.
pub fn pathspecs(changes: &[WorkingTreeChange]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for change in changes {
        let from = (change.category == Category::Renamed).then_some(&change.from);
        for path in from.into_iter().chain([&change.file]) {
            if !path.is_empty() && seen.insert(path.clone()) {
                paths.push(path.clone());
            }
        }
    }
    paths
}

/// Without complete rename detection a preview would show a move as a deletion and a new file.
pub fn misleading(repo: &Repo) -> Option<String> {
    if repo.rename_detection_complete {
        return None;
    }
    Some(if repo.rename_detection_error.is_empty() {
        "Rename detection is incomplete, so this diff preview would be misleading".to_string()
    } else {
        repo.rename_detection_error.clone()
    })
}

pub fn read_failed(staged: bool, error: &str) -> String {
    let side = if staged { "staged" } else { "working-tree" };
    format!("Could not read {side} diff: {error}")
}

/// How a file is named in the preview: a move names where it came from.
pub fn file_title(changes: &[WorkingTreeChange], file: &str) -> String {
    match changes.iter().find(|change| change.file == file) {
        Some(change) if !change.from.is_empty() => format!("{} → {}", change.from, change.file),
        _ => file.to_string(),
    }
}

/// Said under the preview when it shows only some of the files.
pub fn footer(shown: usize, changed_files: i64) -> Option<String> {
    let total = shown as i64 + (changed_files - shown as i64).max(0);
    (total > shown as i64).then(|| {
        format!("Previewing {shown} of {total} files — open Details for the larger diff view")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(category: Category, file: &str, from: &str) -> WorkingTreeChange {
        WorkingTreeChange {
            category,
            file: file.into(),
            from: from.into(),
            ..WorkingTreeChange::default()
        }
    }

    #[test]
    fn every_category_is_sampled_before_any_twice() {
        let mut changes: Vec<_> = (0..10)
            .map(|n| change(Category::Modified, &format!("m{n}"), ""))
            .collect();
        changes.push(change(Category::Deleted, "d0", ""));
        changes.push(change(Category::New, "n0", ""));
        changes.push(change(Category::New, "n0", ""));
        changes.push(change(Category::Renamed, "r0", "old"));
        let files = |limit| -> Vec<String> {
            select(&changes, limit)
                .into_iter()
                .map(|c| c.file)
                .collect()
        };
        assert_eq!(files(8), ["n0", "m0", "r0", "d0", "m1", "m2", "m3", "m4"]);
        assert_eq!(files(2), ["n0", "m0"]);
        assert!(files(0).is_empty());
        assert_eq!(files(100).len(), 13);
    }

    #[test]
    fn a_rename_names_both_its_paths() {
        let changes = [
            change(Category::Renamed, "new.ts", "old.ts"),
            change(Category::Modified, "old.ts", ""),
            change(Category::Added, "a.ts", ""),
        ];
        assert_eq!(pathspecs(&changes), ["old.ts", "new.ts", "a.ts"]);
        assert_eq!(file_title(&changes, "new.ts"), "old.ts → new.ts");
        assert_eq!(file_title(&changes, "a.ts"), "a.ts");
        assert_eq!(file_title(&changes, "elsewhere"), "elsewhere");
    }

    #[test]
    fn the_footer_appears_only_when_files_are_left_out() {
        assert_eq!(footer(8, 8), None);
        assert_eq!(footer(3, 2), None);
        assert_eq!(
            footer(8, 20).as_deref(),
            Some("Previewing 8 of 20 files — open Details for the larger diff view")
        );
    }
}
