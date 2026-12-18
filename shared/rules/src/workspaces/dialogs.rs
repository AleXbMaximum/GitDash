//! The questions about a workspace.

use super::{Workspace, WorkspaceRules};
use crate::dialog::{Confirmation, Prompt};
use crate::wording::repositories;

const EXAMPLE: &str = "Client A";

/// A group of the list that a workspace can be made from.
#[derive(Clone, Debug)]
pub struct Source {
    pub title: String,
    /// What describes the group for good. Without it the repositories go in one by one.
    pub rules: Option<WorkspaceRules>,
    /// How many repositories the workspace would hold now.
    pub count: i64,
}

pub fn create(source: Option<&Source>) -> Prompt {
    let (title, message) = match source {
        Some(source) => (
            format!("New workspace from {}?", source.title),
            made_from(source),
        ),
        None => (
            "New workspace".to_string(),
            "A workspace is a named set of repositories. Everything below the bar — the filters, \
             their counts, and every button at the bottom — narrows to it.\n\nIt starts empty. \
             Fill it from a repository's right-click menu, from the selection, or by giving it a \
             rule from its own ⋯ menu."
                .to_string(),
        ),
    };
    let initial = source
        .map(|source| source.title.as_str())
        .unwrap_or_default();
    Prompt::one(title, message, EXAMPLE, "Create", initial)
}

fn made_from(source: &Source) -> String {
    let title = &source.title;
    let held = repositories(source.count);
    let Some(rules) = &source.rules else {
        return format!(
            "The {held} in {title} go in by name.\n\nThis group is a set of individual choices \
             rather than a description of anything, so the workspace records what is in it now. \
             Repositories cloned later do not join on their own — you can add them, or give the \
             workspace a rule from its ⋯ menu."
        );
    };
    let how = if rules.owners.is_empty() {
        format!("every repository under {title}/")
    } else {
        format!("every repository of {title}")
    };
    format!(
        "The workspace holds {how} — {held} today, and whatever you clone there later.\n\nIt is a \
         rule, not a list, so nothing has to be kept up by hand."
    )
}

pub fn rename(workspace: &Workspace) -> Prompt {
    Prompt::one(
        format!("Rename {}?", workspace.name),
        "Only the label changes. What the workspace holds is kept against an identifier, so \
         nothing moves."
            .to_string(),
        EXAMPLE,
        "Rename",
        &workspace.name,
    )
}

pub fn containing(workspace: &Workspace) -> Prompt {
    let rules = workspace.rules.as_ref();
    Prompt::one(
        format!("Names containing — {}", workspace.name),
        "Every repository whose path or remote contains this text joins the workspace, \
                  and goes on joining as you clone more. Plain text, not a pattern — `*` and `?` \
                  match themselves.\n\nThe branch is deliberately not matched, though the search \
                  box does match it: a scope has to hold still between reading the list and \
                  pressing a button.\n\nTo drop the rule again, use “Match any name” in the \
                  workspace's ⋯ menu."
            .to_string(),
        "quant",
        "Set rule",
        rules
            .map(|rules| rules.contains.as_str())
            .unwrap_or_default(),
    )
}

/// `count` includes hidden repositories.
pub fn delete(workspace: &Workspace, count: usize) -> Confirmation {
    Confirmation::one(
        format!("Delete {}?", workspace.name),
        format!(
            "The workspace goes; the {} in it are left exactly as they are.\n\nA workspace is a \
             way of looking at the list, not a thing on disk — nothing is moved, deleted or \
             unticked.",
            repositories(count as i64)
        ),
        "Delete",
        true,
    )
}
