//! The bar of buttons that act on every selected repository.
//!
//! A button's number is how many of them the last scan says it would act on. Fetch, Pull and Sync
//! ask every selected repository's remote when pressed, so without a number they still work.

use super::listing::{commits_to_move, Listing};
use crate::commands::WindowCommand;
use crate::platform::DesktopPlatform;
use crate::wording::commits;
use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct BatchBar {
    pub selection: String,
    pub select_all_help: String,
    pub select_none_help: String,
    pub auto_stash: bool,
    pub auto_stash_help: String,
    pub fetch: BatchButton,
    pub push: BatchButton,
    pub sync: BatchButton,
    pub pull: BatchButton,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BatchButton {
    pub label: String,
    pub help: String,
    /// Also unavailable while anything runs, like every other button that does.
    pub available: bool,
}

impl BatchBar {
    pub fn of(listing: &Listing, auto_stash: bool, platform: DesktopPlatform) -> Self {
        let selected = listing.actionable.len();
        let scope = match selected {
            1 => "1 selected repository".to_string(),
            count => format!("{count} selected repositories"),
        };
        let keys = |one: WindowCommand, all: WindowCommand| {
            format!(
                "({}; all in current view {})",
                one.shortcut_text(platform),
                all.shortcut_text(platform)
            )
        };
        let button = |title: &str, count: usize, available: bool, help: String| BatchButton {
            label: match count {
                0 => title.to_string(),
                count => format!("{title} ({count})"),
            },
            help,
            available,
        };
        let any = selected > 0;

        let fetch = format!(
            "Ask the remotes what's new for the {scope}.\nFetches remote objects and updates \
             remote-tracking refs; it does not merge into checked-out branches or edit working \
             files.\nTo re-read the folder itself, use Rescan at the top."
        );
        let push = format!(
            "Fetch the frozen Push candidates, then confirm the exact fresh repositories and \
             configured remote refs — {} of the {scope} currently have local commits{} {}",
            listing.pushable.len(),
            in_all(&listing.pushable),
            keys(WindowCommand::Push, WindowCommand::PushAllVisible)
        );
        let sync = format!(
            "Fetch the frozen {scope}, then show the exact Pull and Push plan before changing \
             history{} {}",
            ready_now(&listing.syncable, "ready for an automatic Pull or Push"),
            keys(WindowCommand::SaveOrSync, WindowCommand::SyncAllVisible)
        );
        let keeping = if auto_stash {
            "tracked changes use an exact stash backup and verified restore"
        } else {
            "dirty ones are fetched only, then their own Pull button can safely test for overlap"
        };
        let pull = format!(
            "Fast-forward the {scope}; {keeping}{} {}",
            ready_now(&listing.pullable, "eligible for this batch Pull"),
            keys(WindowCommand::Pull, WindowCommand::PullAllVisible)
        );
        Self {
            selection: format!("Selected {selected} / {}", listing.updatable.len()),
            select_all_help: format!(
                "Select every actionable repository in the current view ({})",
                WindowCommand::SelectAllVisible.shortcut_text(platform)
            ),
            select_none_help: format!(
                "Remove every repository in the current view from the batch ({})",
                WindowCommand::SelectNoneVisible.shortcut_text(platform)
            ),
            auto_stash,
            auto_stash_help: "With this on, tracked changes move to an exact stash backup before \
                              Pull and are restored afterwards"
                .to_string(),
            fetch: button("Fetch", selected, any, fetch),
            push: button(
                "Push",
                listing.pushable.len(),
                !listing.pushable.is_empty(),
                push,
            ),
            sync: button("Sync", listing.syncable.len(), any, sync),
            pull: button("Pull", listing.pullable.len(), any, pull),
        }
    }
}

fn ready_now(ready: &[&Repo], description: &str) -> String {
    let count = match ready.len() {
        0 => "none".to_string(),
        count => count.to_string(),
    };
    format!(
        ". The last scan shows {count} {description}{}; every selected repository is still checked.",
        in_all(ready)
    )
}

fn in_all(repos: &[&Repo]) -> String {
    match commits_to_move(repos) {
        0 => String::new(),
        total => format!(" ({} in all)", commits(total)),
    }
}

/// The scope attached to a keyboard or menu command. The toolbar uses the same commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum BatchScope {
    Selected,
    Pushable,
    AllVisible,
    AllPushable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BatchCommand {
    pub command: WindowCommand,
    pub scope: BatchScope,
    pub available: bool,
    pub reason: Option<String>,
}

impl BatchCommand {
    pub fn for_listing(listing: &Listing) -> Vec<Self> {
        use WindowCommand::*;
        WindowCommand::ALL
            .into_iter()
            .filter_map(|command| {
                let (scope, empty) = match command {
                    Push => (BatchScope::Pushable, listing.pushable.is_empty()),
                    PushAllVisible => {
                        (BatchScope::AllPushable, listing.pushable_visible.is_empty())
                    }
                    SaveOrSync | Pull => (BatchScope::Selected, listing.actionable.is_empty()),
                    SyncAllVisible | PullAllVisible => {
                        (BatchScope::AllVisible, listing.updatable.is_empty())
                    }
                    _ => return None,
                };
                let reason = empty.then(|| {
                    match scope {
                        BatchScope::Pushable => "No selected repository can be pushed.",
                        BatchScope::AllPushable => "No visible repository can be pushed.",
                        BatchScope::Selected => "No selected repository can be updated.",
                        BatchScope::AllVisible => "No visible repository can be updated.",
                    }
                    .to_owned()
                });
                Some(Self {
                    command,
                    scope,
                    available: !empty,
                    reason,
                })
            })
            .collect()
    }
}
