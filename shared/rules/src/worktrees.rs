//! Work trees: what each one says about itself, and the questions asked before adding or removing
//! one.
//!
//! The pane is the only view in GitDash that sees a work tree the scan cannot: a work tree is most
//! often kept in a sibling directory precisely so that it does not sit inside the repository
//! folder. It is listed, never adopted; the row offers to add its folder instead.

use crate::dialog::{Choice, Confirmation, Field, Prompt, PromptAction};
use crate::repository::scan_folder;
use gitdash_core::Worktree;
use serde::Serialize;
use specta::Type;

/// One work tree as the pane draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRow {
    pub path: String,
    /// The branch, or `detached`.
    pub branch: String,
    /// The original checkout. Every other tree is linked to it.
    pub main: bool,
    /// The repository open in Details.
    pub here: bool,
    /// Why it is locked, when it is.
    pub locked_hint: Option<String>,
    /// Why git calls the registration stale, when it does.
    pub stale_hint: Option<String>,
    /// `None` for the original checkout: removing it would delete the repository itself.
    pub remove_hint: Option<String>,
    /// The folder to add to the scan, for a tree outside every scanned folder.
    pub outside_folder: Option<String>,
}

/// What the pane says around its rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WorktreeWords {
    /// Only once there is something to clear: a Prune reading "0" invites the press that teaches
    /// you it does nothing.
    pub prune: Option<String>,
    pub prune_hint: String,
    pub add_hint: String,
    pub unreadable: String,
    pub listing: String,
    pub alone: String,
    pub alone_hint: String,
    pub main_hint: String,
    pub add_folder_hint: String,
}

pub const NO_LIST: &str = "The engine returned no work-tree list.";

pub fn row(tree: &Worktree, here: &str, folders: &[String]) -> WorktreeRow {
    let outside = !scan_folder::is_inside(&tree.path, folders);
    WorktreeRow {
        path: tree.path.clone(),
        branch: if tree.branch.is_empty() {
            "detached".to_string()
        } else {
            tree.branch.clone()
        },
        main: tree.main,
        here: tree.path == here,
        locked_hint: tree.locked.then(|| {
            if tree.locked_reason.is_empty() {
                "Locked — removal and pruning both refuse while it holds".to_string()
            } else {
                format!("Locked: {}", tree.locked_reason)
            }
        }),
        stale_hint: tree.prunable.then(|| {
            if tree.prunable_reason.is_empty() {
                "The directory this registration points at is gone".to_string()
            } else {
                tree.prunable_reason.clone()
            }
        }),
        remove_hint: (!tree.main).then(|| {
            if tree.locked {
                "Locked — unlock it in a terminal first"
            } else {
                "Remove this directory and its registration. The branch and its commits stay"
            }
            .to_string()
        }),
        outside_folder: (outside && !tree.prunable).then(|| parent(&tree.path).to_string()),
    }
}

pub fn words(trees: &[Worktree]) -> WorktreeWords {
    let stale = trees.iter().filter(|tree| tree.prunable).count();
    WorktreeWords {
        prune: (stale > 0).then(|| format!("Clear {stale} stale")),
        prune_hint: format!(
            "{stale} registration(s) point at a directory that is gone. Clearing them removes no files"
        ),
        add_hint: "Check this repository out a second time, in another directory, on another branch"
            .to_string(),
        unreadable: "Couldn't list the work trees".to_string(),
        listing: "Listing work trees…".to_string(),
        alone: "One work tree".to_string(),
        alone_hint: "Only the checkout you are looking at. Add one to work on a second branch without stashing this one."
            .to_string(),
        main_hint: "Every other tree is linked to this one, and the work-tree count leaves it out"
            .to_string(),
        add_folder_hint: "It sits outside every scan folder, so the list does not show it. Add its folder and it joins the fleet"
            .to_string(),
    }
}

/// Path, branch and start point stay three fields, so spaces and a start other than HEAD reach
/// git exactly.
pub fn add(repo_path: &str) -> Prompt {
    let field = |label: &str, placeholder: String, required: bool| Field {
        label: Some(label.to_string()),
        placeholder,
        initial: String::new(),
        required,
    };
    Prompt {
        title: "Add a work tree".to_string(),
        message: "A second checkout of this repository, in its own directory, on its own branch. \
            A branch that does not exist yet is created; git refuses one another work tree already \
            has checked out. Leave the branch empty and git names one after the directory. A new \
            branch starts at the commit named below, or at HEAD when that is empty — the engine \
            refuses the start point for a branch that already exists, since it already has one."
            .to_string(),
        fields: vec![
            // Beside the repository rather than inside it: a work tree nested in its own
            // repository shows up as an untracked directory in every status the parent runs.
            field(
                "Directory for the new work tree",
                format!("{repo_path}-wt"),
                true,
            ),
            field(
                "Branch to check out",
                "Branch, e.g. release".to_string(),
                false,
            ),
            field(
                "Where a newly created branch starts",
                "If the branch is new, start it at… (optional — a tag, branch or commit)"
                    .to_string(),
                false,
            ),
        ],
        actions: vec![PromptAction {
            label: "Add work tree".to_string(),
            hint: None,
            disabled: false,
        }],
    }
}

/// The second action removes it even with uncommitted work in it.
pub fn remove(tree: &Worktree) -> Confirmation {
    let branch = if tree.branch.is_empty() {
        "it has checked out"
    } else {
        &tree.branch
    };
    let choice = |label: &str, danger: bool| Choice {
        label: label.to_string(),
        danger,
    };
    Confirmation {
        title: format!("Remove the work tree at {}?", leaf(&tree.path)),
        message: format!(
            "This removes the directory {} and its registration. The branch {branch} is left \
             exactly as it is, and so is every commit on it.\n\n\
             Git refuses while the tree holds uncommitted changes or New files. Removing anyway \
             discards that work, and it is on no branch to get back.",
            tree.path
        ),
        actions: vec![
            choice("Remove it", false),
            choice("Remove and discard the work", true),
        ],
        no_default: false,
        dismiss: "Cancel".to_string(),
    }
}

pub const FORCE: u32 = 1;

fn leaf(path: &str) -> &str {
    path.split(['/', '\\'])
        .rfind(|part| !part.is_empty())
        .unwrap_or(path)
}

fn parent(path: &str) -> &str {
    let trimmed = path.strip_suffix(['/', '\\']).unwrap_or(path);
    match trimmed.rfind(['/', '\\']) {
        Some(0) | None => path,
        Some(at) => &trimmed[..at],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(path: &str) -> Worktree {
        Worktree {
            path: path.to_string(),
            ..Worktree::default()
        }
    }

    #[test]
    fn a_row_says_where_it_is_and_what_may_be_done_to_it() {
        struct Case {
            tree: Worktree,
            outside: Option<&'static str>,
            removable: bool,
            branch: &'static str,
        }
        let folders = ["/code".to_string()];
        let cases = [
            Case {
                tree: Worktree {
                    main: true,
                    branch: "main".to_string(),
                    ..tree("/code/a")
                },
                outside: None,
                removable: false,
                branch: "main",
            },
            Case {
                tree: tree("/elsewhere/a-wt"),
                outside: Some("/elsewhere"),
                removable: true,
                branch: "detached",
            },
            Case {
                tree: Worktree {
                    prunable: true,
                    ..tree("/elsewhere/gone")
                },
                outside: None,
                removable: true,
                branch: "detached",
            },
            Case {
                tree: tree("D:\\trees\\b\\"),
                outside: Some("D:\\trees"),
                removable: true,
                branch: "detached",
            },
        ];
        for case in cases {
            let row = row(&case.tree, "/code/a", &folders);
            let label = &case.tree.path;
            assert_eq!(row.outside_folder.as_deref(), case.outside, "{label}");
            assert_eq!(row.remove_hint.is_some(), case.removable, "{label}");
            assert_eq!(row.branch, case.branch, "{label}");
        }
        assert!(row(&tree("/code/a"), "/code/a", &folders).here);
    }

    #[test]
    fn prune_is_offered_only_for_stale_registrations() {
        let stale = Worktree {
            prunable: true,
            ..tree("/x")
        };
        assert_eq!(words(&[tree("/a")]).prune, None);
        assert_eq!(
            words(&[stale, tree("/a")]).prune.as_deref(),
            Some("Clear 1 stale")
        );
        assert_eq!(
            remove(&tree("/x/y-wt/")).title,
            "Remove the work tree at y-wt?"
        );
    }
}
