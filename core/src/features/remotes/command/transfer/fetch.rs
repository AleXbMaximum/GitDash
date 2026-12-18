use super::super::access;
use super::{counts, upstream_gone, CountsError, Ctx};
use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Reason, Status};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::Repo;
use crate::features::remotes::privacy;
use crate::features::remotes::query;
use crate::git;
use std::path::Path;

/// Fetch once for several work trees of one repository, all tracking one remote.
///
/// The first member fetches; the rest report from the refs that fetch just brought in.
/// Remote-tracking refs live in the **shared** `.git`, so the one transfer really is every
/// member's transfer — running it again per tree opens identical connections to the same
/// host, which is exactly the pressure `--net-jobs` caps the batch to avoid. Whose directory
/// the fetch runs in is immaterial for the same reason: the remote's address comes from the
/// config every tree shares.
///
/// The caller groups by `Repo::family_root` **and** remote name, so "one remote" holds by
/// construction here. When the fetch fails, that one failure is every member's result —
/// reporting the others as anything else would claim a transfer that never happened.
pub fn fetch_family(repos: &[&Repo], ctx: &Ctx) -> Vec<OpResult> {
    let Some(leader) = repos.first() else {
        return Vec::new();
    };
    let dir = Path::new(&leader.path);
    let remote = &leader.upstream_remote;

    if let Some(failure) = do_fetch(dir, remote, repos, ctx.timeout) {
        // One fetch serves the whole family, so its failure is every member's — with the
        // same transcript and the same reason, because it is the same command.
        return repos
            .iter()
            .map(|repo| {
                privacy::scrub_result(
                    failure.describe(res(repo, Status::Failed, failure.message.clone())),
                    &repo.remote_url,
                )
            })
            .collect();
    }
    let mut probe_available = true;
    let mut out = Vec::with_capacity(repos.len());
    for repo in repos {
        out.push(report_fetched(repo, ctx, &mut probe_available));
    }
    out
}

/// The state a fetch has just established, as one repository's result.
///
/// `probe_available` is one opportunity shared by every report from the same fetch. Trees
/// that cannot currently make a fast-forward push or already know their access leave it for
/// the next sibling; the first eligible tree consumes it because the answer lands in the
/// config they share.
fn report_fetched(repo: &Repo, ctx: &Ctx, probe_available: &mut bool) -> OpResult {
    let dir = Path::new(&repo.path);
    let remote = &repo.upstream_remote;

    let (ahead, behind) = match counts(dir, &repo.upstream_local_ref) {
        Ok(counts) => counts,
        Err(CountsError::MissingUpstream) => return upstream_gone(repo),
        Err(CountsError::Failed(reason)) => {
            return res(
                repo,
                Status::Failed,
                format!("couldn't compare HEAD with {}: {reason}", repo.upstream),
            );
        }
    };

    let should_probe = *probe_available
        && ctx.push_access_probe
        && ahead > 0
        && behind == 0
        && repo.push_access == PushAccess::Unknown;
    let learned = if should_probe {
        *probe_available = false;
        let found = access::probe(dir, remote, &repo.upstream_remote_ref, ctx.timeout);
        access::remember(dir, repo, remote, found);
        found
    } else {
        PushAccess::Unknown
    };

    let msg = if behind > 0 && ahead > 0 {
        format!("History diverged (local +{ahead} / remote +{behind}) — choose Merge or Rebase")
    } else if behind > 0 {
        format!("{behind} new commit(s) on the remote to pull")
    } else if ahead > 0 {
        format!("Up to date ({ahead} local commit(s) to push)")
    } else {
        "Up to date".to_string()
    };
    // Say so at the moment it is learned. Otherwise the only trace of a repository being
    // taken out of every future batch push is a badge appearing after the rescan, with
    // nothing to connect it to the fetch that decided it.
    let msg = if learned == PushAccess::Readonly {
        format!("{msg} — read-only, so batch pushes will leave it alone")
    } else {
        msg
    };
    res(repo, Status::Fetched, msg).count(behind)
}

/// Why a fetch did not happen, in the shape a result needs.
///
/// A bare message was not enough: an auth failure is the most common way a fetch fails and
/// the one where the advice is the whole answer, and neither it nor git's own words could
/// reach the caller through a `String`.
pub(super) struct FetchFailure {
    pub(super) message: String,
    /// Absent when the engine refused before running git — there is no transcript of a
    /// command that never ran, and inventing one would put words in git's mouth.
    said: Option<String>,
    reason: Option<Reason>,
}

impl FetchFailure {
    /// The engine's own refusal, before git was asked anything.
    fn refused(reason: String) -> Self {
        FetchFailure {
            message: format!("fetch refused: {reason}"),
            said: None,
            reason: None,
        }
    }

    /// Attach what this failure knows to a result the caller has worded.
    pub(super) fn describe(&self, result: OpResult) -> OpResult {
        let result = match &self.said {
            Some(text) => result.git_says(text),
            None => result,
        };
        match self.reason {
            Some(reason) => result.because(reason),
            None => result,
        }
    }
}

pub(super) fn do_fetch(
    dir: &Path,
    remote: &str,
    repos: &[&Repo],
    timeout: u64,
) -> Option<FetchFailure> {
    let refspecs = match fetch_refspecs(dir, remote, repos) {
        Ok(refspecs) => refspecs,
        Err(reason) => return Some(FetchFailure::refused(reason)),
    };
    if remote == "." {
        return None;
    }
    let endpoints = match query::fetch_endpoints(dir, remote) {
        Ok(endpoints) => endpoints,
        Err(reason) => return Some(FetchFailure::refused(reason)),
    };

    // A destination on the command-line refspec does not by itself disable
    // `remote.*.fetch`; the empty refmap is what keeps those configured destinations out.
    let mut args = vec![
        "fetch".to_string(),
        "--prune".to_string(),
        "--no-tags".to_string(),
        "--no-prune-tags".to_string(),
        "--recurse-submodules=no".to_string(),
        "--refmap=".to_string(),
        "--quiet".to_string(),
        "--".to_string(),
        remote.to_string(),
    ];
    args.extend(refspecs);
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    let out = git::command::run_timeout(dir, &args, timeout);
    if out.ok() {
        return None;
    }
    let endpoint_refs = endpoints.iter().map(String::as_str).collect::<Vec<_>>();
    Some(FetchFailure {
        message: format!(
            "fetch failed: {}",
            privacy::failure_reason_within_endpoints(&out, endpoint_refs.iter().copied(), timeout)
        ),
        said: Some(privacy::scrub_text_for_endpoints(
            &out.stderr,
            endpoint_refs.iter().copied(),
        )),
        reason: super::classify(&out),
    })
}

fn fetch_refspecs(dir: &Path, remote: &str, repos: &[&Repo]) -> Result<Vec<String>, String> {
    if repos.is_empty() {
        return Err("no repository supplied an upstream mapping".to_string());
    }

    let mut refspecs = Vec::new();
    for repo in repos {
        if repo.upstream_remote != remote {
            return Err(format!(
                "{} now names remote {}, not {remote}",
                repo.branch, repo.upstream_remote
            ));
        }
        if !exact_ref(dir, &repo.upstream_remote_ref)? {
            return Err(format!(
                "{} has malformed remote ref {}",
                repo.branch, repo.upstream_remote_ref
            ));
        }

        if remote == "." {
            if repo.upstream_local_ref != repo.upstream_remote_ref {
                return Err(format!(
                    "{} maps local remote . from {} to {}, rather than the same local branch",
                    repo.branch, repo.upstream_remote_ref, repo.upstream_local_ref
                ));
            }
            continue;
        }

        if !exact_ref(dir, &repo.upstream_local_ref)? {
            return Err(format!(
                "{} has malformed local upstream ref {}",
                repo.branch, repo.upstream_local_ref
            ));
        }
        let Some(branch) = repo.upstream_remote_ref.strip_prefix("refs/heads/") else {
            return Err(format!(
                "{} tracks {}, which is not a remote branch",
                repo.branch, repo.upstream_remote_ref
            ));
        };
        let remote_namespace = format!("refs/remotes/{remote}/");
        let Some(local_prefix) = repo.upstream_local_ref.strip_suffix(branch) else {
            return Err(format!(
                "{} rewrites remote branch {} to unrelated local ref {}",
                repo.branch, repo.upstream_remote_ref, repo.upstream_local_ref
            ));
        };
        if branch.is_empty()
            || !local_prefix.ends_with('/')
            || !local_prefix.starts_with(&remote_namespace)
        {
            return Err(format!(
                "{} maps {} outside remote {remote}'s tracking namespace",
                repo.branch, repo.upstream_local_ref
            ));
        }
        let destination_probe = format!("{local_prefix}gitdash-fetch-probe");
        if !exact_ref(dir, &destination_probe)? {
            return Err(format!(
                "{} has unsafe remote-tracking prefix {local_prefix}",
                repo.branch
            ));
        }

        let refspec = format!("+refs/heads/*:{local_prefix}*");
        if !refspecs.contains(&refspec) {
            refspecs.push(refspec);
        }
    }
    Ok(refspecs)
}

fn exact_ref(dir: &Path, name: &str) -> Result<bool, String> {
    if !name.starts_with("refs/") {
        return Ok(false);
    }
    let out = git::command::run(dir, &["check-ref-format", name]);
    if out.ok() {
        Ok(true)
    } else if out.code == 1 {
        Ok(false)
    } else {
        Err(format!(
            "couldn't validate upstream ref {name}: {}",
            out.err_reason()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{commit, ctx, git_text, repo_at, sh, PullFixture};
    use super::*;
    use crate::domain::operation::Status;
    use crate::domain::push_access::PushAccess;
    use crate::git;

    #[test]
    fn repository_fetch_config_cannot_widen_or_prune_the_safe_fetch() {
        let fx = PullFixture::new("safe-fetch-config");
        sh(&fx.down, &["tag", "local-only"]);
        sh(&fx.down, &["branch", "victim"]);
        let victim_before = git_text(&fx.down, &["rev-parse", "refs/heads/victim"]);
        sh(&fx.up, &["tag", "remote-only"]);
        fx.upstream_commit("remote.txt", "remote\n");
        sh(&fx.down, &["config", "fetch.pruneTags", "true"]);
        sh(&fx.down, &["config", "remote.origin.tagOpt", "--tags"]);
        sh(
            &fx.down,
            &[
                "config",
                "--add",
                "remote.origin.fetch",
                "+refs/tags/*:refs/tags/*",
            ],
        );
        sh(
            &fx.down,
            &[
                "config",
                "--add",
                "remote.origin.fetch",
                "+refs/heads/main:refs/heads/victim",
            ],
        );

        let result = fetch_family(&[&fx.repo()], &ctx()).remove(0);

        assert_eq!(result.status, Status::Fetched);
        assert_eq!(result.count, 1);
        assert!(
            git::command::run(&fx.down, &["show-ref", "--verify", "refs/tags/local-only"]).ok()
        );
        assert!(
            !git::command::run(&fx.down, &["show-ref", "--verify", "refs/tags/remote-only"]).ok()
        );
        assert_eq!(
            git_text(&fx.down, &["rev-parse", "refs/heads/victim"]),
            victim_before
        );
    }

    #[test]
    fn malformed_tracking_destination_is_refused_before_fetch() {
        let fx = PullFixture::new("fetch-unsafe-destination");
        fx.upstream_commit("remote.txt", "remote\n");
        let tracking_before = git_text(&fx.down, &["rev-parse", "refs/remotes/origin/main"]);
        let mut repo = fx.repo();
        repo.upstream_local_ref = "refs/heads/victim".to_string();

        let result = fetch_family(&[&repo], &ctx()).remove(0);

        assert_eq!(result.status, Status::Failed);
        assert!(result.message.contains("fetch refused"));
        assert_eq!(
            git_text(&fx.down, &["rev-parse", "refs/remotes/origin/main"]),
            tracking_before,
            "an unsafe mapping must stop before any ref is fetched"
        );
    }

    #[test]
    fn deleted_upstream_is_pruned_only_from_the_tracking_namespace() {
        let fx = PullFixture::new("fetch-pruned-upstream");
        sh(&fx.up, &["update-ref", "-d", "refs/heads/main"]);

        let result = fetch_family(&[&fx.repo()], &ctx()).remove(0);

        assert_eq!(result.status, Status::Manual);
        assert!(!git::command::run(
            &fx.down,
            &["show-ref", "--verify", "refs/remotes/origin/main"]
        )
        .ok());
    }

    #[test]
    fn a_local_dot_upstream_needs_no_fetch_mapping() {
        let fx = PullFixture::new("fetch-local-upstream");
        sh(&fx.down, &["branch", "local-upstream"]);
        sh(&fx.down, &["config", "branch.main.remote", "."]);
        sh(
            &fx.down,
            &["config", "branch.main.merge", "refs/heads/local-upstream"],
        );
        let mut repo = fx.repo();
        repo.upstream = "local-upstream".to_string();
        repo.upstream_local_ref = "refs/heads/local-upstream".to_string();
        repo.upstream_remote = ".".to_string();
        repo.upstream_remote_ref = "refs/heads/local-upstream".to_string();

        let result = fetch_family(&[&repo], &ctx()).remove(0);

        assert_eq!(result.status, Status::Fetched);
        assert_eq!(result.message, "Up to date");
    }

    #[test]
    fn mirror_config_cannot_hide_a_successful_exact_push_access_probe() {
        let fx = PullFixture::new("no-mirror-probe");
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local commit"]);
        sh(&fx.down, &["config", "remote.origin.mirror", "true"]);
        let mut probe_ctx = ctx();
        probe_ctx.push_access_probe = true;

        let result = fetch_family(&[&fx.repo()], &probe_ctx).remove(0);

        assert_eq!(result.status, Status::Fetched);
        assert_eq!(
            git_text(
                &fx.down,
                &["config", "--get", &PushAccess::config_key("origin")]
            ),
            "writable",
            "the dry-run must ask about the pinned branch rather than fail on mirror expansion"
        );
    }

    #[test]
    fn slash_remote_and_branch_names_derive_one_safe_tracking_refspec() {
        let fx = PullFixture::new("slash-fetch-refspec");
        let mut repo = fx.repo();
        repo.upstream_local_ref = "refs/remotes/team/origin/feature/safe-fetch".to_string();
        repo.upstream_remote = "team/origin".to_string();
        repo.upstream_remote_ref = "refs/heads/feature/safe-fetch".to_string();

        assert_eq!(
            fetch_refspecs(&fx.down, "team/origin", &[&repo]).unwrap(),
            vec!["+refs/heads/*:refs/remotes/team/origin/*"]
        );
    }

    #[test]
    fn one_fetch_serves_every_work_tree_of_the_repository() {
        let root = std::env::temp_dir().join(format!("gitdash-ff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let up = root.join("up");
        std::fs::create_dir_all(&up).unwrap();
        sh(&up, &["init", "-q", "-b", "main"]);
        sh(&up, &["config", "user.email", "t@example.com"]);
        sh(&up, &["config", "user.name", "t"]);
        commit(&up, "seed.txt");

        sh(&root, &["clone", "-q", &up.display().to_string(), "down"]);
        let down = root.join("down");
        sh(&down, &["config", "user.email", "t@example.com"]);
        sh(&down, &["config", "user.name", "t"]);
        let wt = root.join("wt");
        sh(
            &down,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "side",
                &wt.display().to_string(),
            ],
        );
        sh(&wt, &["branch", "--set-upstream-to=origin/main", "side"]);

        // News arrives upstream after the clone, so both trees are exactly one behind.
        commit(&up, "news.txt");

        let main_repo = repo_at(&down, "", "origin/main");
        let wt_repo = repo_at(&wt, &down.display().to_string(), "origin/main");
        let results = fetch_family(&[&main_repo, &wt_repo], &ctx());

        assert_eq!(results.len(), 2, "every member answers for itself");
        for r in &results {
            assert_eq!(
                (r.status, r.count),
                (Status::Fetched, 1),
                "{}: expected the news to be visible from both trees after the one fetch — \
                 got '{}'",
                r.rel,
                r.message
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_diverged_tree_leaves_the_family_probe_for_an_ahead_only_sibling() {
        let fx = PullFixture::new("family-probe-after-divergence");
        sh(&fx.up, &["branch", "side"]);
        sh(&fx.down, &["fetch", "-q", "origin"]);
        let wt = fx.root.join("wt");
        sh(
            &fx.down,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "side-local",
                &wt.display().to_string(),
                "origin/side",
            ],
        );
        sh(
            &wt,
            &["branch", "--set-upstream-to=origin/side", "side-local"],
        );
        commit(&wt, "side-local.txt");
        commit(&fx.down, "main-local.txt");
        fx.upstream_commit("main-remote.txt", "remote\n");

        let main_repo = fx.repo();
        let mut wt_repo = repo_at(&wt, &fx.down.display().to_string(), "origin/side");
        wt_repo.branch = "side-local".to_string();
        let mut probe_ctx = ctx();
        probe_ctx.push_access_probe = true;

        let results = fetch_family(&[&main_repo, &wt_repo], &probe_ctx);

        assert_eq!(
            results[0].message,
            "History diverged (local +1 / remote +1) — choose Merge or Rebase"
        );
        assert!(results[1].message.contains("1 local commit(s) to push"));
        assert_eq!(
            git_text(
                &fx.down,
                &["config", "--get", &PushAccess::config_key("origin")]
            ),
            "writable",
            "a non-fast-forward dry-run cannot answer the access question, so divergence \
             must leave the one probe for an ahead-only sibling"
        );
    }

    #[test]
    fn a_failed_family_fetch_is_every_members_failure() {
        let root = std::env::temp_dir().join(format!("gitdash-ffail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let a = root.join("a");
        std::fs::create_dir_all(&a).unwrap();
        sh(&a, &["init", "-q", "-b", "main"]);
        sh(&a, &["config", "user.email", "t@example.com"]);
        sh(&a, &["config", "user.name", "t"]);
        commit(&a, "seed.txt");

        // A remote name nothing is registered under: the fetch fails locally, no network.
        let one = repo_at(&a, "", "nosuch/main");
        let two = repo_at(&a, "", "nosuch/other");
        let results = fetch_family(&[&one, &two], &ctx());

        assert_eq!(results.len(), 2);
        assert!(
            results.iter().all(|r| r.status == Status::Failed),
            "leader and follower alike: {:?}",
            results
                .iter()
                .map(|r| r.message.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            results[0].message, results[1].message,
            "one transfer, one story — two different failure texts would read as two attempts"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
