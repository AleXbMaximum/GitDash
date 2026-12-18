//! The two lines a row spends on its uncommitted changes, and the list of files behind them.
//!
//! Staging is not a category: a half-staged file is one file with two sides, not two files.

use crate::wording::{added, counted, removed};
use gitdash_core::{Repo, WorkingTreeChange, WorkingTreeChangeCategory as Category};
use serde::Serialize;
use specta::Type;
use specta_typescript::Number;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangeSummary {
    /// Only the categories that have files. `files_help` names all five.
    pub categories: Vec<CategoryCount>,
    pub files_help: String,
    /// Moves could not all be recognized, so the counts are less certain.
    pub renames_incomplete: bool,
    /// Absent when no line was added, or when `lines_unknown`.
    pub added: Option<String>,
    pub removed: Option<String>,
    pub lines_unknown: bool,
    pub lines_help: String,
    pub card: ChangeCard,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CategoryCount {
    pub category: ChangeCategory,
    /// `N2`
    pub text: String,
}

/// The engine's categories under the interface's own type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ChangeCategory {
    New,
    Added,
    Modified,
    Renamed,
    Deleted,
}

/// The files behind the counts. A scan names at most 50 of each category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangeCard {
    #[specta(type = Number)]
    pub count: i64,
    pub groups: Vec<ChangeGroup>,
    pub warning: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangeGroup {
    pub category: ChangeCategory,
    pub title: String,
    #[specta(type = Number)]
    pub total: i64,
    pub files: Vec<ChangedFile>,
    /// What stands for the files that are not listed.
    pub more: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub letter: String,
    /// `old → new` for a move.
    pub path: String,
    pub label: String,
}

impl ChangeCategory {
    const ALL: [Self; 5] = [
        Self::New,
        Self::Added,
        Self::Modified,
        Self::Renamed,
        Self::Deleted,
    ];

    fn of(category: Category) -> Self {
        match category {
            Category::New => Self::New,
            Category::Added => Self::Added,
            Category::Modified => Self::Modified,
            Category::Renamed => Self::Renamed,
            Category::Deleted => Self::Deleted,
        }
    }

    pub fn letter(self) -> &'static str {
        match self {
            Self::New => "N",
            Self::Added => "A",
            Self::Modified => "M",
            Self::Renamed => "R",
            Self::Deleted => "D",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Added => "Added",
            Self::Modified => "Modified",
            Self::Renamed => "Renamed",
            Self::Deleted => "Deleted",
        }
    }

    fn count(self, repo: &Repo) -> i64 {
        match self {
            Self::New => repo.new_files,
            Self::Added => repo.added_files,
            Self::Modified => repo.modified_files,
            Self::Renamed => repo.renamed_files,
            Self::Deleted => repo.deleted_files,
        }
    }
}

impl ChangeSummary {
    /// Nothing at all for a clean repository.
    pub fn of(repo: &Repo) -> Option<Self> {
        if repo.changed_files == 0 {
            return None;
        }
        let with_files = ChangeCategory::ALL
            .into_iter()
            .filter(|category| category.count(repo) > 0);
        let lines = |count: i64, text: fn(i64) -> String| {
            (repo.diff_stats_known && count > 0).then(|| text(count))
        };
        Some(Self {
            categories: with_files
                .map(|category| CategoryCount {
                    category,
                    text: format!("{}{}", category.letter(), category.count(repo)),
                })
                .collect(),
            files_help: files_help(repo),
            renames_incomplete: !repo.rename_detection_complete,
            added: lines(repo.insertions, added),
            removed: lines(repo.deletions, removed),
            lines_unknown: !repo.diff_stats_known,
            lines_help: lines_help(repo),
            card: ChangeCard::of(repo),
        })
    }
}

/// Both lines in one sentence, empty for a clean repository.
pub fn sentence(repo: &Repo) -> String {
    if repo.changed_files == 0 {
        return String::new();
    }
    let files = files_help(repo);
    if repo.diff_stats_known {
        return format!("{files}; {}", lines_help(repo));
    }
    let reason = because(&repo.diff_stats_error);
    format!(
        "{files}; text line counts across staged changes, unstaged changes, and New file content \
         unavailable{reason}"
    )
}

fn files_help(repo: &Repo) -> String {
    let counts = format!(
        "{}: {} New, {} added, {} modified, {} renamed, {} deleted",
        counted(repo.changed_files, "unique changed file"),
        repo.new_files,
        repo.added_files,
        repo.modified_files,
        repo.renamed_files,
        repo.deleted_files
    );
    match repo.rename_detection_error.as_str() {
        _ if repo.rename_detection_complete => counts,
        "" => format!("{counts}; rename detection is incomplete"),
        reason => format!("{counts}; {reason}"),
    }
}

fn lines_help(repo: &Repo) -> String {
    if !repo.diff_stats_known {
        let reason = because(&repo.diff_stats_error);
        return format!("Text line counts unavailable{reason}");
    }
    format!(
        "{} added, {} removed across staged changes, unstaged changes, and New file content",
        counted(repo.insertions, "text line"),
        repo.deletions
    )
}

fn because(reason: &str) -> String {
    match reason {
        "" => String::new(),
        reason => format!(": {reason}"),
    }
}

impl ChangeCard {
    fn of(repo: &Repo) -> Self {
        let groups = ChangeCategory::ALL
            .into_iter()
            .filter(|category| category.count(repo) > 0)
            .map(|category| ChangeGroup::of(category, repo))
            .collect();
        let reason = match repo.rename_detection_error.as_str() {
            "" => "Rename detection is incomplete",
            reason => reason,
        };
        let unresolved =
            format!("{reason}. Added and deleted totals may include unresolved moves.");
        let separate = "Git reports New files and unstaged deletions separately; rename identity \
                        can be detected after staging.";
        Self {
            count: repo.changed_files,
            groups,
            warning: (!repo.rename_detection_complete).then_some(unresolved),
            note: (repo.new_files > 0 && repo.deleted_files > 0).then(|| separate.to_string()),
        }
    }
}

impl ChangeGroup {
    fn of(category: ChangeCategory, repo: &Repo) -> Self {
        let total = category.count(repo);
        let files: Vec<ChangedFile> = repo
            .working_tree_changes
            .iter()
            .filter(|change| ChangeCategory::of(change.category) == category)
            .map(|change| ChangedFile::of(category, change))
            .collect();
        let hidden = total - files.len() as i64;
        let name = category.title().to_lowercase();
        Self {
            category,
            title: category.title().to_string(),
            total,
            files,
            more: (hidden > 0)
                .then(|| format!("{hidden} more {name} files — open Details to browse all files")),
        }
    }
}

impl ChangedFile {
    fn of(category: ChangeCategory, change: &WorkingTreeChange) -> Self {
        let label = match side(category, change) {
            "" => category.title().to_string(),
            side => format!("{} · {side}", category.title()),
        };
        Self {
            letter: category.letter().to_string(),
            path: moved(&change.from, &change.file),
            label,
        }
    }
}

/// A file's path, and where it came from when it was moved.
pub fn moved(from: &str, file: &str) -> String {
    match from {
        "" => file.to_string(),
        from => format!("{from} → {file}"),
    }
}

/// The editor would not open a file of the change list.
pub fn editor_failed(file: &str, error: &str) -> String {
    format!("Open {file} in editor failed: {error}")
}

fn side(category: ChangeCategory, change: &WorkingTreeChange) -> &'static str {
    match (change.staged, change.unstaged) {
        _ if category == ChangeCategory::New => "",
        _ if change.conflicted => "conflict",
        (true, true) => "staged + working tree",
        (true, false) => "staged",
        (false, _) => "working tree",
    }
}
