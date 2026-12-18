//! What may be done with a repository as the last scan found it.

use gitdash_core::{ExpectedState, PublishEligibility, PushAccess, Repo, RepoSkipKind};

pub fn can_update(repo: &Repo) -> bool {
    repo.skip_kind == RepoSkipKind::None
}

/// The remote the checked-out branch tracks does not take a push from this user.
pub fn is_read_only(repo: &Repo) -> bool {
    repo.push_access == PushAccess::Readonly
}

/// There are commits to send and nothing new to fetch first.
pub fn has_commits_to_push(repo: &Repo) -> bool {
    can_update(repo) && repo.ahead > 0 && repo.behind == 0
}

/// Whether a batch Push sends this repository.
pub fn can_push(repo: &Repo) -> bool {
    has_commits_to_push(repo) && !is_read_only(repo)
}

/// Whether a batch Pull moves this repository.
pub fn can_pull(repo: &Repo, auto_stash: bool) -> bool {
    can_update(repo) && repo.behind > 0 && repo.ahead == 0 && (!is_dirty(repo) || auto_stash)
}

pub fn can_publish_branch(repo: &Repo) -> bool {
    repo.publish_eligibility == PublishEligibility::Branch
}

pub fn can_publish_project(repo: &Repo) -> bool {
    repo.publish_eligibility == PublishEligibility::Project
}

/// Git refuses this repository because another user owns it, and an exception would help. Other
/// unreadable repositories would not be helped by one.
pub fn can_trust(repo: &Repo) -> bool {
    !repo.safe_directory_path.is_empty()
}

pub fn is_dirty(repo: &Repo) -> bool {
    repo.staged + repo.unstaged + repo.untracked > 0
}

/// Whether the exact branch, upstream and commits are all known, so a change can be tied to them.
pub fn is_pinnable(repo: &Repo) -> bool {
    [
        &repo.branch,
        &repo.upstream_local_ref,
        &repo.upstream_remote,
        &repo.upstream_remote_ref,
        &repo.head_oid,
        &repo.upstream_oid,
    ]
    .iter()
    .all(|part| !part.is_empty())
}

/// What a press was confirmed against. The engine refuses if any of it has changed.
pub fn expected_state(repo: &Repo) -> ExpectedState {
    ExpectedState {
        path: repo.path.clone(),
        branch: repo.branch.clone(),
        upstream: repo.upstream_local_ref.clone(),
        remote: repo.upstream_remote.clone(),
        remote_ref: repo.upstream_remote_ref.clone(),
        head: repo.head_oid.clone(),
        target: repo.upstream_oid.clone(),
    }
}

/// What pressing Sync on one repository leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, specta::Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum SyncSituation {
    Unavailable,
    Diverged,
    Push,
    Dirty,
    Pull,
    /// Nothing is known to be waiting, so ask the remote.
    Check,
}

pub fn sync_situation(repo: &Repo) -> SyncSituation {
    match (repo.ahead > 0, repo.behind > 0) {
        _ if !can_update(repo) => SyncSituation::Unavailable,
        (true, true) => SyncSituation::Diverged,
        (true, false) => SyncSituation::Push,
        _ if is_dirty(repo) => SyncSituation::Dirty,
        (false, true) => SyncSituation::Pull,
        (false, false) => SyncSituation::Check,
    }
}
