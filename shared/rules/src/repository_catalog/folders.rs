//! The folders GitDash looks in, as the header and its menu name them.

use crate::commands::WindowCommand;
use crate::platform::DesktopPlatform;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FolderScope {
    pub title: String,
    /// Every folder in full, one a line.
    pub help: String,
    pub folders: Vec<Folder>,
    pub rescan_help: String,
    pub watch_title: String,
    pub watch_help: String,
    /// The folders menu's own hover.
    pub menu_help: String,
    /// What the workspace export entry writes, which is not the list on screen.
    pub export_workspace_help: String,
    pub run_log_title: String,
    pub run_log_help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub path: String,
    pub name: String,
    pub remove_help: String,
}

impl FolderScope {
    pub fn of(folders: &[String], watching: bool, platform: DesktopPlatform) -> Self {
        Self {
            title: match folders {
                [only] => short_name(only),
                several => format!("{} folders", several.len()),
            },
            help: folders.join("\n"),
            folders: folders
                .iter()
                .map(|path| Folder {
                    path: path.clone(),
                    name: short_name(path),
                    remove_help: format!("Stop looking in {path}"),
                })
                .collect(),
            rescan_help: format!(
                "Rescan every repository under this folder ({}).\nReads the local disk only — it \
                 never touches the network.\nTo ask your remotes what's new, use Fetch at the \
                 bottom.",
                WindowCommand::Rescan.shortcut_text(platform)
            ),
            watch_title: "Watch for local changes".to_string(),
            watch_help: if watching {
                "Local changes update the list as they happen, while this window is open."
            } else {
                "Local watching is off — counts only refresh when you rescan."
            }
            .to_string(),
            menu_help: "Folders, workspaces, export and restore, clone, and what git actually ran"
                .to_string(),
            export_workspace_help: "Hidden repositories are included — a manifest rebuilds a \
                                    machine, and hiding is only about this list"
                .to_string(),
            run_log_title: "Open the run log folder".to_string(),
            run_log_help: "Every operation GitDash has run, with its result and what git said"
                .to_string(),
        }
    }
}

/// The last two parts of a path. They tell `~/Code` from `~/Work/Code`; what comes before is the
/// same for both.
pub fn short_name(path: &str) -> String {
    let parts: Vec<&str> = path
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect();
    let separator = if path.contains('\\') && !path.contains('/') {
        '\\'
    } else {
        '/'
    };
    match parts.as_slice() {
        [.., _, parent, name] => format!("…{separator}{parent}{separator}{name}"),
        _ => path.to_string(),
    }
}
