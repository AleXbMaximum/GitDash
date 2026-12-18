//! The one confirmation that changes something outside every repository GitDash manages.
//!
//! Git refuses a repository owned by another account, which is what a folder copied off another
//! machine looks like to it. The exception is a `safe.directory` line in the user's own global
//! git config, and the dialog's job is to make that a decision rather than a button: it names the
//! directory, says whose trust is being extended and how far, and quotes the exact command the
//! engine read back from its own dry run.

use crate::phrase::Phrase;
use serde::Serialize;
use specta::Type;

/// What the engine's dry run said the grant would be.
pub enum Preview {
    /// The exact line the engine would run.
    Command(String),
    /// Why there is nothing to offer.
    Failed(String),
}

pub const NOTHING_REPORTED: &str = "The engine reported nothing for this repository.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TrustQuestion {
    pub title: String,
    /// Why Git will not open it.
    pub refusal: Phrase,
    /// Present only when the grant can be offered.
    pub grant: Option<Grant>,
    /// Why it cannot, when it cannot.
    pub error: Option<String>,
    /// Labels the one action; absent when there is nothing to offer.
    pub action: Option<String>,
    pub dismiss: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub reach: Phrase,
    /// Set apart and selectable, so somebody who would rather run it themselves can take it.
    pub command: String,
    /// The way back, shown before consent rather than only in the receipt afterwards: consent to
    /// a change that outlives the app is worth less if the way back only appears later.
    pub undo: Phrase,
}

pub fn question(name: &str, path: &str, preview: &Preview) -> TrustQuestion {
    let refusal = Phrase::plain("Git will not open ").code(path).and(
        " because the folder belongs to another user account — the state a repository copied \
             from another machine, restored from a backup, or reached over a mount arrives in. \
             Until an exception is recorded, nothing inside it can be read: not its branch, not \
             its remote, not its changes.",
    );
    match preview {
        Preview::Command(command) if !command.is_empty() => TrustQuestion {
            title: format!("Trust {name}?"),
            refusal,
            grant: Some(Grant {
                reach: Phrase::plain("This adds one line to ")
                    .strong("your own global git config")
                    .and(
                        ". It is not limited to GitDash — every git command you run afterwards, \
                         from any tool, will open this directory too. It applies to this one \
                         directory and no other.",
                    ),
                command: command.clone(),
                undo: Phrase::plain("Reversible with ")
                    .code("git config --global --unset safe.directory …"),
            }),
            error: None,
            action: Some("Trust this folder".to_string()),
            dismiss: "Cancel".to_string(),
        },
        _ => {
            let error = match preview {
                Preview::Failed(error) if !error.is_empty() => error.clone(),
                _ => "The engine described no change.".to_string(),
            };
            TrustQuestion {
                title: format!("Cannot work out what trusting {name} would change"),
                refusal,
                grant: None,
                error: Some(error),
                action: None,
                dismiss: "Close".to_string(),
            }
        }
    }
}
