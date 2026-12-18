//! What stands where the list would be.

use serde::Serialize;
use specta::Type;

/// The questions are asked from the outside in, because the answers call for opposite remedies.
#[derive(Clone, Copy, Debug)]
pub struct Situation<'a> {
    pub error: Option<&'a str>,
    pub scanning: bool,
    /// A scan has finished since the app started.
    pub scanned: bool,
    pub folders: &'a [String],
    pub repositories: usize,
    /// The shown workspace's name, and how many repositories it holds, hidden ones included.
    pub workspace: Option<(&'a str, usize)>,
    pub visible: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct EmptyList {
    /// Chooses the icon and the way out.
    pub kind: EmptyKind,
    pub title: String,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum EmptyKind {
    /// Retry, or add a folder: the folder GitDash starts with may not exist here.
    Failed,
    Scanning,
    NoRepositories,
    EmptyWorkspace,
    NoMatches,
}

impl EmptyList {
    /// Nothing when there is a list to draw.
    pub fn of(situation: &Situation) -> Option<Self> {
        let empty = |kind, title: String, message: Option<String>| {
            Some(Self {
                kind,
                title,
                message,
            })
        };
        let none_found = situation.repositories == 0;
        if let Some(error) = situation.error.filter(|_| none_found) {
            return empty(
                EmptyKind::Failed,
                "Something went wrong".to_string(),
                Some(error.to_string()),
            );
        }
        if !situation.scanned || (situation.scanning && none_found) {
            let what = match situation.folders {
                [only] => only.clone(),
                several => format!("{} folders", several.len()),
            };
            return empty(EmptyKind::Scanning, format!("Scanning {what}…"), None);
        }
        if none_found {
            let message = if situation.folders.is_empty() {
                "No folder is being looked in yet — add one from the ⋯ menu beside the path."
                    .to_string()
            } else {
                format!("Nothing was found under {}", situation.folders.join(", "))
            };
            return empty(
                EmptyKind::NoRepositories,
                "No git repositories".to_string(),
                Some(message),
            );
        }
        // A workspace whose repositories are all hidden is not empty. It falls through to the
        // message beside which the hidden ones can be shown.
        if let Some((name, 0)) = situation.workspace {
            return empty(
                EmptyKind::EmptyWorkspace,
                format!("{name} is empty"),
                Some(
                    "Put repositories in it from an item's right-click menu, or from the ⋯ beside \
                     its name on the bar above — which can also give it a rule that keeps it \
                     filled."
                        .to_string(),
                ),
            );
        }
        if situation.visible == 0 {
            return empty(
                EmptyKind::NoMatches,
                "No matching repositories".to_string(),
                Some("Try a different search term or filter".to_string()),
            );
        }
        None
    }
}
