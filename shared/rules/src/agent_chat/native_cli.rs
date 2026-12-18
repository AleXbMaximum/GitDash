//! A provider's own interactive CLI, run in the embedded terminal instead of the Agent pane.
//!
//! The boundary is worth a dialog rather than a tooltip: the CLI brings its own permission model
//! and project configuration, and none of the pane's tiers wrap it. The grant is for one launch,
//! never a quiet global preference.

use super::vocabulary::ProviderCaps;
use crate::dialog::Confirmation;

/// The repository menu's item for one provider.
pub fn menu_title(label: &str) -> String {
    format!("Chat with {label} inside Details → Terminal. Its own trust and permissions apply")
}

pub fn confirm(caps: &ProviderCaps, path: &str, rel: &str) -> Confirmation {
    let label = &caps.label;
    Confirmation::one(
        format!("Chat with {label} in {rel}?"),
        format!(
            "{label}'s native interactive CLI will run in Details → Terminal, already inside:\n\
             {path}\n\n\
             This terminal is outside GitDash's Agent pane safety floor. The pane's tiers, \
             sandbox choices and command deny rules do not wrap it. The CLI applies its own \
             trust and permissions, may load repository configuration or hooks it supports, and \
             may run commands or modify files and history when those permissions allow.\n\n\
             GitDash adds no flag that skips the CLI's own prompts. This confirmation is for this \
             launch in this repository. If this repository already has a different Terminal \
             session, its current command or editor will be replaced once {label} starts \
             successfully. If GitDash's Agent pane is currently answering here, stop that turn \
             first; the two known agent surfaces never run against one work tree at the same \
             time."
        ),
        &format!("Chat with {label} in Terminal"),
        true,
    )
}

/// Shown while the launch is under way. Hiding it does not stop the launch.
pub fn launching(label: &str, path: &str) -> Confirmation {
    Confirmation {
        actions: Vec::new(),
        dismiss: "Hide".to_string(),
        ..Confirmation::one(
            format!("Starting {label} chat…"),
            format!(
                "Starting {label} chat in Details → Terminal for:\n{path}\n\nThe launch \
                 continues if this status is hidden."
            ),
            "",
            false,
        )
    }
}

pub fn failed(label: &str, error: &str) -> Confirmation {
    Confirmation {
        actions: Vec::new(),
        dismiss: "Close".to_string(),
        ..Confirmation::one(
            format!("Couldn't start {label} chat"),
            error.to_string(),
            "",
            false,
        )
    }
}

/// Why a provider cannot be launched as a CLI.
pub fn not_interactive(label: &str) -> String {
    format!("{label} has no interactive CLI.")
}
