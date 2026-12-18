//! Exact-OID deletion of one branch from one configured remote.

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::Repo;
use crate::features::remotes::command::access;
use crate::features::remotes::model::{short_oid, RemoteRefExpectation};
use crate::features::remotes::privacy;
use crate::features::remotes::query;
use crate::git;
use std::path::Path;

/// One remote branch bound to the OID shown by its confirmation.
pub struct RemoteBranchDeletePlan {
    pub remote: String,
    pub branch: String,
    pub destination_ref: String,
    pub expected_remote_oid: String,
    push_endpoint: String,
}

impl RemoteBranchDeletePlan {
    pub fn preview(&self) -> String {
        format!(
            "(dry-run) would delete {} at {} from {} (local branches untouched)",
            self.branch,
            short_oid(&self.expected_remote_oid),
            self.remote
        )
    }
}

pub fn resolve_remote_branch(
    dir: &Path,
    spelled: &str,
    expected_remote_oid: &str,
    timeout: u64,
) -> Result<RemoteBranchDeletePlan, String> {
    let mut names = query::names(dir);
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    for remote in &names {
        let Some(branch) = spelled.strip_prefix(&format!("{remote}/")) else {
            continue;
        };
        let destination_ref = format!("refs/heads/{branch}");
        if branch.is_empty()
            || branch == "HEAD"
            || !git::command::run(dir, &["check-ref-format", destination_ref.as_str()]).ok()
        {
            continue;
        }
        let push_endpoint = query::single_push_endpoint(dir, remote)?;
        let actual = query::branch_oid_at_push_endpoint(dir, &push_endpoint, branch, timeout)?;
        match actual {
            Some(actual) if actual == expected_remote_oid => {
                return Ok(RemoteBranchDeletePlan {
                    remote: remote.clone(),
                    branch: branch.to_string(),
                    destination_ref,
                    expected_remote_oid: expected_remote_oid.to_string(),
                    push_endpoint,
                })
            }
            Some(actual) => {
                return Err(format!(
                    "remote branch {spelled} moved to {}, not confirmed {}",
                    short_oid(&actual),
                    short_oid(expected_remote_oid)
                ))
            }
            None => return Err(format!("Remote branch {spelled} no longer exists")),
        }
    }
    Err(format!("No configured remote matches branch {spelled}"))
}

pub fn delete_remote_branch(
    repo: &Repo,
    spelled: &str,
    expected_remote_oid: &str,
    timeout: u64,
) -> OpResult {
    delete_after_recheck(repo, spelled, expected_remote_oid, timeout, || {})
}

fn delete_after_recheck<F>(
    repo: &Repo,
    spelled: &str,
    expected_remote_oid: &str,
    timeout: u64,
    before_push: F,
) -> OpResult
where
    F: FnOnce(),
{
    let dir = Path::new(&repo.path);
    let initial = match resolve_remote_branch(dir, spelled, expected_remote_oid, timeout) {
        Ok(target) => target,
        Err(reason) => return res(repo, Status::Failed, reason),
    };
    // Repeat the network-backed check immediately before push. The explicit server-side lease
    // still decides the race if another writer moves the branch after this read.
    let target = match resolve_remote_branch(dir, spelled, &initial.expected_remote_oid, timeout) {
        Ok(target) => target,
        Err(reason) => return res(repo, Status::Failed, reason),
    };
    if target.push_endpoint != initial.push_endpoint {
        return res(
            repo,
            Status::Failed,
            format!(
                "Remote {} changed destination during deletion preflight; nothing was deleted",
                target.remote
            ),
        );
    }
    let refspec = format!(":{}", target.destination_ref);
    let expectation = RemoteRefExpectation::Exact(target.expected_remote_oid.clone());
    let lease = expectation.lease(&target.destination_ref);
    let args = [
        "push",
        "--no-follow-tags",
        "--recurse-submodules=no",
        lease.as_str(),
        "--",
        target.push_endpoint.as_str(),
        refspec.as_str(),
    ];
    before_push();
    let out = git::command::run_timeout(dir, &args, timeout);
    if !out.ok() {
        if access::permission_refused(&out) {
            access::remember(dir, repo, &target.remote, PushAccess::Readonly);
            return res(
                repo,
                Status::Readonly,
                format!(
                    "{} refused the deletion: no push permission (recorded read-only)",
                    target.remote
                ),
            );
        }
        return privacy::scrub_result(
            res(
                repo,
                Status::Failed,
                format!(
                    "delete compare-and-stop failed: {}",
                    privacy::failure_reason(&out, &target.push_endpoint)
                ),
            )
            .git_says(&out.stderr),
            &target.push_endpoint,
        );
    }

    match query::branch_oid_at_push_endpoint(dir, &target.push_endpoint, &target.branch, timeout) {
        Ok(None) => {}
        Ok(Some(actual)) => {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Delete returned success, but remote branch {} is now at {}",
                    target.branch,
                    short_oid(&actual)
                ),
            )
        }
        Err(reason) => {
            return res(
                repo,
                Status::Failed,
                format!("Delete returned success, but could not be verified: {reason}"),
            )
        }
    }

    match query::single_push_endpoint(dir, &target.remote) {
        Ok(endpoint) if endpoint == target.push_endpoint => {}
        Ok(_) => {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Deleted the confirmed branch, but remote {} changed destination before verification",
                    target.remote
                ),
            )
        }
        Err(reason) => {
            return res(
                repo,
                Status::Failed,
                format!("Deleted the confirmed branch, but could not verify it: {reason}"),
            )
        }
    };

    // A named push normally removes its matching tracking ref. If it remains, remove only the
    // exact stale value confirmed for deletion; a concurrent fetch/update is never erased.
    let tracking_ref = format!("refs/remotes/{}/{}", target.remote, target.branch);
    if git::rev::exists(dir, &tracking_ref) {
        let cleanup = git::command::run(
            dir,
            &[
                "update-ref",
                "-d",
                tracking_ref.as_str(),
                target.expected_remote_oid.as_str(),
            ],
        );
        if !cleanup.ok() {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Deleted {} from {}, but its local tracking ref changed and was retained",
                    target.branch, target.remote
                ),
            );
        }
    }
    access::remember(dir, repo, &target.remote, PushAccess::Writable);
    res(
        repo,
        Status::Deleted,
        format!(
            "Deleted {} at {} from {} — local branches are untouched",
            target.branch,
            short_oid(&target.expected_remote_oid),
            target.remote
        ),
    )
    .head_oid(&target.expected_remote_oid)
}

#[cfg(test)]
mod tests {
    use super::{delete_after_recheck, delete_remote_branch, resolve_remote_branch};
    use crate::domain::operation::Status;
    use crate::features::remotes::command::test_support::{
        fixture, install_pre_push_hook, repo_at, sh,
    };

    #[test]
    fn delete_remote_branch_removes_only_the_confirmed_ref_and_leaves_local_branches() {
        let (root, down) = fixture("delete");
        sh(&down, &["branch", "feature"]);
        sh(&down, &["push", "-q", "origin", "feature"]);
        let expected = sh(&down, &["rev-parse", "refs/remotes/origin/feature"]);

        let target = resolve_remote_branch(&down, "origin/feature", &expected, 60).unwrap();
        assert_eq!(target.remote, "origin");
        assert_eq!(target.branch, "feature");

        let result = delete_remote_branch(&repo_at(&down), "origin/feature", &expected, 60);
        assert_eq!(result.status, Status::Deleted, "{}", result.message);
        assert_eq!(
            sh(
                &down,
                &["ls-remote", "--heads", "origin", "refs/heads/feature"]
            ),
            ""
        );
        sh(&down, &["rev-parse", "--verify", "refs/heads/feature"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_lease_preserves_a_remote_branch_advanced_after_preflight() {
        let (root, down) = fixture("delete-race");
        sh(&down, &["branch", "feature"]);
        sh(&down, &["push", "-q", "origin", "feature"]);
        let expected = sh(&down, &["rev-parse", "refs/remotes/origin/feature"]);
        std::fs::write(down.join("racer.txt"), "racer\n").unwrap();
        sh(&down, &["add", "--", "racer.txt"]);
        sh(&down, &["commit", "-qm", "racer object"]);
        let racer = sh(&down, &["rev-parse", "HEAD"]);
        sh(&down, &["push", "-q", "origin", "HEAD:refs/heads/racer"]);
        let bare = root.join("up.git");
        install_pre_push_hook(
            &down,
            &format!(
                "git --git-dir='{}' update-ref refs/heads/feature {} {}",
                bare.display(),
                racer,
                expected
            ),
        );

        let result = delete_remote_branch(&repo_at(&down), "origin/feature", &expected, 60);
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert_eq!(
            sh(
                &down,
                &["ls-remote", "--heads", "origin", "refs/heads/feature"]
            )
            .split_whitespace()
            .next(),
            Some(racer.as_str()),
            "the concurrently advanced remote branch must survive the stale delete"
        );
        sh(&down, &["rev-parse", "--verify", "refs/heads/feature"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_uses_the_rechecked_endpoint_when_remote_config_changes_before_spawn() {
        let (root, down) = fixture("delete-endpoint-race");
        sh(&down, &["branch", "feature"]);
        sh(&down, &["push", "-q", "origin", "feature"]);
        let expected = sh(&down, &["rev-parse", "refs/remotes/origin/feature"]);
        let reviewed = root.join("up.git");
        let redirected = root.join("redirected.git");
        std::fs::create_dir_all(&redirected).unwrap();
        sh(&redirected, &["init", "-q", "--bare", "-b", "main"]);
        sh(
            &down,
            &[
                "push",
                "-q",
                "--",
                redirected.to_str().unwrap(),
                "feature:refs/heads/feature",
            ],
        );

        let result = delete_after_recheck(&repo_at(&down), "origin/feature", &expected, 60, || {
            sh(
                &down,
                &[
                    "config",
                    "remote.origin.pushurl",
                    redirected.to_str().unwrap(),
                ],
            );
        });

        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result.message.contains("changed destination"),
            "{}",
            result.message
        );
        assert_eq!(
            sh(
                &down,
                &[
                    "ls-remote",
                    "--heads",
                    "--",
                    reviewed.to_str().unwrap(),
                    "refs/heads/feature",
                ],
            ),
            "",
            "the reviewed endpoint must lose the confirmed branch"
        );
        assert_eq!(
            sh(
                &down,
                &[
                    "ls-remote",
                    "--heads",
                    "--",
                    redirected.to_str().unwrap(),
                    "refs/heads/feature",
                ],
            )
            .split_whitespace()
            .next(),
            Some(expected.as_str()),
            "the concurrently configured endpoint must remain untouched"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
