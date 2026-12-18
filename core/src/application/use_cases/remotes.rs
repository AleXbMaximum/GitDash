//! Remote transfer and push-access use cases.

use crate::application::execution::{self, batch, transfer};
use crate::application::presentation::emit::Emitter;
use crate::application::request::{Command, Invocation};
use crate::application::targeting;
use crate::domain::push_access::PushAccess;
use crate::features::branches::command::checkout;
use crate::features::remotes::command::{
    access, branch_publish, fetch_all, project_publish, remote_branch_delete,
    transfer as remote_transfer,
};
use crate::features::remotes::model::RemoteRefExpectation;
use crate::features::remotes::query;
use crate::support::log::Log;
use std::path::Path;

/// Pull, push, sync, fetch, or checkout the resolved targets.
pub(crate) fn transfer(opts: &Invocation, log: &Log) -> i32 {
    let resolved = targeting::resolve(opts);
    let expected = match &opts.command {
        Command::Interactive(plan)
        | Command::Pull(plan)
        | Command::Push(plan)
        | Command::Sync(plan) => plan.as_slice(),
        Command::Fetch | Command::Checkout { .. } => &[],
        _ => unreachable!("transfer called with a non-transfer command"),
    };
    let expected_states = match resolved.bind_expected(expected) {
        Ok(states) => states,
        Err(error) => {
            eprintln!("{error}");
            return 2;
        }
    };
    let targets = resolved.into_targets();
    let ctx = remote_transfer::Ctx {
        timeout: opts.timeout,
        auto_stash: opts.auto_stash,
        pull_dirty: opts.pull_dirty,
        fetch_before_pull: opts.fetch_before_pull,
        push_read_only: opts.push_read_only,
        push_access_probe: opts.push_access_probe,
        expected_states,
    };
    let tag = match &opts.command {
        Command::Push(_) => "push",
        Command::Sync(_) => "sync",
        Command::Fetch => "fetch",
        Command::Checkout { .. } => "checkout",
        _ => "pull",
    };

    if opts.dry_run {
        return batch::preview(opts, &targets, |repo| {
            if !repo.can_update() && !matches!(opts.command, Command::Checkout { .. }) {
                return format!("(dry-run) would skip: {}", repo.skip);
            }
            if matches!(opts.command, Command::Push(_))
                && repo.push_access == PushAccess::Readonly
                && !opts.push_read_only
            {
                return format!(
                    "(dry-run) would skip: {} is recorded read-only",
                    repo.upstream_remote
                );
            }
            match &opts.command {
                Command::Push(_) => format!("(dry-run) would push {} commit(s)", repo.ahead),
                Command::Sync(_) => {
                    "(dry-run) would sync (pull what's behind, push what's ahead)".into()
                }
                Command::Fetch => "(dry-run) would fetch from the remote".into(),
                Command::Checkout { branch } => format!("(dry-run) would switch to {branch}"),
                _ => format!("(dry-run) would pull {} commit(s)", repo.behind),
            }
        });
    }

    if let Some(operation) = operation(&opts.command) {
        let out = Emitter::new(opts);
        let failed = transfer::run(
            operation,
            &targets,
            opts.net_jobs,
            |operation, repo| match operation {
                transfer::Operation::Pull => remote_transfer::pull(repo, &ctx),
                transfer::Operation::Push => remote_transfer::push(repo, &ctx, false),
                transfer::Operation::Sync => remote_transfer::sync(repo, &ctx),
                transfer::Operation::Fetch => {
                    remote_transfer::fetch::fetch_family(&[repo], &ctx).remove(0)
                }
            },
            // One member is not a special case: `fetch_family` takes its leader, runs the same
            // `do_fetch` and reports the same row. Branching here only created a second place a
            // future grouping change would have to be made.
            |repos| remote_transfer::fetch::fetch_family(repos, &ctx),
            |result| {
                execution::record(log, tag, result);
                out.push(result);
            },
        );
        out.finish();
        return i32::from(failed);
    }

    let Command::Checkout { branch } = &opts.command else {
        unreachable!("every other transfer command has an Operation")
    };
    batch::run(
        opts,
        log,
        tag,
        &targets,
        |repo| checkout::checkout(repo, branch),
        |_| true,
    )
}

pub(super) fn operation(command: &Command) -> Option<transfer::Operation> {
    match command {
        Command::Interactive(_) | Command::Pull(_) => Some(transfer::Operation::Pull),
        Command::Push(_) => Some(transfer::Operation::Push),
        Command::Sync(_) => Some(transfer::Operation::Sync),
        Command::Fetch => Some(transfer::Operation::Fetch),
        _ => None,
    }
}

/// Publish one local branch: push it to a remote for the first time and set its upstream.
/// The parser guarantees exactly one --repo; the preview shares `resolve_publish` with the
/// real path so the two cannot disagree about which remote the push would reach.
pub(crate) fn publish_branch(
    opts: &Invocation,
    log: &Log,
    name: &str,
    remote: Option<&str>,
    expected_local_oid: &str,
    expected_remote: &RemoteRefExpectation,
) -> i32 {
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(
            opts,
            &targets,
            |repo| match branch_publish::resolve_publish(
                Path::new(&repo.path),
                name,
                remote,
                expected_local_oid,
                expected_remote,
                opts.timeout,
            ) {
                Ok(plan) => plan.preview(),
                Err(reason) => format!("(dry-run) would be refused: {reason}"),
            },
        );
    }
    batch::run(
        opts,
        log,
        "publish",
        &targets,
        |repo| {
            branch_publish::publish(
                repo,
                name,
                remote,
                expected_local_oid,
                expected_remote,
                opts.timeout,
            )
        },
        |_| true,
    )
}

/// Publish the current branch of a committed repository to an empty remote. The dry run
/// performs the same local and remote preflight as the real path, but never adds a remote or
/// pushes, so its plan is an honest recovery-aware description of the write that would follow.
pub(crate) fn publish_project(
    opts: &Invocation,
    log: &Log,
    branch: &str,
    remote: &str,
    remote_url: &str,
    expected_head: &str,
) -> i32 {
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(
            opts,
            &targets,
            |repo| match project_publish::resolve_project_publish(
                repo,
                branch,
                remote,
                remote_url,
                expected_head,
                opts.timeout,
            ) {
                Ok(plan) => plan.preview(),
                Err(reason) => format!("(dry-run) would be refused: {reason}"),
            },
        );
    }
    batch::run(
        opts,
        log,
        "publish-project",
        &targets,
        |repo| {
            project_publish::publish_project(
                repo,
                branch,
                remote,
                remote_url,
                expected_head,
                opts.timeout,
            )
        },
        |_| true,
    )
}

/// Delete one branch from its remote, named in the tracking spelling the interface shows.
pub(crate) fn delete_remote_branch(
    opts: &Invocation,
    log: &Log,
    name: &str,
    expected_remote_oid: &str,
) -> i32 {
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(opts, &targets, |repo| {
            match remote_branch_delete::resolve_remote_branch(
                Path::new(&repo.path),
                name,
                expected_remote_oid,
                opts.timeout,
            ) {
                Ok(target) => target.preview(),
                Err(reason) => format!("(dry-run) would be refused: {reason}"),
            }
        });
    }
    batch::run(
        opts,
        log,
        "delete-remote-branch",
        &targets,
        |repo| {
            remote_branch_delete::delete_remote_branch(
                repo,
                name,
                expected_remote_oid,
                opts.timeout,
            )
        },
        |_| true,
    )
}

/// Fetch from every configured remote of one repository.
pub(crate) fn fetch_all_remotes(opts: &Invocation, log: &Log) -> i32 {
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(opts, &targets, |repo| {
            let remotes = query::names(Path::new(&repo.path));
            if remotes.is_empty() {
                "(dry-run) no remotes configured".to_string()
            } else {
                format!("(dry-run) would fetch from {}", remotes.join(", "))
            }
        });
    }
    batch::run(
        opts,
        log,
        "fetch-all",
        &targets,
        |repo| fetch_all::fetch_all_remotes(repo, opts.timeout),
        |_| true,
    )
}

/// Record by hand whether the selected repositories may be pushed to.
pub(crate) fn push_access(opts: &Invocation, log: &Log, access_value: PushAccess) -> i32 {
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(opts, &targets, |_| match access_value {
            PushAccess::Unknown => "(dry-run) would clear the recorded push access".to_string(),
            _ => format!(
                "(dry-run) would record push access = {}",
                access_value.as_str()
            ),
        });
    }
    batch::run(
        opts,
        log,
        "push-access",
        &targets,
        |repo| access::set(repo, access_value),
        |_| true,
    )
}
