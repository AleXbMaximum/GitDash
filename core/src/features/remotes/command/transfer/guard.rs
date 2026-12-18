use super::{counts_between, resolve_upstream_commit, upstream_gone, CountsError, RemoteGuard};
use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

pub(super) struct RemoteSnapshot {
    pub(super) branch: String,
    upstream: String,
    upstream_local_ref: String,
    pub(super) remote: String,
    pub(super) remote_ref: String,
    pub(super) head: String,
    pub(super) upstream_oid: String,
    pub(super) ahead: i64,
    pub(super) behind: i64,
}

pub(super) enum SnapshotError {
    Changed(String),
    MissingUpstream,
    Failed(String),
}

pub(super) enum GuardError {
    Changed(String),
    Failed(String),
}

impl RemoteSnapshot {
    /// Capture every movable name once, immediately after fetch — or, under a confirmed plan,
    /// in place of one. Later commands act on the pinned commits, while the guard checks that
    /// the checkout still names the branch and upstream the user saw.
    pub(super) fn capture(
        dir: &Path,
        repo: &Repo,
        expected: Option<&RemoteGuard>,
    ) -> Result<Self, SnapshotError> {
        let branch = current_branch(dir).map_err(|error| match error {
            GuardError::Changed(reason) => SnapshotError::Changed(reason),
            GuardError::Failed(reason) => SnapshotError::Failed(reason),
        })?;
        if branch != repo.branch {
            return Err(SnapshotError::Changed(format!(
                "the checked-out branch is now {branch}, not {}",
                repo.branch
            )));
        }

        let (upstream_local_ref, remote, remote_ref) =
            current_upstream(dir, &branch).map_err(|error| match error {
                UpstreamError::Missing => SnapshotError::MissingUpstream,
                UpstreamError::Failed(reason) => SnapshotError::Failed(reason),
            })?;
        if upstream_local_ref != repo.upstream_local_ref {
            return Err(SnapshotError::Changed(format!(
                "{branch}'s upstream changed from {} to {upstream_local_ref}",
                repo.upstream_local_ref
            )));
        }
        if remote != repo.upstream_remote || remote_ref != repo.upstream_remote_ref {
            return Err(SnapshotError::Changed(format!(
                "{branch}'s configured remote target changed from {}:{} to {remote}:{remote_ref}",
                repo.upstream_remote, repo.upstream_remote_ref
            )));
        }

        let head = git::rev::resolve_commit(dir, "HEAD").map_err(SnapshotError::Failed)?;
        if !repo.head_oid.is_empty() && head != repo.head_oid {
            return Err(SnapshotError::Changed(format!(
                "{} moved after it was scanned",
                repo.branch
            )));
        }
        let upstream_oid =
            resolve_upstream_commit(dir, &upstream_local_ref).map_err(|error| match error {
                CountsError::MissingUpstream => SnapshotError::MissingUpstream,
                CountsError::Failed(reason) => SnapshotError::Failed(reason),
            })?;
        if expected.is_some_and(|guard| guard.target != upstream_oid) {
            return Err(SnapshotError::Changed(format!(
                "{} moved after the plan was confirmed",
                repo.upstream
            )));
        }
        let (ahead, behind) =
            counts_between(dir, &head, &upstream_oid).map_err(SnapshotError::Failed)?;

        Ok(Self {
            branch,
            upstream: repo.upstream.clone(),
            upstream_local_ref,
            remote,
            remote_ref,
            head,
            upstream_oid,
            ahead,
            behind,
        })
    }

    pub(super) fn verify_before_change(&self, dir: &Path) -> Result<(), GuardError> {
        self.verify_identity(dir, &self.head, true)
    }

    pub(super) fn verify_after_fast_forward(&self, dir: &Path) -> Result<(), GuardError> {
        self.verify_identity(dir, &self.upstream_oid, false)
    }

    fn verify_identity(
        &self,
        dir: &Path,
        expected_head: &str,
        check_upstream_oid: bool,
    ) -> Result<(), GuardError> {
        let branch = current_branch(dir)?;
        if branch != self.branch {
            return Err(GuardError::Changed(format!(
                "the checked-out branch changed from {} to {branch}",
                self.branch
            )));
        }

        let (upstream_local_ref, remote, remote_ref) = match current_upstream(dir, &self.branch) {
            Ok(identity) => identity,
            Err(UpstreamError::Missing) => {
                return Err(GuardError::Changed(format!(
                    "{} no longer has an upstream",
                    self.branch
                )));
            }
            Err(UpstreamError::Failed(reason)) => return Err(GuardError::Failed(reason)),
        };
        if upstream_local_ref != self.upstream_local_ref {
            return Err(GuardError::Changed(format!(
                "{}'s upstream changed from {} to {upstream_local_ref}",
                self.branch, self.upstream_local_ref
            )));
        }
        if remote != self.remote || remote_ref != self.remote_ref {
            return Err(GuardError::Changed(format!(
                "{}'s configured remote target changed from {}:{} to {remote}:{remote_ref}",
                self.branch, self.remote, self.remote_ref
            )));
        }

        let head = git::rev::resolve_commit(dir, "HEAD").map_err(GuardError::Failed)?;
        if head != expected_head {
            return Err(GuardError::Changed(format!(
                "{} moved while the operation was being prepared",
                self.branch
            )));
        }

        if check_upstream_oid {
            let current = git::rev::resolve_commit(dir, &self.upstream_local_ref)
                .map_err(GuardError::Failed)?;
            if current != self.upstream_oid {
                return Err(GuardError::Changed(format!(
                    "{} moved after it was fetched",
                    self.upstream
                )));
            }
        }
        Ok(())
    }
}

/// The one gate a confirmed plan passes through before anything is written.
///
/// Two questions, in this order and never the other way round: can the guard for this
/// repository be read at all, and does the repository still look the way the user confirmed?
/// The first is fail-closed — a plan naming a repository ambiguously stops rather than
/// guessing — so it must be asked first.
///
/// `Ok(None)` means this run carries no guard, which is the unguarded batch path.
pub(super) fn confirmed_plan<'a>(
    repo: &Repo,
    ctx: &'a super::Ctx,
) -> Result<Option<&'a RemoteGuard>, OpResult> {
    let expected = ctx.expected_for(repo).map_err(|reason| {
        res(
            repo,
            Status::Manual,
            format!("Stopped: {reason}; refresh and confirm a new plan"),
        )
    })?;
    match expected_state_stop(repo, expected) {
        Some(stop) => Err(stop),
        None => Ok(expected),
    }
}

fn expected_state_stop(repo: &Repo, expected: Option<&RemoteGuard>) -> Option<OpResult> {
    let expected = expected?;
    let same = repo.branch == expected.branch
        && repo.upstream_local_ref == expected.upstream
        && repo.upstream_remote == expected.remote
        && repo.upstream_remote_ref == expected.remote_ref
        && repo.head_oid == expected.head
        && repo.upstream_oid == expected.target;
    (!same).then(|| {
        res(
            repo,
            Status::Manual,
            "Stopped: the branch, upstream, or exact commits changed after the plan was confirmed; refresh and review a new plan",
        )
    })
}

fn current_branch(dir: &Path) -> Result<String, GuardError> {
    let out = git::command::run(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    if out.ok() {
        return Ok(out.text().to_string());
    }
    if out.code == -1 {
        Err(GuardError::Failed(out.err_reason()))
    } else {
        Err(GuardError::Changed(
            "HEAD is detached instead of naming the scanned branch".to_string(),
        ))
    }
}

enum UpstreamError {
    Missing,
    Failed(String),
}

fn current_upstream(dir: &Path, branch: &str) -> Result<(String, String, String), UpstreamError> {
    let pattern = format!("refs/heads/{branch}");
    let out = git::command::run(
        dir,
        &[
            "for-each-ref",
            "--format=%(upstream)%00%(upstream:remotename)%00%(upstream:remoteref)",
            &pattern,
        ],
    );
    if !out.ok() {
        return Err(UpstreamError::Failed(out.err_reason()));
    }
    let line = out.stdout.trim_end_matches(['\r', '\n']);
    let mut fields = line.split('\0');
    let upstream_local_ref = fields.next().unwrap_or_default();
    let remote = fields.next().unwrap_or_default();
    let remote_ref = fields.next().unwrap_or_default();
    if fields.next().is_some() {
        return Err(UpstreamError::Failed(
            "git returned malformed upstream identity".to_string(),
        ));
    }
    if upstream_local_ref.is_empty() || remote.is_empty() || remote_ref.is_empty() {
        return Err(UpstreamError::Missing);
    }
    Ok((
        upstream_local_ref.to_string(),
        remote.to_string(),
        remote_ref.to_string(),
    ))
}

pub(super) fn snapshot_result(repo: &Repo, error: SnapshotError) -> OpResult {
    match error {
        SnapshotError::Changed(reason) => res(
            repo,
            Status::Manual,
            format!("Repository changed since the scan ({reason}); refresh and try again"),
        ),
        SnapshotError::MissingUpstream => upstream_gone(repo),
        SnapshotError::Failed(reason) => res(
            repo,
            Status::Failed,
            format!("couldn't verify the branch and upstream: {reason}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{ctx, git_text, guarded_ctx, sh, PullFixture};
    use super::super::{fetch, pull, push, sync};
    use crate::domain::operation::Status;

    #[test]
    fn a_branch_changed_since_the_scan_is_never_pulled_or_pushed() {
        let fx = PullFixture::new("branch-race");
        fx.upstream_commit("remote.txt", "remote\n");
        let mut repo = fx.repo();
        repo.branch = "stale-name".to_string();
        let before = fx.head();

        let pulled = pull(&repo, &ctx());
        let pushed = push(&repo, &ctx(), false);

        assert_eq!(pulled.status, Status::Manual);
        assert_eq!(pushed.status, Status::Manual);
        assert_eq!(fx.head(), before);
    }

    #[test]
    fn a_fetched_tag_cannot_change_only_the_upstream_abbreviation_and_block_pull() {
        let fx = PullFixture::new("upstream-display-shadow");
        let repo = fx.repo();
        fx.upstream_commit("remote.txt", "remote\n");
        sh(
            &fx.up,
            &["tag", "-a", "origin/main", "-m", "shadow short name"],
        );

        let result = pull(&repo, &ctx());

        assert_eq!(result.status, Status::Updated);
        assert_eq!(
            git_text(
                &fx.down,
                &["for-each-ref", "--format=%(upstream)", "refs/heads/main"]
            ),
            "refs/remotes/origin/main"
        );
    }

    #[test]
    fn a_confirmed_sync_plan_stops_when_a_later_fetch_moves_its_target() {
        let fx = PullFixture::new("guarded-target-moved");
        fx.upstream_commit("planned.txt", "planned\n");
        let mut repo = fx.repo();
        assert_eq!(
            fetch::fetch_family(&[&repo], &ctx())[0].status,
            Status::Fetched
        );
        repo.head_oid = fx.head();
        repo.upstream_oid = git_text(&fx.down, &["rev-parse", "refs/remotes/origin/main"]);
        let guarded = guarded_ctx(&repo);
        fx.upstream_commit("later.txt", "later\n");
        // A guarded pull does not fetch, so the later fetch is another one — a background
        // refresh, a terminal — landing between the plan and its confirmation.
        sh(&fx.down, &["fetch", "-q", "origin"]);
        let before = fx.head();

        let result = pull(&repo, &guarded);

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("plan was confirmed"));
        assert_eq!(fx.head(), before);
    }

    #[test]
    fn a_confirmed_sync_plan_pins_the_exact_remote_destination() {
        let fx = PullFixture::new("guarded-remote-destination");
        let mut planned = fx.repo();
        planned.head_oid = fx.head();
        planned.upstream_oid = git_text(&fx.down, &["rev-parse", "refs/remotes/origin/main"]);
        let guarded = guarded_ctx(&planned);
        let mut changed = planned.clone();
        changed.upstream_remote = "team".to_string();
        changed.upstream_remote_ref = "refs/heads/origin/main".to_string();

        let result = push(&changed, &guarded, false);

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("plan was confirmed"));
    }

    #[test]
    fn sync_pushes_only_the_ahead_commit_snapshot() {
        let fx = PullFixture::new("sync-ahead");
        std::fs::write(fx.down.join("local.txt"), "local\n").unwrap();
        sh(&fx.down, &["add", "--", "local.txt"]);
        sh(&fx.down, &["commit", "-qm", "local"]);
        let expected = fx.head();

        let result = sync(&fx.repo(), &ctx());

        assert_eq!(result.status, Status::Pushed);
        assert_eq!(git_text(&fx.up, &["rev-parse", "HEAD"]), expected);
    }
}
