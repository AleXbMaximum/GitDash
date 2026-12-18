//! The application layer: turning a typed Invocation into feature use cases.
//!
//! `use_cases` is grouped by product scope: the fleet page, one repository page, and
//! manifest restoration. `targeting` owns input resolution, `execution` owns generic batch
//! and family-safe remote scheduling, and `presentation` owns terminal rendering.
//!
//! Dependency direction: all of the above. This is the topmost layer, and nothing but main
//! depends on it.

pub(crate) mod execution;
pub(crate) mod presentation;
pub(crate) mod request;
pub(crate) mod targeting;
pub(crate) mod use_cases;

use self::request::{Command, Invocation};
use self::use_cases::{
    branches, changes, fleet, interactive, manifest, raw_exec, remotes, report, repository, trust,
};
use crate::support::log::Log;

pub(crate) fn dispatch(opts: &Invocation, log: &Log) -> i32 {
    match &opts.command {
        Command::Detail { path, graph_limit } => repository::detail(opts, path, *graph_limit),
        Command::Diff { path, options } => repository::diff(opts, path, options),
        Command::Show { path, sha } => repository::show(opts, path, sha),
        Command::Stash { options } => repository::stash(opts, log, options),
        Command::History { operation, options } => {
            repository::history(opts, log, operation, options)
        }
        Command::Worktrees { path } => repository::worktrees(opts, path),
        Command::Worktree { operation, options } => {
            repository::worktree(opts, log, operation, options)
        }
        Command::Probe => fleet::probe(opts),
        Command::RemoteCheck => fleet::remote_check(opts),
        Command::IgnorePaths => fleet::ignore_paths(opts),
        Command::Path { pattern } => fleet::locate(opts, pattern),
        Command::Export { out } => fleet::export(opts, out.as_deref()),
        Command::Restore { manifest: path } => manifest::run(opts, log, path),
        Command::Exec { args } => raw_exec::run(opts, log, args),
        Command::Report {
            all,
            with_diff,
            out,
        } => report::run(opts, *all, *with_diff, out.as_deref()),
        Command::Commit {
            message,
            stage,
            how,
        } => changes::commit(opts, log, message, stage, how),
        Command::Stage { options } => changes::stage(opts, log, options),
        Command::Discard {
            paths,
            confirmation,
        } => changes::discard(opts, log, paths, confirmation.as_ref()),
        Command::UndoDiscard {
            recovery_id,
            confirmation_token,
        } => changes::undo_discard(opts, log, recovery_id, confirmation_token.as_deref()),
        Command::ListDiscardRecoveries => changes::list_discard_recoveries(opts),
        Command::DropDiscardRecovery {
            recovery_id,
            expected_recovery_oid,
        } => changes::drop_discard_recovery(opts, log, recovery_id, expected_recovery_oid),
        Command::PublishBranch {
            name,
            remote,
            expected_local_oid,
            expected_remote,
        } => remotes::publish_branch(
            opts,
            log,
            name,
            remote.as_deref(),
            expected_local_oid,
            expected_remote,
        ),
        Command::PublishProject {
            branch,
            remote,
            remote_url,
            expected_head,
        } => remotes::publish_project(opts, log, branch, remote, remote_url, expected_head),
        Command::DeleteRemoteBranch {
            name,
            expected_remote_oid,
        } => remotes::delete_remote_branch(opts, log, name, expected_remote_oid),
        Command::FetchAllRemotes => remotes::fetch_all_remotes(opts, log),
        Command::Trust => trust::run(opts, log),
        Command::Clone { url, into } => manifest::clone_one(opts, log, url, into),
        Command::PushAccess(a) => remotes::push_access(opts, log, *a),
        Command::Prune { options } => branches::prune(opts, log, options),
        // pull / push / sync / fetch / checkout:
        // with --repo, act; without it but with JSON requested, list; with neither, go
        // interactive
        Command::Interactive(plan)
        | Command::Pull(plan)
        | Command::Push(plan)
        | Command::Sync(plan) => route_transfer(opts, log, !plan.is_empty()),
        Command::Fetch | Command::Checkout { .. } => route_transfer(opts, log, false),
    }
}

fn route_transfer(opts: &Invocation, log: &Log, guarded: bool) -> i32 {
    if !opts.repos.is_empty() || guarded {
        remotes::transfer(opts, log)
    } else if opts.json {
        fleet::list(opts)
    } else {
        interactive::run(opts, log)
    }
}
