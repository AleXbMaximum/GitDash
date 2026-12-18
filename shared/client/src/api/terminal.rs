//! The terminal of the repository open in Details. Its bytes do not come this way.

use crate::features::terminal;
use crate::ports::terminal::TerminalHandle;
use crate::store::Ctx;
use gitdash_rules::terminal::TerminalWording;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TerminalView {
    pub path: String,
    /// Goes up when a session is replaced. The window then attaches to the new one.
    pub mount: u32,
    /// The provider whose CLI the session runs, where one does.
    pub can_reconnect: bool,
    pub native_cli: Option<String>,
    pub wording: TerminalWording,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TerminalIntent {
    RetryTerminal {
        path: String,
        mount: u32,
    },
    ReconnectTerminal {
        path: String,
        mount: u32,
    },
    /// The next time the tab is opened, a new shell starts.
    EndTerminalSession {
        handle: TerminalHandle,
        mount: u32,
    },
}

impl TerminalIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        match self {
            Self::RetryTerminal { path, mount } => terminal::retry(ctx, path, mount, false),
            Self::ReconnectTerminal { path, mount } => terminal::retry(ctx, path, mount, true),
            Self::EndTerminalSession { handle, mount } => {
                ctx.spawn(terminal::end(ctx.clone(), handle, mount))
            }
        }
    }
}
