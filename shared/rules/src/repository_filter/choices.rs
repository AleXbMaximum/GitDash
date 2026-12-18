//! The ways to look at the list.

use gitdash_core::Repo;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    #[default]
    Owner,
    Path,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum SortOrder {
    #[default]
    Name,
    Recent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    #[default]
    List,
    Cards,
}

/// How tall a list row is. Cards have one height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Density {
    #[default]
    Standard,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum StatusFilter {
    Behind,
    Ahead,
    Dirty,
    Problem,
    OtherBranches,
    Stash,
    Diverged,
}

impl ViewMode {
    pub const ALL: [Self; 2] = [Self::Owner, Self::Path];

    pub fn title(self) -> &'static str {
        match self {
            Self::Owner => "Account",
            Self::Path => "Folder",
        }
    }
}

impl SortOrder {
    pub const ALL: [Self; 2] = [Self::Name, Self::Recent];

    pub fn title(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Recent => "Recent",
        }
    }
}

impl Layout {
    pub const ALL: [Self; 2] = [Self::List, Self::Cards];

    pub fn title(self) -> &'static str {
        match self {
            Self::List => "List",
            Self::Cards => "Cards",
        }
    }
}

impl StatusFilter {
    pub const ALL: [Self; 7] = [
        Self::Behind,
        Self::Ahead,
        Self::Dirty,
        Self::Problem,
        Self::OtherBranches,
        Self::Stash,
        Self::Diverged,
    ];

    pub fn primary(self) -> bool {
        matches!(
            self,
            Self::Behind | Self::Ahead | Self::Dirty | Self::Problem
        )
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Behind => "↓ Pull",
            Self::Ahead => "↑ Push",
            Self::Dirty => "Edits",
            Self::Problem => "Issues",
            Self::OtherBranches => "Other branches",
            Self::Stash => "Stashes",
            Self::Diverged => "Diverged",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Behind => "The current branch is behind its upstream, including diverged branches",
            Self::Ahead => "The current branch is ahead of its upstream, including diverged and read-only branches",
            Self::Dirty => "Staged, unstaged or untracked files in the working tree",
            Self::Problem => "Unavailable repositories, diverged branches, read-only pushes or operations that warned or failed",
            Self::OtherBranches => "Other local branches with unpushed work or no upstream, counted once per repository family",
            Self::Stash => "Repositories with at least one stash",
            Self::Diverged => "The current branch and its upstream both have unique commits",
        }
    }

    /// A plain click isolates one status, or clears it if it was already the only one.
    pub fn toggle(self, selected: &mut Vec<Self>, additive: bool) {
        if additive {
            if selected.contains(&self) {
                selected.retain(|&id| id != self);
            } else {
                selected.push(self);
            }
        } else if selected.as_slice() == [self] {
            selected.clear();
        } else {
            *selected = vec![self];
        }
    }
}

/// `text` as the user typed it, in any letter case.
pub fn matches_search(repo: &Repo, text: &str) -> bool {
    let text = text.to_lowercase();
    // The SSH alias is how the user spells this remote, and the one thing `remote` does not show.
    [&repo.rel, &repo.remote, &repo.ssh_alias, &repo.branch]
        .iter()
        .any(|field| field.to_lowercase().contains(&text))
}
