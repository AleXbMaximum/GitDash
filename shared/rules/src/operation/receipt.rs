//! What an operation did, and what that suggests doing next.
//!
//! An act must be harmless when the reason was read wrongly, so each only opens something that
//! looks again and asks. Most reasons have none: their sentence already says what to do, and no
//! button is better than a wrong one.

use gitdash_core::{OpResult, Reason};
use serde::Serialize;
use specta::Type;
use specta_typescript::Number;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Ok,
    Neutral,
    Warning,
    Failed,
}

/// What one operation did to one repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub path: String,
    pub rel: String,
    /// The engine's own word, such as `pushed`.
    pub status: String,
    pub tone: Tone,
    pub message: String,
    #[specta(type = Number)]
    pub count: i64,
    pub head_oid: String,
    /// Git's own output, when it says more than `message`.
    pub git_says: Option<String>,
    /// The engine's name for a situation it recognized.
    pub reason: Option<String>,
    pub advice: Option<String>,
    /// What that name suggests doing. A surface offers it only where it can open it.
    pub act: Option<SuggestedAct>,
    /// What the receipt's line says on hover.
    pub help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct SuggestedAct {
    pub act: ReceiptAct,
    pub label: String,
}

impl From<&OpResult> for Receipt {
    fn from(result: &OpResult) -> Self {
        Self {
            path: result.path.clone(),
            rel: result.rel.clone(),
            status: word(&result.status),
            tone: match result.status.tone() {
                gitdash_core::Tone::Ok => Tone::Ok,
                gitdash_core::Tone::Neutral => Tone::Neutral,
                gitdash_core::Tone::Warning => Tone::Warning,
                gitdash_core::Tone::Failed => Tone::Failed,
            },
            message: result.message.clone(),
            count: result.count,
            head_oid: result.head_oid.clone(),
            git_says: result.git_says.clone(),
            reason: result.reason.as_ref().map(word),
            advice: result.advice.clone(),
            act: result.reason.and_then(ReceiptAct::suggested_by).map(|act| SuggestedAct {
                act,
                label: act.label().to_string(),
            }),
            help: help(
                &result.message,
                result.git_says.is_some() || result.advice.is_some(),
            ),
        }
    }
}

/// The spelling the engine uses for one of its own names.
fn word(name: &impl serde::Serialize) -> String {
    match serde_json::to_value(name) {
        Ok(serde_json::Value::String(word)) => word,
        other => unreachable!("an engine name is written as text, not {other:?}"),
    }
}

/// A place that can open what one of these names offers it. Any other shows the receipt alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ReceiptAct {
    /// The plan for a diverged branch, which fetches and counts again first.
    Resolve,
    /// The stash pane, where the user decides what to put aside.
    OpenStash,
    /// Signing in. Only for remotes that use GitDash's saved sign-ins.
    SignIn,
}

/// What a receipt's line says on hover: its message, and where there is more to read, that a
/// click shows it.
pub fn help(message: &str, more: bool) -> String {
    match more {
        true => format!("{message}\n\nClick to see what git said"),
        false => message.to_string(),
    }
}

impl ReceiptAct {
    pub fn suggested_by(reason: Reason) -> Option<Self> {
        match reason {
            Reason::Diverged => Some(Self::Resolve),
            Reason::Overwrite => Some(Self::OpenStash),
            Reason::Auth => Some(Self::SignIn),
            Reason::Lock | Reason::RemoteRejected | Reason::Timeout | Reason::UpstreamGone => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Resolve => "Resolve…",
            Self::OpenStash => "Open stash",
            Self::SignIn => "Sign in…",
        }
    }
}
