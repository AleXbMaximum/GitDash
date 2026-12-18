//! Exporting the repository list, restoring from one, and cloning one repository.

use crate::features::repository_transfer;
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
pub enum TransferIntent {
    /// A missing generation explicitly requests the whole catalog.
    ExportList {
        target: String,
        workspace_generation: Option<u32>,
    },
    /// Shows what restoring this list would do, and asks.
    PreviewRestore { source: String },
    /// Asks for the address.
    AskClone,
}

impl TransferIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::ExportList {
                target,
                workspace_generation,
            } => {
                let paths = match workspace_generation {
                    None => None,
                    Some(version) => {
                        let Some(paths) = ctx.read(|s| s.workspace_export(version)) else {
                            repository_transfer::stale_export(ctx);
                            return;
                        };
                        Some(paths)
                    }
                };
                ctx.spawn(repository_transfer::export(ctx.clone(), target, paths));
            }
            Self::PreviewRestore { source } => {
                ctx.spawn(repository_transfer::preview_restore(ctx.clone(), source));
            }
            Self::AskClone => repository_transfer::ask_clone(ctx),
        }
    }
}
