//! What the engine was asked to do, and the Git commands behind it.

use crate::features::git_log;
use crate::store::Ctx;
use gitdash_rules::git_log::GitLogRow;
use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;

/// One engine call, with its secrets removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct EngineLogEntry {
    /// When it started, in milliseconds since the Unix epoch.
    #[specta(type = Number)]
    pub at: i64,
    pub arguments: Vec<String>,
    pub millis: u32,
    pub ok: bool,
    /// The Git commands behind it, when tracing is on.
    pub git: Vec<String>,
    /// Anything else the engine said, or why it failed.
    pub notes: String,
    /// What kind of answer it gave. The answer itself is never kept.
    pub out: String,
    /// The same, as the pane draws it.
    pub row: GitLogRow,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GitLogIntent {
    /// Show every Git command behind the next engine calls.
    SetGitTracing {
        on: bool,
    },
    ClearGitLog,
    OpenRunLog,
    ShowGitLog,
}

impl GitLogIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        match self {
            Self::SetGitTracing { on } => git_log::set_tracing(ctx, on),
            Self::ClearGitLog => ctx.update(|state| state.engine_log.clear()),
            Self::OpenRunLog => ctx.spawn(crate::operations::open_run_log(here)),
            Self::ShowGitLog => git_log::show(ctx),
        }
    }
}
