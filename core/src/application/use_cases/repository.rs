//! Repository-page use cases: detail, diff, show, stash, history, and worktrees.
//!
//! All of them take the fast path — rev-parse the given path directly, with no walk of the
//! tree and no network.

use crate::application::execution;
use crate::application::request::Invocation;
use crate::application::{presentation::emit, targeting as targets};
use crate::domain::operation::{OpResult, Status};
use crate::features::changes::query::diff as change_diff;
use crate::features::fleet::probe as fleet_probe;
use crate::features::history::{command as history_op, query as history_query};
use crate::features::stash::{command as stash_op, query as stash_query};
use crate::features::worktrees::{command as worktree_op, query as worktree_query};
use crate::support::json::Obj;
use crate::support::log::Log;

pub fn detail(opts: &Invocation, path: &str, graph_limit: usize) -> i32 {
    match targets::probe_one(opts, path) {
        Some(r) => match fleet_probe::reviewed_changes(std::path::Path::new(&r.path)).and_then(
            |(changes, identity)| {
                history_query::detail::to_json(&r, graph_limit, changes, identity)
            },
        ) {
            Ok(json) => {
                println!("{json}");
                0
            }
            Err(error) => {
                eprintln!("Couldn't read repository details for {}: {error}", r.path);
                1
            }
        },
        None => not_a_repo(path),
    }
}

pub fn diff(opts: &Invocation, path: &str, options: &change_diff::Opts) -> i32 {
    match targets::probe_one(opts, path) {
        Some(r) => match change_diff::to_json(&r, options) {
            Ok(json) => {
                println!("{json}");
                0
            }
            Err(error) => {
                eprintln!("Couldn't read repository diff for {}: {error}", r.path);
                1
            }
        },
        None => not_a_repo(path),
    }
}

pub fn show(opts: &Invocation, path: &str, sha: &str) -> i32 {
    match targets::probe_one(opts, path) {
        Some(r) => match history_query::show::to_json(&r, sha) {
            Some(json) => {
                println!("{json}");
                0
            }
            None => {
                println!(
                    "{}",
                    Obj::new()
                        .s("error", &format!("No commit named {sha}"))
                        .done()
                );
                1
            }
        },
        None => not_a_repo(path),
    }
}

pub fn history(
    opts: &Invocation,
    log: &Log,
    op: &history_op::Op,
    hopts: &history_op::HistoryOpts,
) -> i32 {
    // CLI finalization enforces this too; the check stays for programmatic Invocation callers
    if opts.repos.len() != 1 {
        eprintln!(
            "history operations work on one repository at a time: pass exactly one --repo <path>"
        );
        return 2;
    }
    let Some(repo) = targets::probe_one(opts, &opts.repos[0]) else {
        eprintln!("Not a git repository: {}", opts.repos[0]);
        return 1;
    };

    // The preview sentence comes from the very describe the operations sit beside, so the
    // dry run and the real run cannot drift apart — the same arrangement stash has
    if opts.dry_run {
        let r = OpResult::new(
            &repo.path,
            &repo.rel,
            Status::Manual,
            format!("(dry-run) would {}", history_op::describe(&repo, op, hopts)),
        );
        emit::single(opts, &r);
        return 0;
    }

    let r = history_op::run(&repo, op, hopts);
    execution::record(log, "history", &r);
    emit::single(opts, &r);
    i32::from(r.failed())
}

pub fn worktrees(opts: &Invocation, path: &str) -> i32 {
    match targets::probe_one(opts, path) {
        Some(r) => {
            println!("{}", worktree_query::to_json(&r));
            0
        }
        None => not_a_repo(path),
    }
}

pub fn worktree(
    opts: &Invocation,
    log: &Log,
    op: &worktree_op::Op,
    wopts: &worktree_op::WorktreeOpts,
) -> i32 {
    // CLI finalization enforces this too; the check stays for programmatic Invocation callers
    if opts.repos.len() != 1 {
        eprintln!(
            "work-tree operations work on one repository at a time: pass exactly one --repo <path>"
        );
        return 2;
    }
    let Some(repo) = targets::probe_one(opts, &opts.repos[0]) else {
        eprintln!("Not a git repository: {}", opts.repos[0]);
        return 1;
    };

    // The preview sentence comes from the describe the operations sit beside, so the dry run
    // and the real run cannot drift apart — the arrangement history and stash both have
    if opts.dry_run {
        let r = OpResult::new(
            &repo.path,
            &repo.rel,
            Status::Manual,
            format!(
                "(dry-run) would {}",
                worktree_op::describe(std::path::Path::new(&repo.path), op, wopts)
            ),
        );
        emit::single(opts, &r);
        return 0;
    }

    let r = worktree_op::run(&repo, op, wopts);
    execution::record(log, "worktree", &r);
    emit::single(opts, &r);
    i32::from(r.failed())
}

pub fn stash(opts: &Invocation, log: &Log, sopts: &stash_op::Opts) -> i32 {
    if opts.repos.len() != 1 {
        eprintln!("--stash works on one repository at a time: pass exactly one --repo <path>");
        return 2;
    }
    let Some(repo) = targets::probe_one(opts, &opts.repos[0]) else {
        eprintln!("Not a git repository: {}", opts.repos[0]);
        return 1;
    };

    if sopts.action == stash_op::Action::List {
        println!("{}", stash_query::list_json(&repo));
        return 0;
    }

    // -n matters most of all for stash: drop is the one operation in the whole tool that
    // genuinely loses data, and the person dry-running it is the last person who can afford
    // for the words "dry run" to be a lie. So the target is computed by **the very same
    // resolve the real path uses**, not by a second copy of the wording — when there were
    // two copies, the dry run said "this will be refused" while the real run deleted the
    // stash.
    if opts.dry_run {
        let (status, verb) = match stash_op::describe(std::path::Path::new(&repo.path), sopts) {
            Ok(verb) => (Status::Manual, verb),
            // Being refused is a dry-run result too, and it has to be shown honestly as
            // failed
            Err(e) => (Status::Failed, format!("refuse: {e}")),
        };
        let r = OpResult::new(
            &repo.path,
            &repo.rel,
            status,
            format!("(dry-run) would {verb}"),
        );
        emit::single(opts, &r);
        return i32::from(status == Status::Failed);
    }

    let r = stash_op::mutate(&repo, sopts);
    execution::record(log, "stash", &r);
    emit::single(opts, &r);
    i32::from(r.failed())
}

/// Word for word identical to the bash version — the GUI displays this error field
fn not_a_repo(path: &str) -> i32 {
    println!(
        "{}",
        Obj::new()
            .s("error", &format!("Not a git repository: {path}"))
            .done()
    );
    1
}
