//! What GitDash asks about a workspace.

use super::RuleChange;
use crate::api::window::DialogKind;
use crate::dialogs::{self, Dialog};
use crate::store::{Ctx, State};
use gitdash_rules::workspaces::{bar, dialogs as words, Workspace};

/// From a group, the workspace gets the rule that describes it, or else its repositories by name.
pub(crate) fn create(ctx: &Ctx, group: Option<&str>) {
    dialogs::ask(ctx, |state| {
        let mut rules = None;
        let mut members = Vec::new();
        let source = match group {
            Some(id) => {
                let group = state.group(id)?;
                rules = group.kind.rules(&group.title);
                let count = match &rules {
                    Some(rules) => state.shown().filter(|repo| rules.describe(repo)).count(),
                    None => {
                        members = group.paths.clone();
                        members.len()
                    }
                };
                Some(words::Source {
                    title: group.title.clone(),
                    rules: rules.clone(),
                    count: count as i64,
                })
            }
            None => None,
        };
        let prompt = words::create(source.as_ref());
        let create = |ctx: &Ctx, names: Vec<String>, _| {
            super::create(ctx, &names[0], rules, members);
        };
        Some(Dialog::prompt(DialogKind::NewWorkspace, prompt, create))
    });
}

pub(crate) fn rename(ctx: &Ctx, id: &str) {
    about(ctx, id, |workspace, id, _| {
        let prompt = words::rename(workspace);
        Dialog::prompt(DialogKind::RenameWorkspace, prompt, move |ctx, names, _| {
            super::rename(ctx, &id, &names[0]);
        })
    });
}

pub(crate) fn containing(ctx: &Ctx, id: &str) {
    about(ctx, id, |workspace, id, _| {
        let prompt = words::containing(workspace);
        Dialog::prompt(
            DialogKind::WorkspaceContains,
            prompt,
            move |ctx, texts, _| {
                let text = texts.into_iter().next().unwrap_or_default();
                super::change_rule(ctx, &id, RuleChange::Contains(text));
            },
        )
    });
}

pub(crate) fn delete(ctx: &Ctx, id: &str) {
    about(ctx, id, |workspace, id, state| {
        let repos: Vec<_> = state.catalog.repos().iter().map(AsRef::as_ref).collect();
        let confirmation = words::delete(workspace, bar::contents(workspace, &repos).len());
        Dialog::confirm(DialogKind::DeleteWorkspace, confirmation, move |ctx| {
            super::delete(ctx, &id);
        })
    });
}

fn about(ctx: &Ctx, id: &str, question: impl FnOnce(&Workspace, String, &State) -> Dialog) {
    dialogs::ask(ctx, |state| {
        let workspace = state.workspaces.get(id)?;
        Some(question(workspace, id.to_string(), state))
    });
}
