use super::{HistoryOpts, Op};
use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

pub(super) fn guard_identity(repo: &Repo, op: &Op, opts: &HistoryOpts) -> Option<OpResult> {
    let dir = Path::new(&repo.path);
    if let Some(expected) = &opts.expected_target {
        let target = match op {
            Op::Merge(target) | Op::Rebase(target) => target,
            _ => {
                return Some(res(
                    repo,
                    Status::Failed,
                    "an expected target only applies to merge or rebase",
                ))
            }
        };
        let actual = match git::rev::resolve_commit(dir, target) {
            Ok(actual) => actual,
            Err(reason) => {
                return Some(res(
                    repo,
                    Status::Failed,
                    format!("couldn't verify the confirmed target {target}: {reason}"),
                ));
            }
        };
        if &actual != expected {
            return Some(res(
                repo,
                Status::Manual,
                format!("Stopped: {target} moved after confirmation; refresh and confirm again"),
            ));
        }
    }
    if opts.expected_branch.is_some()
        || opts.expected_upstream.is_some()
        || opts.expected_head.is_some()
    {
        let actual = match checkout_identity(dir) {
            Ok(actual) => actual,
            Err(reason) => {
                return Some(res(
                    repo,
                    Status::Failed,
                    format!("couldn't verify the confirmed checkout: {reason}"),
                ));
            }
        };
        if let Some(result) = compare_confirmed_checkout(repo, opts, &actual) {
            return Some(result);
        }
    }
    None
}

#[derive(PartialEq, Eq)]
pub(super) struct CheckoutIdentity {
    pub(super) branch: Option<String>,
    pub(super) upstream: Option<String>,
    pub(super) head: String,
}

pub(super) fn checkout_identity(dir: &Path) -> Result<CheckoutIdentity, String> {
    let (branch, head) = status_checkout(dir)?;
    let upstream = if let Some(branch) = branch.as_deref() {
        let pattern = format!("refs/heads/{branch}");
        let out = git::command::run(dir, &["for-each-ref", "--format=%(upstream)", &pattern]);
        if !out.ok() {
            return Err(out.err_reason());
        }
        let value = out.text();
        (!value.is_empty()).then(|| value.to_string())
    } else {
        None
    };
    let after = status_checkout(dir)?;
    if (branch.as_ref(), &head) != (after.0.as_ref(), &after.1) {
        return Err(
            "the checked-out branch or HEAD changed while its identity was being read".to_string(),
        );
    }
    Ok(CheckoutIdentity {
        branch: after.0,
        upstream,
        head: after.1,
    })
}

fn status_checkout(dir: &Path) -> Result<(Option<String>, String), String> {
    let out = git::command::run(
        dir,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--no-ahead-behind",
            "--untracked-files=no",
        ],
    );
    if !out.ok() {
        return Err(out.err_reason());
    }
    let mut branch = None;
    let mut head = None;
    for line in out.lines() {
        if let Some(value) = line.strip_prefix("# branch.oid ") {
            if value != "(initial)" {
                head = Some(value.to_string());
            }
        } else if let Some(value) = line.strip_prefix("# branch.head ") {
            if value != "(detached)" {
                branch = Some(value.to_string());
            }
        }
    }
    let head = head.ok_or_else(|| "git status did not report a current commit".to_string())?;
    Ok((branch, head))
}

fn compare_confirmed_checkout(
    repo: &Repo,
    opts: &HistoryOpts,
    actual: &CheckoutIdentity,
) -> Option<OpResult> {
    if let Some(expected) = &opts.expected_branch {
        match actual.branch.as_deref() {
            None if expected == "HEAD" => {}
            None => {
                return Some(res(
                    repo,
                    Status::Manual,
                    format!(
                        "Stopped: HEAD no longer names the confirmed branch {expected}; refresh and confirm again"
                    ),
                ));
            }
            Some(branch) if branch != expected => {
                return Some(res(
                    repo,
                    Status::Manual,
                    format!(
                        "Stopped: the checked-out branch changed from {expected} to {branch}; refresh and confirm again"
                    ),
                ));
            }
            Some(_) => {}
        }
    }
    if let Some(expected) = &opts.expected_upstream {
        match actual.upstream.as_deref() {
            None => {
                return Some(res(
                    repo,
                    Status::Manual,
                    format!(
                        "Stopped: the confirmed upstream {expected} is no longer configured; refresh and confirm again"
                    ),
                ));
            }
            Some(upstream) if upstream != expected => {
                return Some(res(
                    repo,
                    Status::Manual,
                    format!(
                        "Stopped: the upstream changed from {expected} to {upstream}; refresh and confirm again"
                    ),
                ));
            }
            Some(_) => {}
        }
    }
    if opts
        .expected_head
        .as_deref()
        .is_some_and(|expected| actual.head != expected)
    {
        return Some(res(
            repo,
            Status::Manual,
            "Stopped: the current branch gained or lost commits after confirmation; refresh and confirm again",
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{init, opts, repo_at, scratch, sh, text};
    use super::super::Op;
    use super::*;
    use crate::domain::operation::Status;

    #[test]
    fn a_confirmed_checkout_identity_stops_after_the_branch_changes() {
        let root = scratch("guard");
        init(&root);
        sh(&root, &["remote", "add", "origin", "."]);
        sh(&root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        sh(&root, &["branch", "--set-upstream-to=origin/main", "main"]);

        let mut repo = repo_at(&root);
        repo.upstream = "origin/main".to_string();
        let confirmed = text(&root, &["rev-parse", "HEAD"]);
        let op = Op::Merge("origin/main".to_string());
        let mut opts = opts();
        opts.expected_branch = Some("main".to_string());
        opts.expected_upstream = Some("refs/remotes/origin/main".to_string());
        opts.expected_head = Some(confirmed.clone());
        opts.expected_target = Some(confirmed.clone());
        assert!(guard_identity(&repo, &op, &opts).is_none());

        sh(&root, &["switch", "-q", "-c", "other"]);
        let stopped = guard_identity(&repo, &op, &opts).expect("the stale confirmation must stop");
        assert_eq!(stopped.status, Status::Manual);
        assert!(stopped.message.contains("changed from main to other"));

        sh(&root, &["switch", "-q", "main"]);
        sh(&root, &["commit", "--allow-empty", "-qm", "local moved"]);
        let stopped = guard_identity(&repo, &op, &opts).expect("a moved HEAD must stop");
        assert_eq!(stopped.status, Status::Manual);
        assert!(stopped.message.contains("gained or lost commits"));

        opts.expected_head = Some(text(&root, &["rev-parse", "HEAD"]));
        sh(&root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        let stopped = guard_identity(&repo, &op, &opts).expect("a moved target must stop");
        assert_eq!(stopped.status, Status::Manual);
        assert!(stopped.message.contains("origin/main moved"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The question named a branch; the checkout is on another one at the same commit.
    #[test]
    fn every_operation_on_the_branch_stops_once_another_one_is_checked_out() {
        let root = scratch("guard-branch");
        init(&root);
        let repo = repo_at(&root);
        let head = text(&root, &["rev-parse", "HEAD"]);
        sh(&root, &["switch", "-q", "-c", "other"]);
        let mut opts = opts();
        opts.expected_branch = Some("main".to_string());
        for op in [
            Op::Merge(head.clone()),
            Op::Rebase(head.clone()),
            Op::Reset(head.clone()),
            Op::CherryPick(head.clone()),
            Op::Revert(head.clone()),
        ] {
            let stopped = super::super::run(&repo, &op, &opts);
            assert_eq!(stopped.status, Status::Manual, "{op:?}");
            assert!(
                stopped.message.contains("changed from main to other"),
                "{op:?}: {}",
                stopped.message
            );
        }
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// "Undo last commit" resets to the parent of the commit it saw. One made since would go too.
    #[test]
    fn a_reset_stops_when_a_commit_was_made_after_confirmation() {
        let root = scratch("guard-reset");
        init(&root);
        let parent = text(&root, &["rev-parse", "HEAD"]);
        sh(&root, &["commit", "--allow-empty", "-qm", "undo me"]);

        let repo = repo_at(&root);
        let undo = Op::Reset(parent);
        let mut opts = opts();
        opts.expected_head = Some(text(&root, &["rev-parse", "HEAD"]));
        assert!(guard_identity(&repo, &undo, &opts).is_none());

        sh(&root, &["commit", "--allow-empty", "-qm", "made elsewhere"]);
        let stopped = guard_identity(&repo, &undo, &opts).expect("a newer commit must stop it");
        assert_eq!(stopped.status, Status::Manual);
        assert!(stopped.message.contains("gained or lost commits"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
