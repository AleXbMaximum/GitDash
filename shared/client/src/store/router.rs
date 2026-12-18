//! What one capability's work means for another, without either naming the other.

use super::{Ctx, State};
use crate::features::{
    credentials, file_editor, history, stashes, terminal, working_tree, worktrees,
};
use crate::window::details;
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::repository_filter::choices::StatusFilter;

pub(crate) enum FollowUp {
    /// An operation on one repository has ended.
    DetailsReceipt(Box<Receipt>),
    /// An operation on these repositories is starting.
    ForgetDetailsReceipt(Vec<String>),
    RefreshDetails,
    /// The same, if it shows one of these.
    RefreshDetailsOf(Vec<String>),
    /// Another program changed these repositories.
    ChangedOutside(Vec<String>),
    /// Show this stash entry in Details, or none.
    ShowStash(Option<String>),
    /// History was rewritten in this repository: a merge, a rebase.
    HistoryRewritten(String),
    /// A provider's CLI is to start in this repository's terminal, for the user to see.
    NativeCliStarted {
        mount: u32,
        path: String,
        provider: String,
        label: String,
    },
    /// A remote refused the credential it was given, which the CLI may also have changed.
    SignInRefused,
}

pub(crate) fn retry_native(ctx: &Ctx, path: &str, provider: &str) {
    crate::features::agent_chat::native_cli::chat_with(ctx, path, provider);
}

pub(crate) async fn follow(ctx: &Ctx, follow_up: FollowUp) {
    match follow_up {
        FollowUp::DetailsReceipt(receipt) => details::set_receipt(ctx, *receipt),
        FollowUp::ForgetDetailsReceipt(paths) => details::forget_receipt(ctx, &paths),
        FollowUp::RefreshDetails => details::refresh(ctx.clone()).await,
        FollowUp::RefreshDetailsOf(paths) => details::refresh_if_in(ctx, &paths).await,
        FollowUp::ChangedOutside(paths) => {
            details::changed_outside_if_in(ctx, &paths).await;
            // Boxed: reading the stash can ask Details to show another entry, through here.
            Box::pin(stashes::reload_if_in(ctx, &paths)).await;
            worktrees::reload_if_in(ctx, &paths).await;
        }
        FollowUp::ShowStash(sha) => details::show_stash(ctx, sha),
        FollowUp::HistoryRewritten(path) => history::forget_expanded_commit(ctx, &path),
        FollowUp::NativeCliStarted {
            mount,
            path,
            provider,
            label,
        } => {
            terminal::native_cli_started(ctx, path.clone(), provider, label, mount);
            details::show_terminal(ctx, &path);
        }
        FollowUp::SignInRefused => credentials::refresh(ctx),
    }
}

/// Details opened another repository or closed.
pub(crate) fn details_replaced(state: &mut State) {
    working_tree::details_replaced(state);
    file_editor::details_replaced(state);
}

pub(crate) fn open_details(ctx: &Ctx, path: &str) {
    details::open(ctx, path);
}

pub(crate) fn close_details(ctx: &Ctx) {
    details::close(ctx);
}

/// Read the open repository again, and say why that failed. Nothing to say once Details has
/// moved on from opening `number`.
pub(crate) async fn refresh_details(ctx: &Ctx, number: u32) -> Option<String> {
    details::refresh(ctx.clone()).await;
    ctx.read(|state| state.details.error_of(number))
}

/// After a commit, move on to the next repository with changes, as the Edits list asks.
/// Not from under a dialog opened meanwhile, which names this repository, and not away from a
/// file with unsaved changes.
pub(crate) fn step_after_commit(ctx: &Ctx, number: u32) {
    let to = ctx.read(|state| {
        let wanted = state.filter.statuses == [StatusFilter::Dirty]
            && !state.dialogs.is_open()
            && !state.file_editor.is_dirty()
            && !state.file_editor.is_saving();
        let (_, open) = state.details.opened()?;
        let fresh = state.catalog.repo(&open.path).map(AsRef::as_ref);
        wanted.then(|| {
            // A clean pin can stay visible in Edits, but it is not the next edit.
            let matches: Vec<_> = state
                .derived
                .order
                .iter()
                .filter(|path| state.matches_status(path))
                .cloned()
                .collect();
            state.details.after_commit(number, fresh, &matches)
        })?
    });
    if let Some(path) = to {
        details::open(ctx, &path);
    }
}

/// Recheck deferred requests once a turn has released its leases and state borrows.
pub(super) fn settle(ctx: &Ctx) {
    crate::window::quit::advance(ctx);
    crate::features::repository_catalog::scan::drain(ctx);
}
