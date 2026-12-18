//! The bar of workspaces above the list. It is not drawn at all until there is one.

use super::{Workspace, WorkspaceRules};
use crate::repository::identity;
use crate::wording::repositories;
use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceBar {
    pub all_count: u32,
    pub all_help: String,
    pub chips: Vec<WorkspaceChip>,
    /// The heading over a chip's rules.
    pub rules_title: String,
    pub contains_help: String,
    pub add_help: String,
    /// Stands in for the list of folders where there is none to choose.
    pub no_folders: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceChip {
    pub id: String,
    pub name: String,
    pub count: u32,
    pub chosen: bool,
    pub dim: bool,
    pub help: String,
    pub menu_help: String,
    /// Why a repository its rule covers cannot be taken out by name.
    pub covered_help: String,
    pub accounts: Vec<RuleChoice>,
    pub folders: Vec<RuleChoice>,
    pub contains_label: String,
    /// The text can be dropped again.
    pub has_contains: bool,
    pub add_label: String,
    /// Selected repositories that are not in it yet.
    pub to_add: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RuleChoice {
    pub name: String,
    pub chosen: bool,
}

pub struct Input<'a> {
    pub workspaces: &'a [Workspace],
    /// The chosen workspace's id, or empty for every repository.
    pub active: &'a str,
    pub repos: &'a [&'a Repo],
    pub hidden: &'a HashSet<String>,
    pub show_hidden: bool,
    /// What a batch would act on now.
    pub actionable: &'a [&'a Repo],
}

impl WorkspaceBar {
    pub fn of(input: &Input) -> Option<Self> {
        if input.workspaces.is_empty() {
            return None;
        }
        let shown: Vec<&Repo> = input
            .repos
            .iter()
            .copied()
            .filter(|repo| input.show_hidden || !input.hidden.contains(&repo.path))
            .collect();
        let accounts: BTreeSet<String> = input.repos.iter().copied().map(identity::owner).collect();
        // What sits directly in a scan folder is under no folder a rule could name.
        let folders: BTreeSet<String> = input
            .repos
            .iter()
            .map(|repo| identity::top_folder(repo).to_string())
            .filter(|folder| folder != identity::ROOT_FOLDER)
            .collect();
        let chip = |workspace| WorkspaceChip::of(workspace, input, &shown, &accounts, &folders);
        Some(Self {
            all_count: shown.len() as u32,
            all_help: "Every repository under every folder you are looking in".to_string(),
            chips: input.workspaces.iter().map(chip).collect(),
            rules_title: "Everything matching — and whatever you clone next".to_string(),
            contains_help: "Matched against the path and the remote. Not the branch — a scope \
                            must not move under you"
                .to_string(),
            add_help: "Puts the ticked repositories this workspace does not already hold in by \
                       name. The ones a rule above already covers are left to that rule"
                .to_string(),
            no_folders: "Every repository sits directly in a scan folder".to_string(),
        })
    }
}

impl WorkspaceChip {
    fn of(
        workspace: &Workspace,
        input: &Input,
        shown: &[&Repo],
        accounts: &BTreeSet<String>,
        folders: &BTreeSet<String>,
    ) -> Self {
        let none = WorkspaceRules::default();
        let rules = workspace.rules.as_ref().unwrap_or(&none);
        let name = &workspace.name;
        let count = shown.iter().filter(|repo| workspace.holds(repo)).count();
        let chosen = workspace.id == input.active;
        let contains = rules.contains.trim();
        let to_add = missing(workspace, input.actionable).len();
        let choices = |names: &BTreeSet<String>, held: &[String]| -> Vec<RuleChoice> {
            let choice = |name: &String| RuleChoice {
                name: name.clone(),
                chosen: held.contains(name),
            };
            names.iter().map(choice).collect()
        };
        Self {
            id: workspace.id.clone(),
            name: name.clone(),
            count: count as u32,
            chosen,
            // Not while it is the one being looked at: its emptiness is then what there is to see.
            dim: count == 0 && !chosen,
            help: help(workspace, count, input.repos, shown),
            menu_help: format!("Rename {name}, give it a rule, or delete it"),
            covered_help: format!("{name}'s rule already covers this repository"),
            accounts: choices(accounts, &rules.owners),
            folders: choices(folders, &rules.prefixes),
            contains_label: match contains {
                "" => "Names containing…".to_string(),
                text => format!("Names containing \"{text}\"…"),
            },
            has_contains: !contains.is_empty(),
            add_label: format!("Add the {to_add} selected"),
            to_add: to_add as u32,
        }
    }
}

/// Repositories a batch would act on that the workspace does not hold yet.
pub fn missing<'a>(workspace: &Workspace, actionable: &[&'a Repo]) -> Vec<&'a Repo> {
    let mut missing = actionable.to_vec();
    missing.retain(|repo| !workspace.holds(repo));
    missing
}

/// How big a workspace is and what decides that, which nothing else on the screen says.
fn help(workspace: &Workspace, count: usize, repos: &[&Repo], shown: &[&Repo]) -> String {
    let name = &workspace.name;
    let held = repositories(count as i64);
    let Some(rules) = &workspace.rules else {
        if count > 0 {
            return format!("{name} — {held}, each put in by name");
        }
        return match contents(workspace, repos).len() {
            0 => format!("{name} — nothing in it yet"),
            all => format!("{name} — {}, all of them hidden", repositories(all as i64)),
        };
    };
    let mut parts = Vec::new();
    if !rules.owners.is_empty() {
        parts.push(format!("in {}", rules.owners.join(" or ")));
    }
    if !rules.prefixes.is_empty() {
        parts.push(format!("under {}", rules.prefixes.join(" or ")));
    }
    if !rules.contains.trim().is_empty() {
        parts.push(format!("with \"{}\" in the name", rules.contains.trim()));
    }
    // Counted from the repositories that are here. `members` also remembers ones that are gone.
    let named = shown
        .iter()
        .filter(|repo| workspace.members.contains(&repo.path) && !workspace.describes(repo))
        .count();
    let added = match named {
        0 => String::new(),
        named => format!(", plus {named} put in by name"),
    };
    format!("{name} — {held}: everything {}{added}", parts.join(", "))
}

/// Everything in the workspace, hidden repositories included.
pub fn contents<'a>(workspace: &Workspace, repos: &[&'a Repo]) -> Vec<&'a Repo> {
    let mut contents = repos.to_vec();
    contents.retain(|repo| workspace.holds(repo));
    contents
}
