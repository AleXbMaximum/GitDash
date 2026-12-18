//! The list as it is drawn: which repositories stand under which heading, and how.

use super::listing::{Group, GroupKind, Listing};
use crate::credentials::{may_need_sign_in, CredentialAccount, GroupSignIn};
use crate::repository::{identity, state};
use crate::workspaces::Workspace;
use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    pub id: String,
    pub kind: GroupKind,
    pub title: String,
    /// The account whose sign-in this group depends on.
    pub account: Option<String>,
    /// The colour of an account's heading, from `identity::palette` of its title.
    pub palette: u32,
    /// What the heading offers about that sign-in.
    pub sign_in: Option<GroupSignIn>,
    /// What a menu and a screen reader call it.
    pub scope: String,
    pub selection: GroupSelection,
    pub select_label: String,
    pub new_workspace_label: String,
    /// The repositories under it, in order. What is drawn for each is its [`Place`] and its row.
    pub paths: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum GroupSelection {
    /// No repository here can be part of a batch.
    Unavailable,
    None,
    Some,
    All,
}

/// One repository's place in the list. What its row says is `repository_catalog::row::Row`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub path: String,
    pub selected: bool,
    /// Why this pinned row is visible but outside the current batch.
    pub outside_status_help: Option<String>,
    pub pinned: bool,
    pub pin_help: String,
    pub hidden: bool,
    /// A work tree, drawn under its main repository.
    pub child: bool,
    /// This row shows what is true of its whole family.
    pub leads: bool,
    /// The heading does not name this repository's account already.
    pub shows_account: bool,
    /// The workspaces that hold it, by id.
    pub workspaces: Vec<String>,
    /// Those of them whose rule covers it, so that it cannot be taken out by name.
    pub covered: Vec<String>,
}

/// What the user did to single rows.
#[derive(Clone, Copy)]
pub struct Marks<'a> {
    pub selected: &'a HashSet<String>,
    pub pinned: &'a HashSet<String>,
    pub hidden: &'a HashSet<String>,
    pub workspaces: &'a [Workspace],
}

impl GroupView {
    pub fn all_of(
        listing: &Listing,
        selected: &HashSet<String>,
        accounts: &[CredentialAccount],
    ) -> Vec<Self> {
        let view = |group: &Group| Self::of(group, listing, selected, accounts);
        listing.groups.iter().map(view).collect()
    }

    fn of(
        group: &Group,
        listing: &Listing,
        selected: &HashSet<String>,
        accounts: &[CredentialAccount],
    ) -> Self {
        let title = &group.title;
        let scope = match (group.kind, &group.account) {
            (GroupKind::Pinned, _) => "Pinned repositories".to_string(),
            (GroupKind::Folder, _) => format!("{title} folder"),
            (GroupKind::Owner, Some(account)) => format!("{account} account"),
            // "(no remote)" is a group, but nobody's account.
            (GroupKind::Owner, None) => format!("{title} group"),
        };
        let account = group.account.as_ref();
        let signs_in = account.filter(|_| group.repos.iter().any(|repo| may_need_sign_in(repo)));
        Self {
            id: group.id.clone(),
            kind: group.kind,
            title: title.clone(),
            account: group.account.clone(),
            palette: identity::palette(title),
            sign_in: signs_in.map(|account| GroupSignIn::of(account, title, accounts)),
            selection: GroupSelection::of(&group.repos, listing, selected),
            select_label: format!("Include {scope} in batch operations"),
            new_workspace_label: format!("New workspace from {scope}…"),
            scope,
            paths: group.repos.iter().map(|repo| repo.path.clone()).collect(),
        }
    }
}

impl Place {
    /// One for every repository in the list, in the order they are drawn.
    pub fn all_of(listing: &Listing, marks: Marks) -> Vec<Self> {
        let mut places = Vec::new();
        for group in &listing.groups {
            let here = group.repos.iter();
            places.extend(here.map(|repo| Self::of(repo, group, listing, marks)));
        }
        places
    }

    fn of(repo: &Repo, group: &Group, listing: &Listing, marks: Marks) -> Self {
        let pinned = marks.pinned.contains(&repo.path);
        let extra = listing.extra_pins.contains(repo.path.as_str());
        Self {
            path: repo.path.clone(),
            selected: !extra && marks.selected.contains(&repo.path),
            outside_status_help: extra.then(|| {
                "Pinned outside the current status filters. Clear the filters to include this repository in a batch.".to_string()
            }),
            pinned,
            pin_help: if pinned {
                format!("Unpin {}", repo.rel)
            } else {
                format!("Pin {} to top", repo.rel)
            },
            hidden: marks.hidden.contains(&repo.path),
            child: listing.children.contains(repo.path.as_str()),
            leads: listing.leads.contains(repo.path.as_str()),
            shows_account: group.kind == GroupKind::Pinned || group.title != identity::owner(repo),
            workspaces: ids(marks.workspaces, |workspace| workspace.holds(repo)),
            covered: ids(marks.workspaces, |workspace| workspace.describes(repo)),
        }
    }
}

impl GroupSelection {
    fn of(repos: &[&Repo], listing: &Listing, selected: &HashSet<String>) -> Self {
        let mut can_select = repos
            .iter()
            .filter(|repo| {
                state::can_update(repo) && !listing.extra_pins.contains(repo.path.as_str())
            })
            .peekable();
        if can_select.peek().is_none() {
            return Self::Unavailable;
        }
        let (selected, left): (Vec<&Repo>, Vec<&Repo>) =
            can_select.partition(|repo| selected.contains(&repo.path));
        match (selected.is_empty(), left.is_empty()) {
            (true, _) => Self::None,
            (false, true) => Self::All,
            (false, false) => Self::Some,
        }
    }
}

fn ids(workspaces: &[Workspace], test: impl Fn(&Workspace) -> bool) -> Vec<String> {
    let matching = workspaces.iter().filter(|workspace| test(workspace));
    matching.map(|workspace| workspace.id.clone()).collect()
}
