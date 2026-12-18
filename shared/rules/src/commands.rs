//! The commands the whole window answers to, and their shortcuts.
//!
//! One list: each app's menu and key handling and every tooltip that names a shortcut read it.

use crate::platform::DesktopPlatform;
use serde::Serialize;
use specta::Type;

/// What a shortcut means, not who carries it out. `SaveOrSync` saves while a file is being edited
/// and syncs otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum WindowCommand {
    #[serde(rename = "application.find")]
    Find,
    #[serde(rename = "application.rescan")]
    Rescan,
    #[serde(rename = "application.select-all-visible")]
    SelectAllVisible,
    #[serde(rename = "application.select-none-visible")]
    SelectNoneVisible,
    #[serde(rename = "application.push")]
    Push,
    #[serde(rename = "application.push-all-visible")]
    PushAllVisible,
    #[serde(rename = "application.save-or-sync")]
    SaveOrSync,
    #[serde(rename = "application.sync-all-visible")]
    SyncAllVisible,
    #[serde(rename = "application.pull")]
    Pull,
    #[serde(rename = "application.pull-all-visible")]
    PullAllVisible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Shortcut {
    pub id: WindowCommand,
    /// One lowercase letter, pressed with the platform's main modifier.
    pub key: char,
    pub shift: bool,
}

impl WindowCommand {
    pub const ALL: [Self; 10] = [
        Self::Find,
        Self::Rescan,
        Self::SelectAllVisible,
        Self::SelectNoneVisible,
        Self::Push,
        Self::PushAllVisible,
        Self::SaveOrSync,
        Self::SyncAllVisible,
        Self::Pull,
        Self::PullAllVisible,
    ];

    /// The name it has outside Rust, such as in a native menu.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Find => "application.find",
            Self::Rescan => "application.rescan",
            Self::SelectAllVisible => "application.select-all-visible",
            Self::SelectNoneVisible => "application.select-none-visible",
            Self::Push => "application.push",
            Self::PushAllVisible => "application.push-all-visible",
            Self::SaveOrSync => "application.save-or-sync",
            Self::SyncAllVisible => "application.sync-all-visible",
            Self::Pull => "application.pull",
            Self::PullAllVisible => "application.pull-all-visible",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.id() == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Find => "Find…",
            Self::Rescan => "Rescan",
            Self::SelectAllVisible => "Select All",
            Self::SelectNoneVisible => "Select None in Current View",
            Self::Push => "Push",
            Self::PushAllVisible => "Push All in Current View",
            Self::SaveOrSync => "Save / Sync",
            Self::SyncAllVisible => "Sync All in Current View",
            Self::Pull => "Pull",
            Self::PullAllVisible => "Pull All in Current View",
        }
    }

    pub const fn shortcut(self) -> Shortcut {
        let (key, shift) = match self {
            Self::Find => ('f', false),
            Self::Rescan => ('r', false),
            Self::SelectAllVisible => ('a', false),
            Self::SelectNoneVisible => ('a', true),
            Self::Push => ('p', false),
            Self::PushAllVisible => ('p', true),
            Self::SaveOrSync => ('s', false),
            Self::SyncAllVisible => ('s', true),
            Self::Pull => ('l', false),
            Self::PullAllVisible => ('l', true),
        };
        Shortcut {
            id: self,
            key,
            shift,
        }
    }

    pub fn shortcut_text(self, platform: DesktopPlatform) -> String {
        let Shortcut { key, shift, .. } = self.shortcut();
        platform.shortcut(key, shift)
    }
}

// A key crosses to Swift as a one-letter string.
#[cfg(feature = "uniffi")]
uniffi::custom_type!(char, String, {
    remote,
    lower: |key| key.to_string(),
    try_lift: |text| {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(key), None) => Ok(key),
            _ => Err(uniffi::deps::anyhow::anyhow!("a key is one character, not {text:?}")),
        }
    },
});

/// Every shortcut, for an app that matches keys itself.
pub const SHORTCUTS: [Shortcut; 10] = {
    let mut shortcuts = [WindowCommand::Find.shortcut(); 10];
    let mut at = 0;
    while at < shortcuts.len() {
        shortcuts[at] = WindowCommand::ALL[at].shortcut();
        at += 1;
    }
    shortcuts
};

/// The commands by name, for TypeScript.
#[derive(Clone, Copy, Debug, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct WindowCommands {
    pub find: WindowCommand,
    pub rescan: WindowCommand,
    pub select_all_visible: WindowCommand,
    pub select_none_visible: WindowCommand,
    pub push: WindowCommand,
    pub push_all_visible: WindowCommand,
    pub save_or_sync: WindowCommand,
    pub sync_all_visible: WindowCommand,
    pub pull: WindowCommand,
    pub pull_all_visible: WindowCommand,
}

pub const WINDOW_COMMANDS: WindowCommands = WindowCommands {
    find: WindowCommand::Find,
    rescan: WindowCommand::Rescan,
    select_all_visible: WindowCommand::SelectAllVisible,
    select_none_visible: WindowCommand::SelectNoneVisible,
    push: WindowCommand::Push,
    push_all_visible: WindowCommand::PushAllVisible,
    save_or_sync: WindowCommand::SaveOrSync,
    sync_all_visible: WindowCommand::SyncAllVisible,
    pull: WindowCommand::Pull,
    pull_all_visible: WindowCommand::PullAllVisible,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_one_name_everywhere_and_a_shortcut_of_its_own() {
        let mut shortcuts = Vec::new();
        for command in WindowCommand::ALL {
            let written = serde_json::to_value(command).unwrap();
            assert_eq!(written, command.id(), "{command:?}");
            assert_eq!(WindowCommand::from_id(command.id()), Some(command));
            let Shortcut { key, shift, .. } = command.shortcut();
            assert!(!shortcuts.contains(&(key, shift)), "{command:?}");
            shortcuts.push((key, shift));
        }
        assert_eq!(WindowCommand::from_id("zoom-in"), None);
    }
}
