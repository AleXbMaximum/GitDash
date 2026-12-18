//! Fetch every configured remote through one pinned tracking namespace each.

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::features::remotes::privacy;
use crate::features::remotes::query;
use crate::git;
use std::path::Path;

/// Fetch from every configured remote of one repository.
///
/// A loop over the remotes rather than `git fetch --all`, and that is the whole design:
/// `--all` takes no refspec, so `remote.<name>.fetch` decides where each remote's refs
/// land — the exact widening the batch fetch's empty refmap exists to prevent. One pinned
/// fetch per remote keeps every download inside `refs/remotes/<remote>/`, and it lets the
/// result name which remote failed instead of one opaque exit code.
pub fn fetch_all_remotes(repo: &Repo, timeout: u64) -> OpResult {
    let dir = Path::new(&repo.path);
    let remotes = query::names(dir);
    if remotes.is_empty() {
        return res(repo, Status::Nothing, "No remotes configured");
    }

    let mut failures: Vec<String> = Vec::new();
    let mut fetched = 0;
    for remote in &remotes {
        // A local upstream (remote ".") has nothing to download, exactly as the batch
        // fetch treats it.
        if remote == "." {
            continue;
        }
        let endpoints = match query::fetch_endpoints(dir, remote) {
            Ok(endpoints) => endpoints,
            Err(reason) => {
                failures.push(format!("{remote}: {reason}"));
                continue;
            }
        };
        let refspec = format!("+refs/heads/*:refs/remotes/{remote}/*");
        let out = git::command::run_timeout(
            dir,
            &[
                "fetch",
                "--prune",
                "--no-tags",
                "--no-prune-tags",
                "--recurse-submodules=no",
                "--refmap=",
                "--quiet",
                "--",
                remote,
                &refspec,
            ],
            timeout,
        );
        if out.ok() {
            fetched += 1;
        } else {
            failures.push(format!(
                "{remote}: {}",
                privacy::failure_reason_within_endpoints(
                    &out,
                    endpoints.iter().map(String::as_str),
                    timeout,
                )
            ));
        }
    }

    if failures.is_empty() {
        return res(
            repo,
            Status::Fetched,
            format!(
                "Fetched from {fetched} remote{}",
                if fetched == 1 { "" } else { "s" }
            ),
        )
        .count(fetched);
    }
    // Some remotes answering and others not is the ordinary case for a fork plus an
    // upstream you have no credentials for, so a partial round reports both halves rather
    // than throwing the successful ones away.
    let status = if fetched > 0 {
        Status::Manual
    } else {
        Status::Failed
    };
    res(
        repo,
        status,
        format!(
            "Fetched from {fetched} of {} remotes — {}",
            remotes.len(),
            failures.join("; ")
        ),
    )
    .count(fetched)
}

#[cfg(test)]
mod tests {
    use super::fetch_all_remotes;
    use crate::domain::operation::Status;
    use crate::features::remotes::command::test_support::{fixture, repo_at, sh};
    #[test]
    fn fetching_every_remote_keeps_each_one_inside_its_own_tracking_namespace() {
        let (root, down) = fixture("fetch-all");
        // A second remote, sharing the same upstream repository so it can be reached
        let up = root.join("up.git");
        sh(&down, &["remote", "add", "mirror", up.to_str().unwrap()]);
        // Repository config that would widen where a plain `fetch --all` puts refs
        sh(
            &down,
            &[
                "config",
                "remote.mirror.fetch",
                "+refs/heads/*:refs/heads/*",
            ],
        );
        sh(&down, &["branch", "feature"]);
        sh(&down, &["push", "-q", "origin", "feature"]);

        let result = fetch_all_remotes(&repo_at(&down), 60);
        assert_eq!(result.status, Status::Fetched, "{}", result.message);
        assert!(result.message.contains("2 remotes"), "{}", result.message);
        // Each remote's refs landed under its own tracking namespace, and the config that
        // asked for refs/heads/* was ignored
        sh(
            &down,
            &["rev-parse", "--verify", "refs/remotes/mirror/main"],
        );
        assert_eq!(
            sh(
                &down,
                &["for-each-ref", "--format=%(refname)", "refs/heads"]
            ),
            "refs/heads/feature\nrefs/heads/main",
            "a widened remote.<name>.fetch must not write into refs/heads"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
