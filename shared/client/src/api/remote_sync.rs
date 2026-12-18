//! Asking the remotes what is new, and bringing the branches here and there level with them.

use crate::features::remote_sync::{self, checks, plans, resolution};
use crate::store::Ctx;
use gitdash_rules::commands::WindowCommand;
use gitdash_rules::remote_sync::checks::CheckSettings;
use gitdash_rules::remote_sync::plan::Press;
use gitdash_rules::remote_sync::resolution::Method;
use gitdash_rules::repository_catalog::row::Access;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Checking in the background whether the remotes have something new.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RemoteChecksView {
    pub settings: CheckSettings,
    /// How many repositories have something new, for the app's icon. 0 shows nothing there.
    pub badge: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RemoteSyncIntent {
    Batch {
        command: WindowCommand,
        generation: u32,
    },
    FetchSelection {
        generation: u32,
    },
    DetailTransfer {
        generation: u32,
        command: WindowCommand,
        opening: u32,
    },
    FetchAllRemotes {
        path: String,
    },
    /// Fast-forward only, as every one of these that names no method.
    Pull {
        generation: u32,
        path: String,
    },
    /// Also to a remote that is recorded as read-only, which a batch leaves out.
    Push {
        generation: u32,
        path: String,
    },
    /// Pull, push or resolve, by what this one is waiting for.
    Sync {
        generation: u32,
        path: String,
    },
    /// Bring a branch and its upstream together after both have moved on, then push.
    Resolve {
        path: String,
    },
    /// The same without the push.
    PullWith {
        path: String,
        method: Method,
    },
    SetPushAccess {
        path: String,
        access: Access,
    },
    /// Turning it on asks first.
    SetAutoStash {
        on: bool,
    },
    /// 0 turns the checks off.
    SetCheckInterval {
        seconds: u32,
    },
    /// Whether what a check finds is pulled as well as fetched.
    SetAutoPull {
        on: bool,
    },
}

impl RemoteSyncIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        if let Self::Pull { path, generation }
        | Self::Push { path, generation }
        | Self::Sync { path, generation } = &self
        {
            if !ctx.read(|s| {
                s.matches_transfer(path, *generation)
                    && crate::dialogs::is_free(s)
                    && !crate::dialogs::has_modal(s)
            }) {
                return;
            }
        }
        match self {
            Self::Batch {
                command,
                generation,
            } => remote_sync::batch(ctx, Some(command), generation),
            Self::FetchSelection { generation } => remote_sync::batch(ctx, None, generation),
            Self::DetailTransfer {
                command,
                opening,
                generation,
            } => remote_sync::in_details(ctx, command, opening, generation),
            Self::FetchAllRemotes { path } => ctx.spawn(remote_sync::fetch_all_remotes(here, path)),
            Self::Pull { path, .. } => ctx.spawn(remote_sync::pull(here, path)),
            Self::Push { path, .. } => ctx.spawn(plans::make(here, Press::PushOne, vec![path])),
            Self::Sync { path, .. } => ctx.spawn(remote_sync::sync(here, path)),
            Self::Resolve { path } => ctx.spawn(resolution::resolve(here, path)),
            Self::PullWith { path, method } => ctx.spawn(resolution::pull(here, path, method)),
            Self::SetPushAccess { path, access } => {
                ctx.spawn(remote_sync::set_push_access(here, path, access.into()));
            }
            Self::SetAutoStash { on: true } => remote_sync::ask_for_auto_stash(ctx),
            Self::SetAutoStash { on: false } => remote_sync::set_auto_stash(ctx, false),
            Self::SetCheckInterval { seconds } => checks::set_interval(ctx, seconds),
            Self::SetAutoPull { on } => checks::set_pulls(ctx, on),
        }
    }
}
