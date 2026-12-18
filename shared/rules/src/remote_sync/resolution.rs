//! Bringing together a branch and its upstream that have each gone their own way.
//!
//! The one pull that is not a fast-forward. It acts on a single repository, after a fetch, and only
//! on the commits its confirmation names.

use crate::repository::identity;
use crate::repository::state::{can_update, is_dirty, is_pinnable, is_read_only};
use crate::wording::{commits, short_oid};
use gitdash_core::{OpResult, Repo, Status};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Method {
    Merge,
    Rebase,
}

/// What was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Pull, when the way to do it has been chosen already.
    Pull(Method),
    /// Resolve, which asks for the way and pushes the result.
    Resolve,
}

impl Press {
    fn label(self) -> &'static str {
        match self {
            Self::Pull(_) => "Pull",
            Self::Resolve => "Resolve",
        }
    }
}

impl Method {
    /// In the middle of a sentence.
    fn noun(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Merge => "Merge",
            Self::Rebase => "Rebase",
        }
    }
}

pub fn no_upstream(repo: &Repo) -> String {
    let name = &repo.rel;
    format!("{name} tracks no upstream branch, so there is nothing to resolve")
}

pub fn not_read_again(press: Press, repo: &Repo, reason: &str) -> String {
    let (label, name) = (press.label(), &repo.rel);
    format!("{label} stopped because GitDash could not re-read {name} after fetching: {reason}")
}

pub fn disappeared(press: Press, repo: &Repo) -> String {
    let (label, name) = (press.label(), &repo.rel);
    format!("{name} disappeared after fetching, so {label} stopped")
}

/// Why the repository, as the fetch left it, cannot be resolved. Nothing when it can.
pub fn refusal(press: Press, fresh: &Repo) -> Option<String> {
    let label = press.label();
    if !can_update(fresh) {
        let reason = &fresh.skip;
        return Some(format!("{label} stopped after fetching: {reason}"));
    }
    if fresh.ahead == 0 || fresh.behind == 0 {
        let (branch, upstream) = (&fresh.branch, &fresh.upstream);
        return Some(format!(
            "{label} with Merge/Rebase is no longer needed after fetching; review the fresh \
             {branch} → {upstream} state and choose its current action"
        ));
    }
    (!is_pinnable(fresh)).then(|| {
        format!(
            "{label} stopped because the exact branch, upstream, configured remote/ref or \
             commits could not be pinned after fetching"
        )
    })
}

/// Whether the result is pushed. A read-only remote keeps it local.
pub fn pushes_after(repo: &Repo) -> bool {
    !is_read_only(repo)
}

pub fn title(press: Press, repo: &Repo) -> String {
    let (branch, upstream) = (&repo.branch, &repo.upstream);
    match press {
        Press::Pull(Method::Merge) => format!("Merge {upstream} into {branch}?"),
        Press::Pull(Method::Rebase) => format!("Rebase {branch} onto {upstream}?"),
        Press::Resolve => {
            let name = identity::title(repo);
            if pushes_after(repo) {
                format!("Resolve and sync {name}?")
            } else {
                format!("Resolve {name} locally?")
            }
        }
    }
}

pub fn message(press: Press, repo: &Repo) -> String {
    match press {
        Press::Pull(method) => pull_message(method, repo),
        Press::Resolve => resolve_message(repo),
    }
}

/// The ways the user can choose, each with its button.
pub fn choices(press: Press, repo: &Repo) -> Vec<(Method, String)> {
    let choice = |method: Method| {
        let ending = match press {
            Press::Pull(_) => "",
            Press::Resolve if pushes_after(repo) => ", then push",
            Press::Resolve => " only",
        };
        (method, format!("{}{ending}", method.label()))
    };
    match press {
        Press::Pull(method) => vec![choice(method)],
        Press::Resolve => vec![choice(Method::Merge), choice(Method::Rebase)],
    }
}

fn pull_message(method: Method, repo: &Repo) -> String {
    let what = match method {
        Method::Merge => {
            "merges it in — your commits stay where they are and a merge commit joins the two lines."
        }
        Method::Rebase => {
            "replays your commits on top of it — they are rewritten, so their shas change."
        }
    };
    format!(
        "{name}\n\n\
         Fetch completed before this dialog. The confirmed state is {branch} at {head}, tracking \
         {remote}:{tracked} at {upstream}. It now {what}\n\n\
         This is the one pull that is not fast-forward only, and it acts on this repository \
         alone. A conflict stops and leaves the state for you, with the way out in the message.",
        name = repo.rel,
        branch = repo.branch,
        head = short_oid(&repo.head_oid),
        remote = repo.upstream_remote,
        tracked = repo.upstream_remote_ref,
        upstream = short_oid(&repo.upstream_oid),
    )
}

fn resolve_message(repo: &Repo) -> String {
    let ending = if pushes_after(repo) {
        "GitDash performs only the choice below and pushes only if it completes. ".to_string()
    } else {
        let remote = match repo.push_access_remote.as_str() {
            "" => "Its remote",
            remote => remote,
        };
        format!(
            "GitDash performs only the choice below. {remote} is recorded read-only, so Resolve \
             ends after the local history operation; if it succeeds, the row's Push button \
             returns as the only override. "
        )
    };
    let uncommitted = if repo.staged > 0 {
        "\n\nThis repository has staged changes. Merge and Rebase stop before planning so \
         unrelated index content cannot enter the result; commit, unstage or stash it first."
    } else if is_dirty(repo) {
        "\n\nThis repository has unstaged changes or New files. Git preserves disjoint work where \
         it can and refuses overlap; a conflict or refusal stops for you to inspect it. Commit or \
         stash first if you want a clean boundary."
    } else {
        ""
    };
    format!(
        "{branch} and {upstream} have diverged: {local} locally and {remote} on the remote. Pull \
         cannot fast-forward even when the files do not overlap, because the history has two \
         tips. A direct Push would be non-fast-forward, and GitDash never force-pushes.\n\n\
         Fetch completed before this dialog. The history guard pins {branch}, local tracking ref \
         {tracking}, HEAD {head} and target {target}. If those locally observed values change \
         before integration, it stops. Before an optional Push, GitDash separately rechecks the \
         configured {remote_name}:{remote_ref}.\n\n\
         Merge keeps your local commits and adds a merge commit. Rebase replays them on top of \
         the remote, so their shas change. {ending}A conflict stops at the history step and \
         leaves the way out in the result.{uncommitted}",
        branch = repo.branch,
        upstream = repo.upstream,
        local = commits(repo.ahead),
        remote = commits(repo.behind),
        tracking = repo.upstream_local_ref,
        head = short_oid(&repo.head_oid),
        target = short_oid(&repo.upstream_oid),
        remote_name = repo.upstream_remote,
        remote_ref = repo.upstream_remote_ref,
    )
}

/// The history step did what it was asked to.
pub fn is_integrated(result: &OpResult) -> bool {
    matches!(
        result.status,
        Status::Merged | Status::Rebased | Status::Uptodate
    )
}

/// Whether the result of the history step may be pushed: it is exactly what that step made, on the
/// same branch, and still meant for the same place. `confirmed` is what the user agreed to.
pub fn check_before_push(
    method: Method,
    confirmed: &Repo,
    integrated: &OpResult,
    current: Option<&Repo>,
) -> Result<(), String> {
    let (what, name) = (method.noun(), &confirmed.rel);
    let Some(current) = current else {
        return Err(format!(
            "The {what} completed, but GitDash could not re-read {name} afterwards; nothing was \
             pushed"
        ));
    };
    let same_place = current.branch == confirmed.branch
        && current.upstream == confirmed.upstream
        && current.upstream_local_ref == confirmed.upstream_local_ref
        && current.upstream_remote == confirmed.upstream_remote
        && current.upstream_remote_ref == confirmed.upstream_remote_ref
        && current.upstream_oid == confirmed.upstream_oid;
    if !same_place {
        return Err(format!(
            "The {what} completed, but {name} changed branch, upstream, configured remote/ref or \
             pinned upstream OID before Push; nothing was pushed"
        ));
    }
    if integrated.head_oid.is_empty() || current.head_oid != integrated.head_oid {
        return Err(format!(
            "The {what} completed, but the fresh HEAD no longer matches the exact result \
             returned by the history operation; nothing was pushed"
        ));
    }
    if !pushes_after(confirmed) {
        return Ok(());
    }
    if is_read_only(current) {
        return Err(format!(
            "The {what} completed locally, but {name} is now marked read-only; nothing was \
             pushed. Its own Push button remains the explicit override"
        ));
    }
    if !is_pinnable(current) {
        return Err(format!(
            "The {what} completed, but the exact resulting checkout could not be pinned; nothing \
             was pushed"
        ));
    }
    Ok(())
}

/// The message of the whole operation, so that a refused push does not hide the finished history
/// step.
pub fn pushed(method: Method, integrated: &OpResult, push: &OpResult) -> String {
    let (what, at) = (method.label(), short_oid(&integrated.head_oid));
    format!("{what} completed locally at {at}; Push: {}", push.message)
}

/// The push ended without saying what it did.
pub fn push_said_nothing(method: Method, integrated: &OpResult, error: Option<&str>) -> String {
    let (what, at) = (method.label(), short_oid(&integrated.head_oid));
    let reason = error.map(|error| format!(": {error}")).unwrap_or_default();
    format!(
        "{what} completed locally at {at}, but Push returned no result{reason}; nothing was pushed"
    )
}

/// The user stopped the operation between the history step and the push.
pub fn stopped_before_push(method: Method, integrated: &OpResult) -> String {
    let (what, at) = (method.label(), short_oid(&integrated.head_oid));
    format!("{what} completed locally at {at}; you stopped before Push, so nothing was pushed")
}
