//! Identity-bound first publication of one local branch to one configured remote.

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::Repo;
use crate::features::remotes::command::access;
use crate::features::remotes::command::tracking_ref;
use crate::features::remotes::model::{short_oid, RemoteRefExpectation};
use crate::features::remotes::privacy;
use crate::features::remotes::query;
use crate::git;
use std::path::Path;

/// The exact branch publication confirmed by the caller.
pub struct PublishPlan {
    pub remote: String,
    pub branch: String,
    pub destination_ref: String,
    pub expected_local_oid: String,
    pub expected_remote: RemoteRefExpectation,
    push_endpoint: String,
}

impl PublishPlan {
    pub fn preview(&self) -> String {
        format!(
            "(dry-run) would publish {} at {} to {} while the remote branch is {}, then set upstream",
            self.branch,
            short_oid(&self.expected_local_oid),
            self.remote,
            self.expected_remote.describe()
        )
    }
}

pub fn resolve_publish(
    dir: &Path,
    name: &str,
    remote: Option<&str>,
    expected_local_oid: &str,
    expected_remote: &RemoteRefExpectation,
    timeout: u64,
) -> Result<PublishPlan, String> {
    let local_ref = format!("refs/heads/{name}");
    if name.is_empty()
        || name == "HEAD"
        || !git::command::run(dir, &["check-ref-format", local_ref.as_str()]).ok()
    {
        return Err(format!("{name:?} is not a valid local branch name"));
    }
    let actual_local = git::rev::resolve_commit(dir, &local_ref)
        .map_err(|_| format!("No local branch named {name}"))?;
    if actual_local != expected_local_oid {
        return Err(format!(
            "{name} moved to {}, not confirmed {}",
            short_oid(&actual_local),
            short_oid(expected_local_oid)
        ));
    }
    require_no_upstream_configuration(dir, name)?;

    let names = query::names(dir);
    let remote = match remote {
        Some(remote) if names.iter().any(|name| name == remote) => remote.to_string(),
        Some(remote) => return Err(format!("No remote named {remote}")),
        None => match names.as_slice() {
            [] => return Err("No remotes configured".to_string()),
            [only] => only.clone(),
            _ => {
                return Err(format!(
                    "Several remotes ({}) — name one with --to-remote",
                    names.join(", ")
                ))
            }
        },
    };

    if let RemoteRefExpectation::Exact(remote_oid) = expected_remote {
        if remote_oid != expected_local_oid {
            return Err(format!(
                "first publication can only recover an exact prior push at {}; remote expectation was {}",
                short_oid(expected_local_oid),
                short_oid(remote_oid)
            ));
        }
    }
    let push_endpoint = query::single_push_endpoint(dir, &remote)?;
    let actual_remote = query::branch_oid_at_push_endpoint(dir, &push_endpoint, name, timeout)?;
    require_remote_state(name, expected_remote, actual_remote.as_deref())?;

    Ok(PublishPlan {
        remote,
        branch: name.to_string(),
        destination_ref: format!("refs/heads/{name}"),
        expected_local_oid: expected_local_oid.to_string(),
        expected_remote: expected_remote.clone(),
        push_endpoint,
    })
}

fn require_no_upstream_configuration(dir: &Path, branch: &str) -> Result<(), String> {
    for suffix in ["remote", "merge"] {
        let key = format!("branch.{branch}.{suffix}");
        let configured = git::command::run(dir, &["config", "--get", &key]);
        if configured.ok() && !configured.text().trim().is_empty() {
            return Err(format!(
                "{branch} already has upstream configuration ({key}) — use Push"
            ));
        }
    }
    Ok(())
}

fn require_remote_state(
    branch: &str,
    expected: &RemoteRefExpectation,
    actual: Option<&str>,
) -> Result<(), String> {
    match (expected, actual) {
        (RemoteRefExpectation::Absent, None) => Ok(()),
        (RemoteRefExpectation::Exact(expected), Some(actual)) if expected == actual => Ok(()),
        (RemoteRefExpectation::Absent, Some(actual)) => Err(format!(
            "remote branch {branch} already exists at {}; refresh before publishing",
            short_oid(actual)
        )),
        (RemoteRefExpectation::Exact(expected), Some(actual)) => Err(format!(
            "remote branch {branch} moved to {}, not confirmed {}",
            short_oid(actual),
            short_oid(expected)
        )),
        (RemoteRefExpectation::Exact(expected), None) => Err(format!(
            "remote branch {branch} disappeared from confirmed {}",
            short_oid(expected)
        )),
    }
}

pub fn publish(
    repo: &Repo,
    name: &str,
    remote: Option<&str>,
    expected_local_oid: &str,
    expected_remote: &RemoteRefExpectation,
    timeout: u64,
) -> OpResult {
    publish_after_recheck(
        repo,
        name,
        remote,
        expected_local_oid,
        expected_remote,
        timeout,
        || {},
    )
}

fn publish_after_recheck<F>(
    repo: &Repo,
    name: &str,
    remote: Option<&str>,
    expected_local_oid: &str,
    expected_remote: &RemoteRefExpectation,
    timeout: u64,
    before_push: F,
) -> OpResult
where
    F: FnOnce(),
{
    let dir = Path::new(&repo.path);
    let initial = match resolve_publish(
        dir,
        name,
        remote,
        expected_local_oid,
        expected_remote,
        timeout,
    ) {
        Ok(plan) => plan,
        Err(reason) => return res(repo, Status::Failed, reason),
    };
    // The network read above can be slow. Repeat the complete identity check immediately before
    // spawning push; the explicit expected-old lease remains the final server-side guard.
    let plan = match resolve_publish(
        dir,
        name,
        Some(&initial.remote),
        expected_local_oid,
        expected_remote,
        timeout,
    ) {
        Ok(plan) => plan,
        Err(reason) => return res(repo, Status::Failed, reason),
    };
    if plan.push_endpoint != initial.push_endpoint {
        return res(
            repo,
            Status::Failed,
            format!(
                "Remote {} changed destination during publication preflight; nothing was pushed",
                plan.remote
            ),
        );
    }
    let refspec = format!("{}:{}", plan.expected_local_oid, plan.destination_ref);
    let lease = plan.expected_remote.lease(&plan.destination_ref);
    let args = [
        "push",
        "--no-follow-tags",
        "--recurse-submodules=no",
        lease.as_str(),
        "--",
        plan.push_endpoint.as_str(),
        refspec.as_str(),
    ];
    before_push();
    let out = git::command::run_timeout(dir, &args, timeout);
    if !out.ok() {
        if access::permission_refused(&out) {
            access::remember(dir, repo, &plan.remote, PushAccess::Readonly);
            return res(
                repo,
                Status::Readonly,
                format!(
                    "{} refused the publish: no push permission (recorded read-only)",
                    plan.remote
                ),
            );
        }
        return privacy::scrub_result(
            res(
                repo,
                Status::Failed,
                format!(
                    "publish compare-and-stop failed: {}",
                    privacy::failure_reason(&out, &plan.push_endpoint)
                ),
            )
            .git_says(&out.stderr),
            &plan.push_endpoint,
        );
    }

    match query::branch_oid_at_push_endpoint(dir, &plan.push_endpoint, &plan.branch, timeout) {
        Ok(Some(oid)) if oid == plan.expected_local_oid => {}
        Ok(Some(oid)) => {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Push returned success, but remote {} is at {}, not confirmed {}",
                    plan.branch,
                    short_oid(&oid),
                    short_oid(&plan.expected_local_oid)
                ),
            )
        }
        Ok(None) => {
            return res(
                repo,
                Status::Failed,
                "Push returned success, but the remote branch is absent",
            )
        }
        Err(reason) => {
            return res(
                repo,
                Status::Failed,
                format!("Push returned success, but could not be verified: {reason}"),
            )
        }
    }

    match query::single_push_endpoint(dir, &plan.remote) {
        Ok(endpoint) if endpoint == plan.push_endpoint => {}
        Ok(_) => {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Published the confirmed commit, but remote {} changed destination before verification; refresh before retrying",
                    plan.remote
                ),
            )
        }
        Err(reason) => {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Published the confirmed commit, but its destination could not be verified ({reason})"
                ),
            )
        }
    };

    let actual_local = git::rev::resolve_commit(dir, &format!("refs/heads/{}", plan.branch));
    if actual_local.as_deref() != Ok(plan.expected_local_oid.as_str()) {
        return res(
            repo,
            Status::Failed,
            format!(
                "Published the confirmed commit, but local branch {} moved before upstream setup",
                plan.branch
            ),
        );
    }
    if let Err(reason) = require_no_upstream_configuration(dir, &plan.branch) {
        return res(
            repo,
            Status::Failed,
            format!(
                "Published the confirmed commit, but {reason}; the concurrent configuration was preserved"
            ),
        );
    }
    let upstream = format!("{}/{}", plan.remote, plan.branch);
    let upstream_ref =
        match tracking_ref::record(dir, &plan.remote, &plan.branch, &plan.expected_local_oid) {
            Ok(reference) => reference,
            Err(reason) => {
                return res(
                    repo,
                    Status::Failed,
                    format!("Published the confirmed commit, but {reason}"),
                )
            }
        };
    let set_upstream = git::command::run(
        dir,
        &[
            "branch",
            "--set-upstream-to",
            upstream_ref.as_str(),
            "--",
            plan.branch.as_str(),
        ],
    );
    if !set_upstream.ok() {
        return res(
            repo,
            Status::Failed,
            format!(
                "Published the confirmed commit, but could not set upstream {upstream}: {}",
                set_upstream.err_reason()
            ),
        );
    }
    for (suffix, expected) in [
        ("remote", plan.remote.as_str()),
        ("merge", plan.destination_ref.as_str()),
    ] {
        let key = format!("branch.{}.{suffix}", plan.branch);
        let configured = git::command::run(dir, &["config", "--get", &key]);
        if !configured.ok() || configured.text() != expected {
            return res(
                repo,
                Status::Failed,
                format!(
                    "Published the confirmed commit, but upstream configuration {key} did not remain at the verified value"
                ),
            );
        }
    }
    access::remember(dir, repo, &plan.remote, PushAccess::Writable);
    res(
        repo,
        Status::Pushed,
        format!(
            "Published {} at {} to {} — it now tracks {}",
            plan.branch,
            short_oid(&plan.expected_local_oid),
            plan.remote,
            upstream
        ),
    )
    .head_oid(&plan.expected_local_oid)
}

#[cfg(test)]
mod tests {
    use super::{publish, publish_after_recheck, resolve_publish};
    use crate::domain::operation::Status;
    use crate::domain::push_access::PushAccess;
    use crate::features::remotes::command::test_support::{
        fixture, install_pre_push_hook, repo_at, sh,
    };
    use crate::features::remotes::model::RemoteRefExpectation;

    #[test]
    fn publish_pushes_the_confirmed_oid_and_sets_its_upstream() {
        let (root, down) = fixture("publish");
        sh(&down, &["branch", "feature"]);
        let head = sh(&down, &["rev-parse", "refs/heads/feature"]);

        let result = publish(
            &repo_at(&down),
            "feature",
            None,
            &head,
            &RemoteRefExpectation::Absent,
            60,
        );
        assert_eq!(result.status, Status::Pushed, "{}", result.message);
        assert_eq!(
            sh(&down, &["config", "--get", "branch.feature.remote"]),
            "origin"
        );
        assert_eq!(
            sh(&down, &["rev-parse", "refs/remotes/origin/feature"]),
            head
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Publishing to a remote other than the upstream's learns about that remote alone: its
    /// refusal is recorded against it, and the row's own upstream keeps no verdict.
    #[test]
    fn a_publish_refusal_is_recorded_against_the_remote_that_refused() {
        let (root, down) = fixture("publish-refused-elsewhere");
        let ro = root.join("ro.git");
        std::fs::create_dir_all(&ro).unwrap();
        sh(&ro, &["init", "-q", "--bare", "-b", "main"]);
        let hook = ro.join("hooks/pre-receive");
        std::fs::write(
            &hook,
            "#!/bin/sh\necho 'GitLab: You are not allowed to push code to this project.' >&2\nexit 1\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        sh(&down, &["remote", "add", "ro", ro.to_str().unwrap()]);
        sh(&down, &["branch", "feature"]);
        let head = sh(&down, &["rev-parse", "refs/heads/feature"]);
        let mut repo = repo_at(&down);
        repo.upstream_remote = "origin".to_string();

        let result = publish(
            &repo,
            "feature",
            Some("ro"),
            &head,
            &RemoteRefExpectation::Absent,
            60,
        );

        assert_eq!(result.status, Status::Readonly, "{}", result.message);
        assert_eq!(
            sh(&down, &["config", "--get", &PushAccess::config_key("ro")]),
            "readonly"
        );
        assert!(
            !crate::git::command::run(
                &down,
                &["config", "--get", &PushAccess::config_key("origin")]
            )
            .ok(),
            "the upstream remote was not the one that answered"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_refuses_tracking_local_movement_and_a_different_remote_oid() {
        let (root, down) = fixture("publish-refusals");
        let main = sh(&down, &["rev-parse", "main"]);
        let tracking = resolve_publish(
            &down,
            "main",
            None,
            &main,
            &RemoteRefExpectation::Exact(main.clone()),
            60,
        )
        .err()
        .unwrap();
        assert!(tracking.contains("upstream configuration"), "{tracking}");

        sh(&down, &["branch", "feature"]);
        let confirmed = sh(&down, &["rev-parse", "feature"]);
        std::fs::write(down.join("later.txt"), "later\n").unwrap();
        sh(&down, &["add", "--", "later.txt"]);
        sh(&down, &["commit", "-qm", "later"]);
        sh(&down, &["branch", "-f", "feature", "HEAD"]);
        let moved = resolve_publish(
            &down,
            "feature",
            None,
            &confirmed,
            &RemoteRefExpectation::Absent,
            60,
        )
        .err()
        .unwrap();
        assert!(moved.contains("moved"), "{moved}");

        sh(&down, &["push", "-q", "origin", "feature"]);
        let actual_remote = sh(&down, &["rev-parse", "refs/remotes/origin/feature"]);
        let held = resolve_publish(
            &down,
            "feature",
            None,
            &actual_remote,
            &RemoteRefExpectation::Absent,
            60,
        )
        .err()
        .unwrap();
        assert!(held.contains("already exists"), "{held}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_lease_refuses_a_remote_branch_created_after_preflight() {
        let (root, down) = fixture("publish-race");
        sh(&down, &["branch", "feature"]);
        let expected = sh(&down, &["rev-parse", "feature"]);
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
                "0".repeat(racer.len())
            ),
        );

        let result = publish(
            &repo_at(&down),
            "feature",
            Some("origin"),
            &expected,
            &RemoteRefExpectation::Absent,
            60,
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert_eq!(
            sh(
                &down,
                &["ls-remote", "--heads", "origin", "refs/heads/feature"]
            )
            .split_whitespace()
            .next(),
            Some(racer.as_str()),
            "the concurrent remote commit must survive the rejected lease"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_preserves_upstream_configuration_created_during_the_push() {
        let (root, down) = fixture("publish-upstream-race");
        sh(&down, &["branch", "feature"]);
        let expected = sh(&down, &["rev-parse", "feature"]);
        install_pre_push_hook(
            &down,
            "git config branch.feature.remote concurrent\ngit config branch.feature.merge refs/heads/concurrent",
        );

        let result = publish(
            &repo_at(&down),
            "feature",
            Some("origin"),
            &expected,
            &RemoteRefExpectation::Absent,
            60,
        );

        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result
                .message
                .contains("concurrent configuration was preserved"),
            "{}",
            result.message
        );
        assert_eq!(
            sh(&down, &["config", "--get", "branch.feature.remote"]),
            "concurrent"
        );
        assert_eq!(
            sh(
                &down,
                &["ls-remote", "--heads", "origin", "refs/heads/feature"]
            )
            .split_whitespace()
            .next(),
            Some(expected.as_str()),
            "the branch was published, but GitDash must not overwrite the later local configuration"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn publish_uses_the_rechecked_endpoint_when_remote_config_changes_before_spawn() {
        let (root, down) = fixture("publish-endpoint-race");
        sh(&down, &["branch", "feature"]);
        let expected = sh(&down, &["rev-parse", "feature"]);
        let reviewed = root.join("up.git");
        let redirected = root.join("redirected.git");
        std::fs::create_dir_all(&redirected).unwrap();
        sh(&redirected, &["init", "-q", "--bare", "-b", "main"]);

        let result = publish_after_recheck(
            &repo_at(&down),
            "feature",
            Some("origin"),
            &expected,
            &RemoteRefExpectation::Absent,
            60,
            || {
                sh(
                    &down,
                    &[
                        "config",
                        "remote.origin.pushurl",
                        redirected.to_str().unwrap(),
                    ],
                );
            },
        );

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
            )
            .split_whitespace()
            .next(),
            Some(expected.as_str()),
            "the reviewed endpoint must receive the exact commit"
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
            ),
            "",
            "the concurrently configured endpoint must remain untouched"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
