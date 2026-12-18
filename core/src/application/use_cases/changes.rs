//! Change-writing use cases: stage and commit.

use crate::application::execution::{self, batch};
use crate::application::request::{DiscardConfirmation, Invocation};
use crate::application::targeting;
use crate::domain::operation::{OpResult, Status};
use crate::features::changes::command as change_command;
use crate::features::changes::discard::recovery as discard_recovery;
use crate::features::changes::discard::{
    contract as discard_contract, operation as discard_command,
};
use crate::support::log::Log;

pub(crate) fn commit(
    opts: &Invocation,
    log: &Log,
    message: &str,
    stage: &change_command::StageOpts,
    how: &change_command::CommitOpts,
) -> i32 {
    if opts.repos.is_empty() {
        eprintln!("--commit / --amend need at least one --repo <path>");
        return 2;
    }
    // Mirrored from the parser the way the history and work-tree guards are, so the floor
    // holds for a programmatic caller too — and so the dry run cannot preview a fan-out the
    // real run would refuse.
    if how.amend && opts.repos.len() != 1 {
        eprintln!("--amend rewrites a branch tip: pass exactly one --repo <path>");
        return 2;
    }
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(opts, &targets, |repo| {
            let staged = if stage.all {
                "stage everything and ".to_string()
            } else if stage.all_if_empty {
                "keep existing staged changes, or stage everything if there are none, and "
                    .to_string()
            } else if !stage.stage.is_empty() {
                format!("stage {} path(s) and ", stage.stage.len())
            } else {
                String::new()
            };
            let verb = if how.amend {
                if message.trim().is_empty() {
                    "amend the last commit, keeping its message"
                } else {
                    "amend the last commit with the new message"
                }
            } else {
                "commit"
            };
            let signoff = if how.signoff {
                " and a Signed-off-by trailer"
            } else {
                ""
            };
            format!(
                "(dry-run) would {staged}{verb} ({} staged file(s) right now){signoff}",
                repo.staged
            )
        });
    }
    batch::run(
        opts,
        log,
        "commit",
        &targets,
        |repo| change_command::commit(repo, message, stage, how, opts.timeout),
        |_| true,
    )
}

pub(crate) fn stage(opts: &Invocation, log: &Log, options: &change_command::StageOpts) -> i32 {
    if opts.repos.is_empty() {
        eprintln!("--stage / --unstage need at least one --repo <path>");
        return 2;
    }
    let targets = targeting::resolve(opts).into_targets();
    if opts.dry_run {
        return batch::preview(opts, &targets, |_| {
            let mut parts = Vec::new();
            if options.all {
                parts.push("stage all changes".to_string());
            }
            if options.all_if_empty {
                parts.push("stage all changes only if none are already staged".to_string());
            }
            if !options.stage.is_empty() {
                parts.push(format!("stage {} path(s)", options.stage.len()));
            }
            if !options.unstage.is_empty() {
                parts.push(format!("unstage {} path(s)", options.unstage.len()));
            }
            format!("(dry-run) would {}", parts.join(", "))
        });
    }
    batch::run(
        opts,
        log,
        "stage",
        &targets,
        |repo| change_command::stage(repo, options),
        |_| true,
    )
}

pub(crate) fn discard(
    opts: &Invocation,
    log: &Log,
    paths: &[String],
    confirmation: Option<&DiscardConfirmation>,
) -> i32 {
    run_discard(opts, log, |repo| {
        if opts.dry_run || confirmation.is_none() {
            discard_command::plan(repo, paths)
        } else {
            let confirmation = confirmation.expect("checked discard confirmation");
            discard_command::apply(repo, paths, &confirmation.token, confirmation.recovery_mode)
        }
    })
}

pub(crate) fn undo_discard(
    opts: &Invocation,
    log: &Log,
    recovery_id: &str,
    confirmation_token: Option<&str>,
) -> i32 {
    run_discard(opts, log, |repo| {
        if opts.dry_run || confirmation_token.is_none() {
            discard_command::undo_plan(repo, recovery_id)
        } else {
            discard_command::undo(repo, recovery_id, confirmation_token.unwrap_or_default())
        }
    })
}

pub(crate) fn list_discard_recoveries(opts: &Invocation) -> i32 {
    if opts.repos.len() != 1 {
        eprintln!(
            "--list-discard-recoveries works on one repository: pass exactly one --repo <path>"
        );
        return 2;
    }
    let Some(repo) = targeting::probe_one(opts, &opts.repos[0]) else {
        eprintln!("Not a git repository: {}", opts.repos[0]);
        return 1;
    };
    match discard_recovery::inventory(&repo) {
        Ok(inventory) => {
            println!("{}", inventory.to_json());
            0
        }
        Err(reason) => {
            eprintln!("{reason}");
            1
        }
    }
}

pub(crate) fn drop_discard_recovery(
    opts: &Invocation,
    log: &Log,
    recovery_id: &str,
    expected_recovery_oid: &str,
) -> i32 {
    if opts.repos.len() != 1 {
        eprintln!(
            "--drop-discard-recovery works on one repository: pass exactly one --repo <path>"
        );
        return 2;
    }
    let Some(repo) = targeting::probe_one(opts, &opts.repos[0]) else {
        eprintln!("Not a git repository: {}", opts.repos[0]);
        return 1;
    };
    let result =
        discard_recovery::drop_recovery(&repo, recovery_id, expected_recovery_oid, !opts.dry_run);
    println!("{}", result.to_json());
    if matches!(
        result.status,
        discard_contract::DiscardRecoveryDropStatus::Dropped
    ) {
        let receipt = OpResult::new(&repo.path, &repo.rel, Status::Updated, &result.message);
        execution::record(log, "drop-discard-recovery", &receipt);
    }
    i32::from(result.failed())
}

fn run_discard(
    opts: &Invocation,
    log: &Log,
    act: impl FnOnce(&crate::domain::repository::Repo) -> discard_contract::DiscardOperationResult,
) -> i32 {
    // Mirrored from parser validation so programmatic callers cannot fan a destructive action
    // out across a repository set.
    if opts.repos.len() != 1 {
        eprintln!(
            "discard and undo work on one repository at a time: pass exactly one --repo <path>"
        );
        return 2;
    }
    let Some(repo) = targeting::probe_one(opts, &opts.repos[0]) else {
        eprintln!("Not a git repository: {}", opts.repos[0]);
        return 1;
    };
    let result = act(&repo);
    if opts.json {
        println!("{}", result.to_json());
    } else if result.confirmation_token.is_empty() {
        println!("{}", result.message);
    } else {
        println!(
            "{}\nconfirmation token: {}",
            result.message, result.confirmation_token
        );
    }

    if !matches!(result.status, discard_contract::DiscardStatus::Ready) {
        let status = if result.failed() {
            Status::Failed
        } else {
            Status::Updated
        };
        let receipt = OpResult::new(&repo.path, &repo.rel, status, &result.message);
        execution::record(log, result.operation.as_str(), &receipt);
    }
    i32::from(result.failed())
}
