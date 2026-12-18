//! How old a row's picture of the remote is. "In sync" means as of that moment, never now.

use crate::time;
use gitdash_core::Repo;

/// Past this the row itself says how old the picture is.
const DOUBTED_AFTER: i64 = 24 * 60 * 60;

/// When GitDash last heard from the remote, or 0. A background check that found nothing new does
/// not fetch, so it is known only to this session.
pub fn checked_at(repo: &Repo, checked_this_session: i64) -> i64 {
    repo.last_fetch.max(checked_this_session)
}

/// For hover text. A repository with no remote has nothing to say.
pub fn help(repo: &Repo, checked_at: i64, now_millis: i64) -> Option<String> {
    let said = if checked_at > 0 {
        format!("Remote checked {}", time::relative(checked_at, now_millis))
    } else {
        // Not "never": a fetch that fails also erases the record of the last one that worked.
        "No fetch on record: none has reached the remote, or a later one that could not \
         reach it erased the record"
            .to_string()
    };
    has_remote(repo).then_some(said)
}

/// The same in a few words, beside the remote's own name.
pub fn label(repo: &Repo, checked_at: i64, now_millis: i64) -> Option<String> {
    let said = if checked_at > 0 {
        format!("checked {}", time::relative(checked_at, now_millis))
    } else {
        "no fetch on record".to_string()
    };
    has_remote(repo).then_some(said)
}

/// The few characters a row spends on it, and only when the picture is old enough to doubt.
pub fn mark(repo: &Repo, checked_at: i64, now_millis: i64) -> Option<String> {
    let doubted = checked_at <= 0 || now_millis - checked_at * 1_000 > DOUBTED_AFTER * 1_000;
    (has_remote(repo) && doubted).then(|| time::compact_age(checked_at, now_millis))
}

fn has_remote(repo: &Repo) -> bool {
    !repo.remotes.is_empty()
}
