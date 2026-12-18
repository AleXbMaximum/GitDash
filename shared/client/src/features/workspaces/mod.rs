//! The user's own named parts of the list.

pub(crate) mod questions;
#[cfg(test)]
mod tests;

use crate::settings;
use crate::store::{Ctx, State};
use gitdash_rules::workspaces::{self, Workspace, WorkspaceRules};
use serde_json::{json, Value};

#[derive(Default)]
pub(crate) struct Workspaces {
    all: Vec<Workspace>,
    /// Empty for every repository.
    active: String,
    changed: bool,
}

/// One change to the rule of a workspace.
pub(crate) enum RuleChange {
    Owner(String),
    Folder(String),
    Contains(String),
}

impl Workspaces {
    pub(crate) fn all(&self) -> &[Workspace] {
        &self.all
    }

    pub(crate) fn active_id(&self) -> &str {
        &self.active
    }

    pub(crate) fn active(&self) -> Option<&Workspace> {
        self.get(&self.active)
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Workspace> {
        self.all.iter().find(|workspace| workspace.id == id)
    }

    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

pub(crate) fn restore(state: &mut State) {
    let raw: Value = state.settings.get("workspaces").unwrap_or_default();
    let all = workspaces::read(&raw);
    let active: String = state.settings.get("activeWorkspace").unwrap_or_default();
    // A workspace that is gone must not leave an empty list with no way out.
    let known = all.iter().any(|workspace| workspace.id == active);
    state.workspaces = Workspaces {
        all,
        active: if known { active } else { String::new() },
        changed: true,
    };
}

/// Show one workspace, or everything for an empty id.
pub(crate) fn show(ctx: &Ctx, id: String) {
    change(ctx, |workspaces| {
        if id.is_empty() || workspaces.get(&id).is_some() {
            workspaces.active = id;
        }
    });
}

/// Make a workspace and show it.
pub(crate) fn create(ctx: &Ctx, name: &str, rules: Option<WorkspaceRules>, members: Vec<String>) {
    let name = name.trim().to_string();
    if name.is_empty() {
        return;
    }
    let millis = ctx.ports().clock.wall_millis();
    change(ctx, |workspaces| {
        // Two made in the same millisecond still have to differ.
        let id = (millis..)
            .map(|number| format!("ws{number:x}"))
            .find(|id| workspaces.get(id).is_none())
            .unwrap_or_default();
        workspaces.active = id.clone();
        workspaces.all.push(Workspace {
            id,
            name,
            members: members.into_iter().collect(),
            rules: rules.filter(|rules| !rules.is_empty()),
        });
    });
}

pub(crate) fn rename(ctx: &Ctx, id: &str, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    edit(ctx, id, |workspace| workspace.name = name.to_string());
}

/// Put an account or a folder into the rule, or take it out again. Text replaces the text there.
pub(crate) fn change_rule(ctx: &Ctx, id: &str, rule: RuleChange) {
    edit(ctx, id, |workspace| {
        let mut rules = workspace.rules.take().unwrap_or_default();
        match rule {
            RuleChange::Owner(owner) => toggle(&mut rules.owners, owner),
            RuleChange::Folder(folder) => toggle(&mut rules.prefixes, folder),
            RuleChange::Contains(text) => rules.contains = text.trim().to_string(),
        }
        workspace.rules = (!rules.is_empty()).then_some(rules);
    });
}

pub(crate) fn delete(ctx: &Ctx, id: &str) {
    change(ctx, |workspaces| {
        workspaces.all.retain(|workspace| workspace.id != id);
        if workspaces.active == id {
            workspaces.active.clear();
        }
    });
}

/// Name repositories as members, or stop naming them. A rule can still cover one.
pub(crate) fn set_members(ctx: &Ctx, id: &str, paths: Vec<String>, on: bool) {
    edit(ctx, id, |workspace| {
        for path in paths {
            if on {
                workspace.members.insert(path);
            } else {
                workspace.members.remove(&path);
            }
        }
    });
}

fn edit(ctx: &Ctx, id: &str, edit: impl FnOnce(&mut Workspace)) {
    change(ctx, |workspaces| {
        let found = workspaces.all.iter_mut();
        if let Some(workspace) = found.into_iter().find(|workspace| workspace.id == id) {
            edit(workspace);
        }
    });
}

fn change(ctx: &Ctx, change: impl FnOnce(&mut Workspaces)) {
    let values = ctx.update(|state| {
        let workspaces = &mut state.workspaces;
        change(workspaces);
        workspaces.changed = true;
        [
            ("workspaces", json!(workspaces.all)),
            ("activeWorkspace", json!(workspaces.active)),
        ]
    });
    settings::save(ctx, values);
}

fn toggle(names: &mut Vec<String>, name: String) {
    match names.iter().position(|known| *known == name) {
        Some(at) => {
            names.remove(at);
        }
        None => names.push(name),
    }
}
