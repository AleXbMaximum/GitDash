//! What Push and Sync would do, decided from what a fetch has just found.
//!
//! The fetch comes before the question. Asked the other way round, the user would confirm old
//! numbers, or agree to push a repository that only becomes ready while it is being fetched.

use crate::operation::receipt::Receipt;
use crate::repository::state::{can_update, has_commits_to_push, is_dirty};
use crate::repository::state::{is_pinnable, is_read_only};
use gitdash_core::{OpResult, Repo, Status};
use std::collections::HashMap;

/// For [`Fetched::no_result`], when the fetch did not say why either.
pub const NOTHING_SAID: &str = "The fetch returned no result for this repository";

/// What was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Push on one repository. It may override that repository's read-only mark.
    PushOne,
    /// Sync on one repository that only has commits to send.
    SyncOne,
    PushSelected,
    SyncSelected {
        auto_stash: bool,
    },
}

/// What fetching the pressed repositories found.
pub struct Fetched {
    /// As they were when the user pressed.
    pub pressed: Vec<Repo>,
    /// As they are after the fetch, by path, or why they could not be read.
    pub fresh: Result<HashMap<String, Repo>, String>,
    /// What the fetch did, by path.
    pub results: HashMap<String, OpResult>,
    /// What to say about a repository the fetch left no result for.
    pub no_result: String,
}

/// What is to happen to each repository. Applying a plan changes no other and does nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub press: Press,
    pub targets: Vec<Target>,
    /// The fetch found every repository exactly as the press saw it.
    pub unchanged_since_press: bool,
    /// A new checkout, commit or permission needs an explicit decision after fetch.
    pub requires_review: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub repo: Repo,
    pub verdict: Verdict,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pull,
    Push,
    /// Nothing is waiting in either direction.
    Level,
    /// Push cannot go first.
    Behind,
    /// There is something to pull, but also uncommitted work, and auto stash is off.
    Dirty,
    Diverged,
    ReadOnly,
    Unavailable,
    Blocked(Problem),
    FetchFailed(Problem),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    /// What the fetch did, when that is the problem. It holds Git's own words.
    pub receipt: Option<Box<Receipt>>,
}

impl Plan {
    pub fn of(press: Press, fetched: &Fetched) -> Self {
        let target = |pressed: &Repo| match fetched.after(pressed) {
            Ok(repo) => Target {
                verdict: verdict(press, repo),
                repo: repo.clone(),
            },
            Err(target) => *target,
        };
        Self {
            press,
            targets: fetched.pressed.iter().map(target).collect(),
            unchanged_since_press: fetched.found_no_change(press),
            requires_review: fetched.fresh.as_ref().is_ok_and(|fresh| {
                fetched.pressed.iter().any(|repo| {
                    fresh.get(&repo.path).is_some_and(|now| {
                        !same_checkout(repo, now) || now.push_access != repo.push_access
                    })
                })
            }),
        }
    }

    pub fn pulls(&self) -> impl Iterator<Item = &Repo> {
        self.with(Verdict::Pull)
    }

    pub fn pushes(&self) -> impl Iterator<Item = &Repo> {
        self.with(Verdict::Push)
    }

    fn with(&self, verdict: Verdict) -> impl Iterator<Item = &Repo> {
        let targets = self.targets.iter();
        let matching = targets.filter(move |target| target.verdict == verdict);
        matching.map(|target| &target.repo)
    }

    pub fn has_work(&self) -> bool {
        self.targets.iter().any(Target::is_work)
    }

    /// Every repository is up to date, and there is nothing to tell.
    pub fn is_all_level(&self) -> bool {
        let level = |target: &Target| target.verdict == Verdict::Level;
        !self.targets.is_empty() && self.targets.iter().all(level)
    }

    /// There is something to do and nothing in it to decide or to worry about, so its confirmation
    /// may count down and start by itself.
    pub fn is_routine(&self) -> bool {
        let decided = |target: &Target| target.is_work() || target.verdict == Verdict::Level;
        self.has_work()
            && !self.requires_review
            && self.targets.iter().all(decided)
            && !self.overrides_read_only()
            && !self.stashes_work()
    }

    /// A routine plan whose confirmation would only repeat what the row already showed.
    pub fn applies_at_once(&self) -> bool {
        self.unchanged_since_press && self.is_routine()
    }

    /// The one push that goes against a mark, so a person confirms it.
    fn overrides_read_only(&self) -> bool {
        self.pushes().any(is_read_only)
    }

    /// Uncommitted work is moved aside for the pull and back again, so a person confirms it.
    pub fn stashes_work(&self) -> bool {
        self.press == Press::SyncSelected { auto_stash: true } && self.pulls().any(is_dirty)
    }
}

impl Target {
    pub fn is_work(&self) -> bool {
        matches!(self.verdict, Verdict::Pull | Verdict::Push)
    }
}

impl Press {
    pub fn is_sync_of_selection(self) -> bool {
        matches!(self, Self::SyncSelected { .. })
    }
}

impl Fetched {
    /// The repository after a fetch that worked, or what stands in the way of deciding.
    fn after(&self, pressed: &Repo) -> Result<&Repo, Box<Target>> {
        let fresh = self.fresh.as_ref().ok();
        let repo = fresh.and_then(|fresh| fresh.get(&pressed.path));
        let target = |repo: &Repo, verdict| {
            Err(Box::new(Target {
                repo: repo.clone(),
                verdict,
            }))
        };
        let Some(result) = self.results.get(&pressed.path) else {
            let problem = Problem::new(self.no_result.clone());
            return target(pressed, Verdict::FetchFailed(problem));
        };
        match result.status {
            Status::Fetched => {}
            Status::Failed => {
                let verdict = Verdict::FetchFailed(Problem::from(result));
                return target(repo.unwrap_or(pressed), verdict);
            }
            _ => {
                let verdict = Verdict::Blocked(Problem::from(result));
                return target(repo.unwrap_or(pressed), verdict);
            }
        }
        match (repo, &self.fresh) {
            (Some(repo), _) if pressed.remote_url != repo.remote_url => target(
                pressed,
                Verdict::Blocked(Problem::new(
                    "The remote URL changed during fetch. Review the repository again.".into(),
                )),
            ),
            (Some(repo), _) => Ok(repo),
            (None, Err(reason)) => {
                let message =
                    format!("Fetched, but GitDash could not re-read the repository: {reason}");
                target(pressed, Verdict::Blocked(Problem::new(message)))
            }
            (None, Ok(_)) => {
                let message = "The repository was no longer available after fetching".to_string();
                target(pressed, Verdict::Blocked(Problem::new(message)))
            }
        }
    }

    /// A repository with no fresh reading counts as changed: nothing shows that it is not.
    fn found_no_change(&self, press: Press) -> bool {
        let Ok(fresh) = &self.fresh else {
            return self.pressed.is_empty();
        };
        self.pressed.iter().all(|pressed| {
            let fresh = fresh.get(&pressed.path);
            fresh.is_some_and(|fresh| is_the_same(pressed, fresh, press))
        })
    }
}

impl Problem {
    fn new(message: String) -> Self {
        let receipt = None;
        Self { message, receipt }
    }
}

impl From<&OpResult> for Problem {
    fn from(result: &OpResult) -> Self {
        Self {
            message: result.message.clone(),
            receipt: Some(Box::new(Receipt::from(result))),
        }
    }
}

fn same_checkout(pressed: &Repo, fresh: &Repo) -> bool {
    fresh.branch == pressed.branch
        && fresh.upstream_local_ref == pressed.upstream_local_ref
        && fresh.upstream_remote == pressed.upstream_remote
        && fresh.upstream_remote_ref == pressed.upstream_remote_ref
        && fresh.head_oid == pressed.head_oid
        && fresh.remote_url == pressed.remote_url
}

fn is_the_same(pressed: &Repo, fresh: &Repo, press: Press) -> bool {
    // It decides between a pull and leaving the repository alone, which only Sync does.
    let dirt_matters = press.is_sync_of_selection();
    same_checkout(pressed, fresh)
        && fresh.upstream_oid == pressed.upstream_oid
        && fresh.ahead == pressed.ahead
        && fresh.behind == pressed.behind
        && fresh.push_access == pressed.push_access
        && (!dirt_matters || is_dirty(fresh) == is_dirty(pressed))
}

fn verdict(press: Press, repo: &Repo) -> Verdict {
    if !can_update(repo) {
        return Verdict::Unavailable;
    }
    match press {
        Press::SyncSelected { auto_stash } => sync_verdict(repo, auto_stash),
        Press::PushOne => push_verdict(repo, true),
        Press::SyncOne | Press::PushSelected => push_verdict(repo, false),
    }
}

fn push_verdict(repo: &Repo, read_only_too: bool) -> Verdict {
    match (repo.ahead > 0, repo.behind > 0) {
        (true, true) => Verdict::Diverged,
        (false, true) => Verdict::Behind,
        _ if !has_commits_to_push(repo) => Verdict::Level,
        _ if is_read_only(repo) && !read_only_too => Verdict::ReadOnly,
        _ if !is_pinnable(repo) => Verdict::Blocked(Problem::new(
            "The exact branch, upstream, or commit identity could not be pinned".to_string(),
        )),
        _ => Verdict::Push,
    }
}

fn sync_verdict(repo: &Repo, auto_stash: bool) -> Verdict {
    match (repo.ahead > 0, repo.behind > 0) {
        _ if !is_pinnable(repo) => Verdict::Blocked(Problem::new(
            "The exact branch, upstream, configured remote/ref or commits could not be pinned"
                .to_string(),
        )),
        (true, true) => Verdict::Diverged,
        (false, true) if is_dirty(repo) && !auto_stash => Verdict::Dirty,
        (false, true) => Verdict::Pull,
        _ if !has_commits_to_push(repo) => Verdict::Level,
        _ if is_read_only(repo) => Verdict::ReadOnly,
        _ => Verdict::Push,
    }
}
