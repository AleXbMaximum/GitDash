//! Whether a request can change anything.

use gitdash_core::{Command, Invocation, WorktreeOp};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    Read,
    Write,
}

/// Every command is named and there is no catch-all, so a new one does not compile until somebody
/// decides. When in doubt it is a write: that only makes it wait its turn.
pub(crate) fn access(request: &Invocation) -> Access {
    // For these four the engine prints what it would do and stops. Every other command keeps its
    // lease even with `-n`, because nothing here relies on its dry run.
    if request.dry_run
        && matches!(
            request.command,
            Command::Trust
                | Command::Restore { .. }
                | Command::DropDiscardRecovery { .. }
                | Command::Clone { .. }
        )
    {
        return Access::Read;
    }
    match &request.command {
        Command::Probe
        | Command::RemoteCheck
        | Command::IgnorePaths
        | Command::Path { .. }
        | Command::Detail { .. }
        | Command::Diff { .. }
        | Command::Show { .. }
        | Command::Worktrees { .. }
        | Command::ListDiscardRecoveries
        | Command::Report { .. }
        // Writes a file the user chose, and nothing in a repository.
        | Command::Export { .. } => Access::Read,

        // With no repository named, and asked for JSON, these print the list.
        Command::Interactive(plan)
        | Command::Pull(plan)
        | Command::Push(plan)
        | Command::Sync(plan)
            if request.repos.is_empty() && plan.is_empty() && request.json =>
        {
            Access::Read
        }
        Command::Interactive(_) | Command::Pull(_) | Command::Push(_) | Command::Sync(_) => {
            Access::Write
        }
        Command::Fetch if request.repos.is_empty() && request.json => Access::Read,
        // It can record whether the server accepts pushes.
        Command::Fetch => Access::Write,

        // Without a confirmation these only plan.
        Command::Discard { confirmation, .. } => writes(confirmation.is_some()),
        Command::UndoDiscard {
            confirmation_token, ..
        } => writes(confirmation_token.is_some()),
        Command::Worktree { operation, options } => match operation {
            WorktreeOp::Prune => writes(options.apply),
            WorktreeOp::Add(_) | WorktreeOp::Remove(_) => Access::Write,
        },
        Command::Stash { options } => writes(options.action != gitdash_core::StashAction::List),
        // `options.remote` refreshes the remote's branch list even when nothing is deleted.
        Command::Prune { options } => writes(options.apply || options.remote),

        Command::Checkout { .. }
        | Command::Restore { .. }
        | Command::Exec { .. }
        | Command::History { .. }
        | Command::Commit { .. }
        | Command::Stage { .. }
        | Command::DropDiscardRecovery { .. }
        | Command::PublishBranch { .. }
        | Command::PublishProject { .. }
        | Command::DeleteRemoteBranch { .. }
        | Command::Trust
        | Command::FetchAllRemotes
        | Command::Clone { .. }
        | Command::PushAccess(_) => Access::Write,
    }
}

fn writes(yes: bool) -> Access {
    if yes {
        Access::Write
    } else {
        Access::Read
    }
}
