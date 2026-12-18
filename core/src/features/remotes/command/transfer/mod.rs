//! The four actions that deal with the remote: pull / push / sync / fetch.

mod autostash;
pub(crate) mod fetch;
#[cfg(test)]
mod fixture;
mod guard;

use super::access;
use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Reason, Status};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::Repo;
use crate::features::remotes::privacy;
use crate::git;
use std::collections::HashMap;
use std::path::Path;

pub(crate) struct Ctx {
    pub timeout: u64,
    pub auto_stash: bool,
    pub pull_dirty: bool,
    /// A direct pull checks the displayed state before fetching new upstream commits.
    pub fetch_before_pull: bool,
    /// Push even a clone recorded as read-only.
    ///
    /// Only ever set for a push aimed at one named repository. Pressing Push on a single
    /// row is itself the decision to try, and refusing it there would leave someone who has
    /// just been granted access with no way to say so — whereas a batch has no such intent
    /// behind any one of its members.
    pub push_read_only: bool,
    /// While fetching, settle the write access of repositories that are ahead-only and have
    /// no answer on record yet. See `access::probe`.
    pub push_access_probe: bool,
    /// Optional exact states carried by a read-first UI plan, keyed by resolved `Repo::path`.
    /// A guard must not let the confirmed write reach another checkout or commits that were
    /// not in the plan.
    ///
    /// A repository with a guard is not fetched again: the plan's own fetch is what the user
    /// confirmed, and the guard pins every name and both commits of it (`target` is the
    /// upstream commit). The pull fast-forwards to exactly that commit; the push sends exactly
    /// `head` without force, so a remote that moved since is refused by git itself — see
    /// `stale_plan_refusal`.
    pub expected_states: HashMap<String, RemoteGuard>,
}

#[derive(Clone, Debug)]
pub(crate) struct RemoteGuard {
    pub branch: String,
    pub upstream: String,
    pub remote: String,
    pub remote_ref: String,
    pub head: String,
    pub target: String,
}

impl Ctx {
    fn expected_for(&self, repo: &Repo) -> Result<Option<&RemoteGuard>, String> {
        if self.expected_states.is_empty() {
            return Ok(None);
        }
        self.expected_states
            .get(&repo.path)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "the confirmed plan has no exact state for the resolved repository {}",
                    repo.path
                )
            })
    }
}

enum CountsError {
    /// Fetch pruned the remote-tracking ref, or the branch no longer has that ref.
    MissingUpstream,
    /// Git could not produce a trustworthy pair of counts.
    Failed(String),
}

/// How many commits the local side is ahead of / behind the remote.
/// Computed purely locally from the current remote refs — fetch before calling it.
///
/// Missing refs, command failures, and malformed output stay distinct. Turning any of them
/// into zero would report the repository as synchronized and could strand the user's only
/// local commits.
fn counts(dir: &Path, upstream: &str) -> Result<(i64, i64), CountsError> {
    counts_between(dir, "HEAD", &resolve_upstream_commit(dir, upstream)?)
        .map_err(CountsError::Failed)
}

/// Pin an upstream ref to a commit, keeping "the ref is not there" distinct from "git failed".
/// Exit code 1 from `rev-parse -q --verify` is git's own way of saying the name did not resolve.
fn resolve_upstream_commit(dir: &Path, refname: &str) -> Result<String, CountsError> {
    let expression = format!("{refname}^{{commit}}");
    let resolved = git::command::run(
        dir,
        &[
            "rev-parse",
            "-q",
            "--verify",
            "--end-of-options",
            &expression,
        ],
    );
    if !resolved.ok() {
        return if resolved.code == 1 {
            Err(CountsError::MissingUpstream)
        } else {
            Err(CountsError::Failed(resolved.err_reason()))
        };
    }
    Ok(resolved.text().to_string())
}

/// Compare two pinned commits rather than movable symbolic refs.
fn counts_between(dir: &Path, local: &str, upstream: &str) -> Result<(i64, i64), String> {
    let range = format!("{local}...{upstream}");
    let out = git::command::run(dir, &["rev-list", "--left-right", "--count", &range]);
    if !out.ok() {
        return Err(out.err_reason());
    }
    parse_counts(out.text()).ok_or_else(|| "git returned an invalid ahead/behind count".to_string())
}

fn parse_counts(text: &str) -> Option<(i64, i64)> {
    let mut fields = text.split_whitespace();
    let ahead = fields.next()?.parse::<i64>().ok()?;
    let behind = fields.next()?.parse::<i64>().ok()?;
    if ahead < 0 || behind < 0 || fields.next().is_some() {
        return None;
    }
    Some((ahead, behind))
}

/// The one wording used when an upstream has vanished. manual rather than failed: nothing
/// is broken about the repository, it just needs the user to make a decision (re-point the
/// upstream, or push to recreate the remote branch).
fn upstream_gone(repo: &Repo) -> OpResult {
    res(
        repo,
        Status::Manual,
        format!(
            "Upstream {} is gone (deleted on the remote?) — local commits kept; re-point with git branch --set-upstream-to, or recreate it with git push -u",
            repo.upstream
        ),
    )
    .because(Reason::UpstreamGone)
}

/// Pull.
pub fn pull(repo: &Repo, ctx: &Ctx) -> OpResult {
    privacy::scrub_result(pull_unredacted(repo, ctx), &repo.remote_url)
}

fn pull_unredacted(repo: &Repo, ctx: &Ctx) -> OpResult {
    let dir = Path::new(&repo.path);
    let remote = &repo.upstream_remote;
    let expected = match guard::confirmed_plan(repo, ctx) {
        Ok(expected) => expected,
        Err(stop) => return stop,
    };

    // A confirmed plan has fetched already and pins the result — `Ctx::expected_states`.
    // Direct pulls bind the pre-fetch snapshot and allow the fetch to advance
    // the upstream tip. The local head and upstream configuration stay pinned.
    let expected = if ctx.fetch_before_pull {
        None
    } else {
        expected
    };
    if expected.is_none() {
        if let Some(failure) = fetch::do_fetch(dir, remote, &[repo], ctx.timeout) {
            return failure.describe(res(repo, Status::Failed, failure.message.clone()));
        }
    }

    let snapshot = match guard::RemoteSnapshot::capture(dir, repo, expected) {
        Ok(snapshot) => snapshot,
        Err(error) => return guard::snapshot_result(repo, error),
    };
    let (ahead, behind) = (snapshot.ahead, snapshot.behind);

    if behind == 0 {
        let msg = if ahead > 0 {
            format!("Up to date ({ahead} local commit(s) not pushed)")
        } else {
            "Up to date".to_string()
        };
        return res(repo, Status::Uptodate, msg);
    }
    if ahead > 0 {
        return res(
            repo,
            Status::Manual,
            format!(
                "Pull unavailable: history diverged (local +{ahead} / remote +{behind}); fast-forward is impossible. Choose Merge or Rebase."
            ),
        )
        // No transcript: the engine decided this from its own counts, and inventing one
        // would put words in git's mouth that git never said.
        .because(Reason::Diverged)
        .count(behind);
    }

    // The one status read feeds both arms, so it moves whole: splitting it would cost a
    // second `git status` and open a window between the question and the answer.
    let stashed_at = match autostash::prepare_working_tree(repo, dir, ctx, behind) {
        Ok(stashed_at) => stashed_at,
        Err(stop) => return stop,
    };

    if let Err(error) = snapshot.verify_before_change(dir) {
        return guarded_stop(repo, error, behind, stashed_at.as_deref());
    }

    // Repository configuration must not weaken either half of the selected policy.
    // merge.autoStash=true can lose the old staged state or return success after its restore
    // left conflicts; Git normally overwrites ignored untracked files when the target starts
    // tracking them. branch.<current>.mergeOptions can even add a strategy that turns
    // --ff-only into a merge commit. Disable those behaviours for the exact branch verified
    // above and let the same checkout preflight report only paths this fast-forward replaces.
    let merge_options = format!("branch.{}.mergeOptions", snapshot.branch);
    let merge = git::command::run_with_config(
        dir,
        &[(merge_options.as_str(), "")],
        &[
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-overwrite-ignore",
            &snapshot.upstream_oid,
        ],
    );
    if !merge.ok() {
        let safe_refusal = overwrite_refusal(&merge);
        if let Some(expected) = stashed_at.as_ref() {
            if let Err(error) = snapshot.verify_before_change(dir) {
                return guarded_stop(repo, error, behind, Some(expected));
            }
            return autostash::failed_merge_after_restore(
                repo,
                behind,
                safe_refusal,
                &merge.err_reason(),
                expected,
                autostash::restore_stash(dir, expected),
            );
        }
        if safe_refusal {
            return res(
                repo,
                Status::Manual,
                format!(
                    "Fast-forward safely stopped before overwriting local work: {}",
                    merge.err_reason()
                ),
            )
            .git_says(&merge.stderr)
            .because(Reason::Overwrite)
            .count(behind);
        }
        let mut failure = res(
            repo,
            Status::Failed,
            format!("fast-forward failed: {}", merge.err_reason()),
        )
        .git_says(&merge.stderr)
        .count(behind);
        // The one command in this module that writes the index, so the one that can be
        // held off by another process's lock. Recognizing it only on push — which never
        // touches the index — left the lock reason unreachable.
        if let Some(reason) = classify(&merge) {
            failure = failure.because(reason);
        }
        return failure;
    }

    if let Err(error) = snapshot.verify_after_fast_forward(dir) {
        return guarded_stop(repo, error, behind, stashed_at.as_deref());
    }

    if let Some(expected) = stashed_at {
        return autostash::successful_merge_after_restore(
            repo,
            behind,
            &expected,
            autostash::restore_stash(dir, &expected),
        );
    }

    res(
        repo,
        Status::Updated,
        format!("{}: pulled {behind} commit(s)", snapshot.branch),
    )
    .count(behind)
}

/// Push. Fetch first to get an accurate behind count, and refuse to push when the remote
/// has new commits — unless a confirmed plan already did (`Ctx::expected_states`).
/// skip_fetch exists for sync alone — its pull has just settled the remote refs.
pub fn push(repo: &Repo, ctx: &Ctx, skip_fetch: bool) -> OpResult {
    privacy::scrub_result(push_unredacted(repo, ctx, skip_fetch), &repo.remote_url)
}

fn push_unredacted(repo: &Repo, ctx: &Ctx, skip_fetch: bool) -> OpResult {
    let dir = Path::new(&repo.path);
    let remote = &repo.upstream_remote;
    let expected = match guard::confirmed_plan(repo, ctx) {
        Ok(expected) => expected,
        Err(stop) => return stop,
    };

    // Ahead of the fetch, deliberately: the point of the record is that a clone which
    // cannot be pushed to costs no network at all, every round, forever. The cached ahead
    // count is the right one to gate on — it is the same number the caller used to decide
    // this repository was worth pushing — and it keeps a read-only clone that is fully in
    // sync out of here, so sync can still report it as "Already in sync" rather than
    // announcing a restriction that changed nothing.
    if repo.ahead > 0 && repo.push_access == PushAccess::Readonly && !ctx.push_read_only {
        return read_only_skip(repo, repo.ahead);
    }

    if !skip_fetch && expected.is_none() {
        if let Some(failure) = fetch::do_fetch(dir, remote, &[repo], ctx.timeout) {
            return failure.describe(res(repo, Status::Failed, failure.message.clone()));
        }
    }

    let snapshot = match guard::RemoteSnapshot::capture(dir, repo, expected) {
        Ok(snapshot) => snapshot,
        Err(error) => return guard::snapshot_result(repo, error),
    };
    let (ahead, behind) = (snapshot.ahead, snapshot.behind);
    // The early cached gate saves the network round in the ordinary case. This fresh gate
    // closes the race where a fetch reveals an ahead-only state the scan did not know about:
    // stale counts must never turn Sync into an unapproved push from a read-only clone.
    if ahead > 0 && repo.push_access == PushAccess::Readonly && !ctx.push_read_only {
        return read_only_skip(repo, ahead);
    }
    if ahead == 0 {
        if behind > 0 {
            return res(
                repo,
                Status::Nothing,
                format!(
                    "Nothing to push: remote is ahead by {behind} commit(s). The history is fast-forwardable with Pull."
                ),
            );
        }
        return res(repo, Status::Nothing, "Nothing to push");
    }
    if behind > 0 {
        return res(
            repo,
            Status::Manual,
            format!(
                "Push unavailable: history diverged (local +{ahead} / remote +{behind}); a normal push would be non-fast-forward, and GitDash never force-pushes. Choose Merge or Rebase, then push again."
            ),
        )
        .because(Reason::Diverged)
        .count(ahead);
    }

    if let Err(error) = snapshot.verify_before_change(dir) {
        return guarded_stop(repo, error, ahead, None);
    }
    let push_endpoints = if snapshot.remote == "." {
        vec![".".to_string()]
    } else {
        match crate::features::remotes::query::push_endpoints(dir, &snapshot.remote) {
            Ok(endpoints) => endpoints,
            Err(reason) => return res(repo, Status::Failed, reason).count(ahead),
        }
    };
    let push_endpoint_refs = push_endpoints
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();

    let refspec = format!("{}:{}", snapshot.head, snapshot.remote_ref);
    // A mirror remote normally expands every ref and rejects an explicit refspec outright.
    // This press confirmed one branch, so clear only that remote's mirror default and keep
    // the pinned refspec as the complete publication. The config helper keeps remote names
    // containing `=` unambiguous.
    let args = [
        "push",
        "--no-follow-tags",
        "--recurse-submodules=no",
        "--",
        &snapshot.remote,
        &refspec,
    ];
    let out = if snapshot.remote == "." {
        git::command::run_timeout(dir, &args, ctx.timeout)
    } else {
        let mirror_key = format!("remote.{}.mirror", snapshot.remote);
        git::command::run_timeout_with_config(
            dir,
            &[(mirror_key.as_str(), "false")],
            &args,
            ctx.timeout,
        )
    };
    if !out.ok() {
        if expected.is_some() && stale_plan_refusal(&out) {
            let destination = snapshot
                .remote_ref
                .strip_prefix("refs/heads/")
                .unwrap_or(&snapshot.remote_ref);
            return res(
                repo,
                Status::Manual,
                format!(
                    "Stopped: {destination} on {} changed after this plan was made, so nothing was pushed; refresh and review a new plan",
                    snapshot.remote
                ),
            )
            .git_says(&privacy::scrub_text_for_endpoints(
                &out.stderr,
                push_endpoint_refs.iter().copied(),
            ))
            .count(ahead);
        }
        if access::permission_refused(&out) {
            access::remember(dir, repo, &snapshot.remote, PushAccess::Readonly);
            return res(
                repo,
                Status::Failed,
                format!(
                    "push refused: {} — marked read-only, so batch pushes will leave it alone from now on",
                    privacy::failure_reason_within_endpoints(
                        &out,
                        push_endpoint_refs.iter().copied(),
                        ctx.timeout,
                    )
                ),
            )
            .git_says(&privacy::scrub_text_for_endpoints(
                &out.stderr,
                push_endpoint_refs.iter().copied(),
            ))
            .because(Reason::RemoteRejected)
            .count(ahead);
        }
        let mut failure = res(
            repo,
            Status::Failed,
            format!(
                "push failed: {}",
                privacy::failure_reason_within_endpoints(
                    &out,
                    push_endpoint_refs.iter().copied(),
                    ctx.timeout,
                )
            ),
        )
        .git_says(&privacy::scrub_text_for_endpoints(
            &out.stderr,
            push_endpoint_refs.iter().copied(),
        ))
        .count(ahead);
        if let Some(reason) = classify(&out) {
            failure = failure.because(reason);
        }
        return failure;
    }

    access::remember(dir, repo, &snapshot.remote, PushAccess::Writable);
    res(
        repo,
        Status::Pushed,
        format!(
            "{}: pushed {ahead} commit(s) to {}",
            snapshot.branch, snapshot.remote
        ),
    )
    // Success has words worth keeping: this is where a server prints its `remote:` lines,
    // and a first push is exactly when GitHub and GitLab offer the pull-request URL.
    .git_says(&privacy::scrub_text_for_endpoints(
        &out.stderr,
        push_endpoint_refs.iter().copied(),
    ))
    .count(ahead)
}

/// `repo.push_access` is the verdict of the remote this push targets — the snapshot has
/// just confirmed the upstream still names it — so the message can name that remote.
fn read_only_skip(repo: &Repo, count: i64) -> OpResult {
    res(
        repo,
        Status::Readonly,
        format!(
            "{} is recorded read-only, nothing pushed — use this repository's own Push button to try anyway",
            repo.upstream_remote
        ),
    )
    .count(count)
}

/// Git refused the exact update as not a fast-forward of the remote ref as it stands now.
///
/// Under a confirmed plan nothing is fetched before the push, so this is how a remote that
/// moved after planning shows itself: git compares against the ref it was just advertised
/// and prints `(fetch first)` when that commit is unknown here, `(non-fast-forward)` when it
/// is known. Both are git's own client-side status lines; `remote:` sideband text starts
/// differently and cannot match, and neither is a permission or credential matter.
fn stale_plan_refusal(out: &git::output::Out) -> bool {
    out.stderr.lines().any(|line| {
        let line = line.trim();
        line.starts_with("! [rejected]")
            && (line.ends_with("(fetch first)") || line.ends_with("(non-fast-forward)"))
    })
}

/// The situation behind a failed network command, when one is unambiguous.
///
/// Order matters only in that the modelled flag is asked first — a timeout is a fact, not a
/// reading. The two phrase recognizers are anchored in `git::output` and documented there;
/// anything they decline leaves the result with no reason at all, which is the honest
/// majority and the default.
pub(super) fn classify(out: &git::output::Out) -> Option<Reason> {
    if out.timed_out {
        return Some(Reason::Timeout);
    }
    let text = format!("{}\n{}", out.stdout, out.stderr);
    if git::output::auth_failure(&text) {
        return Some(Reason::Auth);
    }
    if git::output::lock_conflict(&text) {
        return Some(Reason::Lock);
    }
    None
}

/// Sync: pull what needs pulling, push what needs pushing.
///
/// After fetching there are four relations: equal does nothing, behind-only follows the pull
/// policy, ahead-only pushes, and ahead-plus-behind is divergence and stops for a decision.
/// A completed fast-forward equals the remote and therefore has nothing left to push.
pub fn sync(repo: &Repo, ctx: &Ctx) -> OpResult {
    let r = pull(repo, ctx);
    match r.status {
        // Nothing should be pushed while out of line with the remote, and push would refuse
        // for being behind anyway
        Status::Failed | Status::Manual | Status::Updated => return r,
        _ => {}
    }
    // Reaching here means "already up to date", with local commits still to push.
    // pull has just fetched, or a confirmed plan pinned the refs, so push need not fetch.
    let p = push(repo, ctx, true);
    if p.status == Status::Nothing {
        return res(repo, Status::Uptodate, "Already in sync");
    }
    p
}

fn guarded_stop(
    repo: &Repo,
    error: guard::GuardError,
    count: i64,
    stashed_at: Option<&str>,
) -> OpResult {
    let (status, reason) = match error {
        guard::GuardError::Changed(reason) => (Status::Manual, reason),
        guard::GuardError::Failed(reason) => (Status::Failed, reason),
    };
    let stash = stashed_at.map_or_else(String::new, |oid| {
        format!(
            "; auto-stashed changes were not applied to the changed checkout and remain in stash commit {} — inspect git stash list",
            autostash::short_oid(oid)
        )
    });
    res(
        repo,
        status,
        format!("Stopped because repository state changed during the operation: {reason}{stash}"),
    )
    .count(count)
}

/// Git's checkout preflight refusing before HEAD moves is a safe decision, not a broken
/// operation. LC_ALL=C is set for every git call, so these are stable machine-facing phrases;
/// every other merge failure remains Failed and keeps its original reason.
fn overwrite_refusal(out: &git::output::Out) -> bool {
    let text = format!("{}\n{}", out.stdout, out.stderr).to_ascii_lowercase();
    text.contains("would be overwritten by merge") || text.contains("not uptodate. cannot merge")
}

#[cfg(test)]
mod tests {
    use super::autostash::stash_ref;
    use super::fixture::{
        commit, ctx, git_text, guarded_ctx, repo_at, sh, try_dirty_ctx, PullFixture,
    };
    use super::*;
    use crate::domain::operation::Status;
    use crate::domain::push_access::PushAccess;
    use crate::git;

    /// Lock classification belongs to the fast-forward merge result: push does not write the
    /// index, while merge can be blocked by its lock. The reason, advice, and Git transcript
    /// must remain attached to the operation that encountered the lock.
    #[test]
    fn a_locked_index_reaches_the_result_as_a_reason_and_a_transcript() {
        let fx = PullFixture::new("locked-index");
        fx.upstream_commit("remote.txt", "remote\n");
        // Hold the lock the way another process would.
        std::fs::write(fx.down.join(".git/index.lock"), "").unwrap();

        let result = pull(&fx.repo(), &ctx());

        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert_eq!(
            result.reason,
            Some(crate::domain::operation::Reason::Lock),
            "the fast-forward is the command a lock stops: {}",
            result.message
        );
        assert!(
            result.advice.is_some(),
            "a recognized lock carries the sentence that explains it"
        );
        assert!(
            result
                .git_says
                .is_some_and(|said| said.contains("index.lock")),
            "and git's own words travel with it"
        );
        let _ = std::fs::remove_file(fx.down.join(".git/index.lock"));
    }

    #[test]
    fn comparison_counts_require_exactly_two_nonnegative_integers() {
        assert_eq!(parse_counts("2 3\n"), Some((2, 3)));
        for malformed in ["", "2", "two 3", "2 3 4", "-1 3"] {
            assert_eq!(
                parse_counts(malformed),
                None,
                "{malformed:?} must not become zero"
            );
        }
    }

    #[test]
    fn a_bound_guard_is_found_by_the_resolved_repository_path() {
        let repo = Repo {
            path: "/resolved/repository".to_string(),
            ..Repo::default()
        };
        let guard = RemoteGuard {
            branch: "main".to_string(),
            upstream: "refs/remotes/origin/main".to_string(),
            remote: "origin".to_string(),
            remote_ref: "refs/heads/main".to_string(),
            head: "head".to_string(),
            target: "target".to_string(),
        };
        let mut expected_states = HashMap::new();
        expected_states.insert(repo.path.clone(), guard);
        let ctx = Ctx {
            timeout: 1,
            auto_stash: false,
            pull_dirty: false,
            fetch_before_pull: false,
            push_read_only: false,
            push_access_probe: false,
            expected_states,
        };

        assert!(ctx.expected_for(&repo).unwrap().is_some());
    }

    #[test]
    fn a_nonmatching_plan_guard_fails_closed() {
        let repo = Repo {
            path: "/definitely/not/the-confirmed-repository".to_string(),
            ..Repo::default()
        };
        let ctx = Ctx {
            timeout: 1,
            auto_stash: false,
            pull_dirty: false,
            fetch_before_pull: false,
            push_read_only: false,
            push_access_probe: false,
            expected_states: HashMap::from([(
                "/also/not/a-repository".to_string(),
                RemoteGuard {
                    branch: "main".to_string(),
                    upstream: "refs/remotes/origin/main".to_string(),
                    remote: "origin".to_string(),
                    remote_ref: "refs/heads/main".to_string(),
                    head: "head".to_string(),
                    target: "target".to_string(),
                },
            )]),
        };

        assert_eq!(
            ctx.expected_for(&repo).unwrap_err(),
            "the confirmed plan has no exact state for the resolved repository /definitely/not/the-confirmed-repository"
        );
    }

    #[test]
    fn protected_pull_still_sees_untracked_work_when_status_config_hides_it() {
        let fx = PullFixture::new("hidden-untracked");
        fx.upstream_commit("remote.txt", "remote\n");
        sh(&fx.down, &["config", "status.showUntrackedFiles", "no"]);
        std::fs::write(fx.down.join("local.txt"), "untracked\n").unwrap();
        let before = fx.head();

        let result = pull(&fx.repo(), &ctx());

        assert_eq!(result.status, Status::Manual);
        assert_eq!(
            fx.head(),
            before,
            "user status config cannot weaken the dirty floor"
        );
        assert_eq!(
            std::fs::read_to_string(fx.down.join("local.txt")).unwrap(),
            "untracked\n"
        );
        assert!(!fx.down.join("remote.txt").exists());
        assert_ne!(git_text(&fx.down, &["rev-parse", "origin/main"]), before);
    }

    #[test]
    fn explicit_dirty_try_preserves_disjoint_work() {
        let fx = PullFixture::new("disjoint-dirty");
        fx.upstream_commit("remote.txt", "remote\n");
        sh(&fx.down, &["config", "merge.autoStash", "true"]);
        std::fs::write(fx.down.join("seed.txt"), "local unstaged\n").unwrap();
        std::fs::write(fx.down.join("staged.txt"), "staged\n").unwrap();
        sh(&fx.down, &["add", "--", "staged.txt"]);
        std::fs::write(fx.down.join("untracked.txt"), "untracked\n").unwrap();

        let result = pull(&fx.repo(), &try_dirty_ctx());

        assert_eq!(result.status, Status::Updated);
        assert_eq!(
            std::fs::read_to_string(fx.down.join("seed.txt")).unwrap(),
            "local unstaged\n"
        );
        assert_eq!(
            std::fs::read_to_string(fx.down.join("untracked.txt")).unwrap(),
            "untracked\n"
        );
        assert_eq!(
            git_text(&fx.down, &["diff", "--cached", "--name-only"]),
            "staged.txt"
        );
        assert_eq!(git_text(&fx.down, &["diff", "--name-only"]), "seed.txt");
        assert!(fx.down.join("remote.txt").is_file());
        assert_eq!(stash_ref(&fx.down), "");
    }

    #[test]
    fn explicit_dirty_try_stops_before_tracked_or_untracked_overwrite() {
        let tracked = PullFixture::new("tracked-collision");
        tracked.upstream_commit("seed.txt", "remote\n");
        sh(&tracked.down, &["config", "merge.autoStash", "true"]);
        std::fs::write(tracked.down.join("seed.txt"), "local\n").unwrap();
        let tracked_head = tracked.head();
        let result = pull(&tracked.repo(), &try_dirty_ctx());
        assert_eq!(
            result.status,
            Status::Manual,
            "Git's safety refusal needs a decision, not a red failure"
        );
        assert_eq!(tracked.head(), tracked_head);
        assert_eq!(
            std::fs::read_to_string(tracked.down.join("seed.txt")).unwrap(),
            "local\n"
        );
        assert_eq!(stash_ref(&tracked.down), "");

        let untracked = PullFixture::new("untracked-collision");
        untracked.upstream_commit("collision.txt", "remote\n");
        std::fs::write(untracked.down.join("collision.txt"), "local\n").unwrap();
        let untracked_head = untracked.head();
        let result = pull(&untracked.repo(), &try_dirty_ctx());
        assert_eq!(result.status, Status::Manual);
        assert_eq!(untracked.head(), untracked_head);
        assert_eq!(
            std::fs::read_to_string(untracked.down.join("collision.txt")).unwrap(),
            "local\n"
        );
    }

    #[test]
    fn dirty_pull_stops_before_replacing_an_ignored_local_path() {
        let fx = PullFixture::new("ignored-collision");
        fx.upstream_commit("ignored.txt", "remote\n");
        std::fs::write(fx.down.join(".git/info/exclude"), "ignored.txt\n").unwrap();
        std::fs::write(fx.down.join("ignored.txt"), "local\n").unwrap();
        let before = fx.head();

        let result = pull(&fx.repo(), &try_dirty_ctx());

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("overwriting local work"));
        assert_eq!(fx.head(), before);
        assert_eq!(
            std::fs::read_to_string(fx.down.join("ignored.txt")).unwrap(),
            "local\n"
        );
    }

    #[test]
    fn branch_merge_options_cannot_turn_a_fast_forward_pull_into_a_merge_commit() {
        let fx = PullFixture::new("configured-merge-strategy");
        fx.upstream_commit("remote.txt", "remote\n");
        let target = git_text(&fx.up, &["rev-parse", "HEAD"]);
        sh(&fx.down, &["branch", "-m", "a=b"]);
        sh(&fx.down, &["config", "branch.a=b.mergeOptions", "-s ours"]);
        assert_eq!(
            git_text(&fx.down, &["config", "--get", "branch.a=b.mergeOptions"]),
            "-s ours"
        );
        let mut repo = fx.repo();
        repo.branch = "a=b".to_string();

        let result = pull(&repo, &ctx());

        assert_eq!(result.status, Status::Updated);
        assert_eq!(
            fx.head(),
            target,
            "a direct descendant must become HEAD exactly, not a synthetic merge commit"
        );
        assert_eq!(
            git_text(&fx.down, &["rev-list", "--parents", "-1", "HEAD"])
                .split_whitespace()
                .count(),
            2,
            "the pulled commit has exactly one parent"
        );
        assert_eq!(
            std::fs::read_to_string(fx.down.join("remote.txt")).unwrap(),
            "remote\n",
            "the configured ours strategy must not discard the fetched tree"
        );
    }

    #[test]
    fn diverged_history_blocks_pull_and_push_without_moving_either_tip() {
        let fx = PullFixture::new("diverged");
        fx.upstream_commit("remote.txt", "remote\n");
        let remote_before = git_text(&fx.up, &["rev-parse", "HEAD"]);
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local"]);
        let before = fx.head();

        let result = pull(&fx.repo(), &try_dirty_ctx());

        assert_eq!(result.status, Status::Manual);
        assert_eq!(result.count, 1);
        assert_eq!(
            result.message,
            "Pull unavailable: history diverged (local +1 / remote +1); fast-forward is impossible. Choose Merge or Rebase."
        );
        assert_eq!(
            fx.head(),
            before,
            "non-overlapping files do not change graph topology"
        );
        assert!(!fx.down.join("remote.txt").exists());

        let result = push(&fx.repo(), &ctx(), false);

        assert_eq!(result.status, Status::Manual);
        assert_eq!(result.count, 1);
        assert_eq!(
            result.message,
            "Push unavailable: history diverged (local +1 / remote +1); a normal push would be non-fast-forward, and GitDash never force-pushes. Choose Merge or Rebase, then push again."
        );
        assert_eq!(fx.head(), before);
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), remote_before);
    }

    #[test]
    fn a_behind_only_push_points_to_the_fast_forward_path() {
        let fx = PullFixture::new("behind-only-push");
        fx.upstream_commit("remote.txt", "remote\n");
        let local_before = fx.head();
        let remote_before = git_text(&fx.up, &["rev-parse", "HEAD"]);

        let result = push(&fx.repo(), &ctx(), false);

        assert_eq!(result.status, Status::Nothing);
        assert_eq!(
            result.message,
            "Nothing to push: remote is ahead by 1 commit(s). The history is fast-forwardable with Pull."
        );
        assert_eq!(fx.head(), local_before);
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), remote_before);
    }

    #[test]
    fn a_local_dot_upstream_can_receive_an_exact_push() {
        let fx = PullFixture::new("push-local-upstream");
        sh(&fx.down, &["branch", "local-upstream"]);
        sh(&fx.down, &["config", "branch.main.remote", "."]);
        sh(
            &fx.down,
            &["config", "branch.main.merge", "refs/heads/local-upstream"],
        );
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local commit"]);
        let expected = fx.head();
        let mut repo = fx.repo();
        repo.upstream = "local-upstream".to_string();
        repo.upstream_local_ref = "refs/heads/local-upstream".to_string();
        repo.upstream_remote = ".".to_string();
        repo.upstream_remote_ref = "refs/heads/local-upstream".to_string();

        let result = push(&repo, &ctx(), false);

        assert_eq!(result.status, Status::Pushed);
        assert_eq!(
            git_text(&fx.down, &["rev-parse", "local-upstream"]),
            expected
        );
    }

    #[test]
    fn push_config_cannot_publish_an_unconfirmed_followed_tag() {
        let fx = PullFixture::new("no-follow-tags");
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local commit"]);
        sh(&fx.down, &["tag", "-a", "local-only", "-m", "local tag"]);
        sh(&fx.down, &["config", "push.followTags", "true"]);

        let result = push(&fx.repo(), &ctx(), false);

        assert_eq!(result.status, Status::Pushed);
        assert!(
            !git::command::run(&fx.up, &["show-ref", "--verify", "refs/tags/local-only"]).ok(),
            "the confirmed branch refspec must not grow into an annotated-tag push"
        );
    }

    #[test]
    fn mirror_config_cannot_refuse_or_widen_an_exact_branch_push() {
        let fx = PullFixture::new("no-mirror-push");
        sh(&fx.down, &["remote", "rename", "origin", "a=b"]);
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local commit"]);
        sh(&fx.down, &["branch", "private"]);
        sh(&fx.down, &["config", "remote.a=b.mirror", "true"]);
        let expected = fx.head();

        let result = push(&repo_at(&fx.down, "", "a=b/main"), &ctx(), false);

        assert_eq!(result.status, Status::Pushed);
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), expected);
        assert!(
            !git::command::run(&fx.up, &["show-ref", "--verify", "refs/heads/private"]).ok(),
            "the remote's mirror default must neither block nor widen the pinned branch refspec"
        );
    }

    #[test]
    fn an_option_shaped_remote_name_is_an_operand_not_a_push_flag() {
        let fx = PullFixture::new("option-shaped-remote");
        sh(&fx.down, &["remote", "rename", "--", "origin", "--all"]);
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local commit"]);
        sh(&fx.down, &["branch", "private"]);
        let expected = fx.head();

        let result = push(&repo_at(&fx.down, "", "--all/main"), &ctx(), false);

        assert_eq!(result.status, Status::Pushed);
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), expected);
        assert!(
            !git::command::run(&fx.up, &["show-ref", "--verify", "refs/heads/private"]).ok(),
            "the remote name must not be reinterpreted as --all"
        );
    }

    #[test]
    fn a_slash_in_the_remote_name_cannot_redirect_a_push_to_its_prefix() {
        let fx = PullFixture::new("slash-remote");
        sh(
            &fx.root,
            &["clone", "-q", &fx.up.display().to_string(), "wrong-remote"],
        );
        let wrong = fx.root.join("wrong-remote");
        sh(
            &wrong,
            &["config", "receive.denyCurrentBranch", "updateInstead"],
        );
        let wrong_before = git_text(&wrong, &["rev-parse", "HEAD"]);

        sh(
            &fx.down,
            &["remote", "add", "team", &wrong.display().to_string()],
        );
        // Written as config because `git remote add team/origin` is refused once `team`
        // exists (Git 2.54), while git still honours a remote already configured this way.
        sh(
            &fx.down,
            &[
                "config",
                "remote.team/origin.url",
                &fx.up.display().to_string(),
            ],
        );
        sh(
            &fx.down,
            &[
                "config",
                "remote.team/origin.fetch",
                "+refs/heads/*:refs/remotes/team/origin/*",
            ],
        );
        sh(&fx.down, &["config", "branch.main.remote", "team/origin"]);
        sh(
            &fx.down,
            &["config", "branch.main.merge", "refs/heads/main"],
        );
        sh(&fx.down, &["fetch", "-q", "team/origin"]);
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local"]);
        let expected = fx.head();
        let mut repo = fx.repo();
        repo.upstream = "team/origin/main".to_string();
        repo.upstream_local_ref = "refs/remotes/team/origin/main".to_string();
        repo.upstream_remote = "team/origin".to_string();
        repo.upstream_remote_ref = "refs/heads/main".to_string();

        let result = push(&repo, &ctx(), false);

        assert_eq!(result.status, Status::Pushed);
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), expected);
        assert_eq!(
            git_text(&wrong, &["rev-parse", "HEAD"]),
            wrong_before,
            "the prefix remote called `team` must never receive the push"
        );
    }

    #[test]
    fn fresh_counts_cannot_turn_sync_into_a_read_only_push() {
        let fx = PullFixture::new("readonly-race");
        let mut repo = fx.repo();
        repo.push_access = PushAccess::Readonly;
        repo.ahead = 0;
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local"]);

        let result = push(&repo, &ctx(), false);

        assert_eq!(result.status, Status::Readonly);
        assert_eq!(
            result.count, 1,
            "the fresh comparison, not the stale zero, is reported"
        );
    }

    /// The repository exactly as a scan reports it, push access included.
    fn scanned(fx: &PullFixture) -> Repo {
        crate::features::fleet::probe::scan(std::slice::from_ref(&fx.root), 2, 1)
            .repos
            .into_iter()
            .find(|repo| repo.rel == "down")
            .expect("the scan finds the clone")
    }

    fn refuse_every_push(bare: &Path) {
        let hook = bare.join("hooks/pre-receive");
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
    }

    /// The fork workflow: one clone, a read-only remote and a writable one. A refusal from
    /// the first is a fact about the first, and must not keep a branch tracking the second
    /// out of the next batch push.
    #[test]
    fn a_refusal_from_one_remote_does_not_block_pushes_to_another() {
        let fx = PullFixture::new("two-remotes");
        let ro = fx.root.join("ro.git");
        let mine = fx.root.join("mine.git");
        for bare in [&ro, &mine] {
            std::fs::create_dir_all(bare).unwrap();
            sh(bare, &["init", "-q", "--bare", "-b", "main"]);
        }
        sh(
            &fx.down,
            &["remote", "set-url", "origin", &mine.display().to_string()],
        );
        sh(
            &fx.down,
            &["remote", "add", "ro", &ro.display().to_string()],
        );
        sh(&fx.down, &["push", "-q", "ro", "main:b1"]);
        sh(&fx.down, &["push", "-q", "origin", "main:b2"]);
        sh(&fx.down, &["fetch", "-q", "--all"]);
        refuse_every_push(&ro);

        sh(
            &fx.down,
            &["checkout", "-q", "-b", "b1", "--track", "ro/b1"],
        );
        commit(&fx.down, "b1.txt");
        let refused = push(&scanned(&fx), &ctx(), false);
        assert_eq!(refused.status, Status::Failed, "{}", refused.message);
        assert!(refused.message.contains("marked read-only"));
        assert_eq!(
            git_text(
                &fx.down,
                &["config", "--get", &PushAccess::config_key("ro")]
            ),
            "readonly"
        );

        sh(
            &fx.down,
            &["checkout", "-q", "-b", "b2", "--track", "origin/b2"],
        );
        commit(&fx.down, "b2.txt");
        let repo = scanned(&fx);
        assert_eq!(repo.push_access, PushAccess::Unknown);
        let pushed = push(&repo, &ctx(), false);

        assert_eq!(pushed.status, Status::Pushed, "{}", pushed.message);
        assert_eq!(git_text(&mine, &["rev-parse", "b2"]), fx.head());
        assert_eq!(
            git_text(
                &fx.down,
                &["config", "--get", &PushAccess::config_key("origin")]
            ),
            "writable"
        );

        sh(&fx.down, &["checkout", "-q", "b1"]);
        let gated = push(&scanned(&fx), &ctx(), false);
        assert_eq!(gated.status, Status::Readonly, "{}", gated.message);
        assert!(gated.message.starts_with("ro is recorded read-only"));
    }

    /// A planned row as the apply step's scan reports it after the plan's own fetch.
    fn planned(fx: &PullFixture) -> Repo {
        let mut repo = fx.repo();
        repo.head_oid = fx.head();
        repo.upstream_oid = git_text(&fx.down, &["rev-parse", "refs/remotes/origin/main"]);
        repo
    }

    #[test]
    fn a_direct_pull_checks_the_displayed_checkout_then_fetches_new_commits() {
        let fx = PullFixture::new("direct-pull-checked");
        let repo = planned(&fx);
        let mut ctx = guarded_ctx(&repo);
        ctx.fetch_before_pull = true;
        fx.upstream_commit("later.txt", "later\n");

        let result = pull(&repo, &ctx);

        assert_eq!(result.status, Status::Updated, "{}", result.message);
        assert_ne!(fx.head(), repo.head_oid);
        assert!(fx.down.join("later.txt").is_file());
    }

    /// The plan's fetch is the one the user confirmed: applying it pulls exactly those
    /// commits, without asking the remote again and without widening to newer ones.
    #[test]
    fn a_confirmed_pull_applies_the_planned_commits_without_fetching_again() {
        let fx = PullFixture::new("planned-pull-no-refetch");
        fx.upstream_commit("planned.txt", "planned\n");
        sh(&fx.down, &["fetch", "-q", "origin"]);
        let repo = planned(&fx);
        let target = repo.upstream_oid.clone();
        fx.upstream_commit("later.txt", "later\n");

        let result = pull(&repo, &guarded_ctx(&repo));

        assert_eq!(result.status, Status::Updated, "{}", result.message);
        assert_eq!(
            fx.head(),
            target,
            "exactly the planned commit, never the later one"
        );
        assert_eq!(
            git_text(&fx.down, &["rev-parse", "refs/remotes/origin/main"]),
            target,
            "nothing was fetched after the plan"
        );
    }

    /// If git's remote moved after the plan, git's own fast-forward check refuses the push.
    /// That is the plan going stale: a decision for the user, never a permission verdict.
    #[test]
    fn a_confirmed_push_to_a_remote_that_moved_since_the_plan_asks_for_a_new_plan() {
        let fx = PullFixture::new("planned-push-stale");
        commit(&fx.down, "local.txt");
        let repo = planned(&fx);
        let guarded = guarded_ctx(&repo);
        fx.upstream_commit("elsewhere.txt", "pushed by someone else\n");
        let remote_before = git_text(&fx.up, &["rev-parse", "HEAD"]);

        let result = push(&repo, &guarded, false);

        assert_eq!(result.status, Status::Manual, "{}", result.message);
        assert_eq!(
            result.message,
            "Stopped: main on origin changed after this plan was made, so nothing was pushed; refresh and review a new plan"
        );
        assert_eq!(
            result.reason, None,
            "neither a permission nor a credential matter"
        );
        assert!(result
            .git_says
            .is_some_and(|said| said.contains("(fetch first)")));
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), remote_before);
        assert!(
            !git::command::run(
                &fx.down,
                &["config", "--get", &PushAccess::config_key("origin")]
            )
            .ok(),
            "a stale plan must never mark the remote read-only"
        );
    }

    #[test]
    fn a_confirmed_push_to_an_unmoved_remote_sends_exactly_the_planned_head() {
        let fx = PullFixture::new("planned-push");
        commit(&fx.down, "local.txt");
        let repo = planned(&fx);

        let result = push(&repo, &guarded_ctx(&repo), false);

        assert_eq!(result.status, Status::Pushed, "{}", result.message);
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), repo.head_oid);
    }
}
