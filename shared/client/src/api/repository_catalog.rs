//! The repositories, and the folders they are found in.

use crate::features::repository_catalog::{checkout, local_changes, scan};
use crate::store::Ctx;
use gitdash_rules::repository_catalog::folders::FolderScope;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Where GitDash looks for repositories, and how looking went.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CatalogView {
    pub scope: FolderScope,
    pub folders: Vec<String>,
    /// Changes other programs make are noticed as they happen.
    pub watching: bool,
    pub scanning: bool,
    /// A scan has finished since the app started.
    pub scanned: bool,
    /// How many repositories were found, hidden or not.
    pub found: u32,
    pub error: Option<String>,
    /// What the engine said about the last scan, such as folders it did not look inside.
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CatalogIntent {
    /// Look through every folder again.
    Rescan,
    AddFolders {
        paths: Vec<String>,
    },
    AddFolder {
        path: String,
    },
    RemoveFolder {
        path: String,
    },
    WatchLocalChanges {
        on: bool,
    },
    Checkout {
        path: String,
        branch: String,
    },
}

impl CatalogIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        match self {
            Self::Rescan => ctx.spawn(scan::rescan_all(here)),
            Self::AddFolder { path } => scan::add_folders(ctx, vec![path]),
            Self::AddFolders { paths } => scan::add_folders(ctx, paths),
            Self::RemoveFolder { path } => scan::remove_folder(ctx, &path),
            Self::WatchLocalChanges { on } => local_changes::set_on(ctx, on),
            Self::Checkout { path, branch } => ctx.spawn(checkout::checkout(here, path, branch)),
        }
    }
}
