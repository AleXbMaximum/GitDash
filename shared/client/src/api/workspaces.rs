//! Named sets of repositories.

use crate::features::workspaces::{self, questions, RuleChange};
use crate::store::Ctx;
use serde::Deserialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkspacesIntent {
    /// An empty id is every repository.
    ShowWorkspace {
        id: String,
    },
    /// Asks for a name. From a group, the workspace holds what the group does.
    NewWorkspace {
        group: Option<String>,
    },
    /// Asks for the name.
    RenameWorkspace {
        id: String,
    },
    /// Asks for the text.
    SetWorkspaceContains {
        id: String,
    },
    ForgetWorkspaceContains {
        id: String,
    },
    /// Asks first.
    DeleteWorkspace {
        id: String,
    },
    ToggleWorkspaceOwner {
        id: String,
        owner: String,
    },
    ToggleWorkspaceFolder {
        id: String,
        folder: String,
    },
    AddSelectedToWorkspace {
        id: String,
    },
    SetWorkspaceMember {
        id: String,
        path: String,
        on: bool,
    },
}

impl WorkspacesIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::ShowWorkspace { id } => workspaces::show(ctx, id),
            Self::NewWorkspace { group } => questions::create(ctx, group.as_deref()),
            Self::RenameWorkspace { id } => questions::rename(ctx, &id),
            Self::SetWorkspaceContains { id } => questions::containing(ctx, &id),
            Self::ForgetWorkspaceContains { id } => {
                workspaces::change_rule(ctx, &id, RuleChange::Contains(String::new()));
            }
            Self::DeleteWorkspace { id } => questions::delete(ctx, &id),
            Self::ToggleWorkspaceOwner { id, owner } => {
                workspaces::change_rule(ctx, &id, RuleChange::Owner(owner));
            }
            Self::ToggleWorkspaceFolder { id, folder } => {
                workspaces::change_rule(ctx, &id, RuleChange::Folder(folder));
            }
            Self::AddSelectedToWorkspace { id } => {
                let paths = ctx.read(|state| state.selected_outside(&id));
                workspaces::set_members(ctx, &id, paths, true);
            }
            Self::SetWorkspaceMember { id, path, on } => {
                workspaces::set_members(ctx, &id, vec![path], on);
            }
        }
    }
}
