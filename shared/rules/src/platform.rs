//! How each operating system names its own things.

use serde::Serialize;
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "lowercase")]
pub enum DesktopPlatform {
    Macos,
    Windows,
    Linux,
    Other,
}

/// The one editor GitDash looks for and opens.
pub const OPEN_IN_EDITOR: &str = "Open in VS Code";

impl DesktopPlatform {
    /// A letter with the main modifier, as it is written in a menu.
    pub fn shortcut(self, letter: char, shift: bool) -> String {
        let letter = letter.to_uppercase();
        match self {
            Self::Macos => format!("{}⌘{letter}", if shift { "⇧" } else { "" }),
            Self::Windows | Self::Linux => format!("Ctrl+{}{letter}", shift_word(shift)),
            Self::Other => format!("Shortcut+{}{letter}", shift_word(shift)),
        }
    }

    /// The same with Option or Alt.
    pub fn alt_shortcut(self, letter: char) -> String {
        let letter = letter.to_uppercase();
        match self {
            Self::Macos => format!("⌥⌘{letter}"),
            Self::Windows | Self::Linux => format!("Ctrl+Alt+{letter}"),
            Self::Other => format!("Shortcut+Alt+{letter}"),
        }
    }

    /// The system-wide shortcut that brings the window forward.
    pub fn summon_shortcut(self) -> &'static str {
        match self {
            Self::Macos => "⌥⌘G",
            Self::Windows | Self::Linux => "Ctrl+Alt+G",
            Self::Other => "system shortcut",
        }
    }

    pub fn summon_shortcut_failed(self, error: &str) -> String {
        format!(
            "{} could not be registered — another app may already use it. ({error})",
            self.summon_shortcut()
        )
    }

    pub fn reveal(self) -> &'static str {
        match self {
            Self::Macos => "Reveal in Finder",
            Self::Windows => "Show in Explorer",
            Self::Linux | Self::Other => "Show in file manager",
        }
    }
}

fn shift_word(shift: bool) -> &'static str {
    if shift {
        "Shift+"
    } else {
        ""
    }
}
