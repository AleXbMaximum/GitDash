//! The marks between a repository's branch and the end of its line.
//!
//! The line's width belongs to the name and the branch. So a mark that counts things is a number
//! with a card behind it, and only a mark that counts nothing is a word.

use crate::operation::sequencer;
use crate::repository::{identity, state};
use crate::wording::{commits, counted};
use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    /// Chooses the icon and the color.
    pub kind: BadgeKind,
    pub text: String,
    /// For a work tree drawn right under its main repository, which needs no naming there.
    pub short_text: Option<String>,
    pub help: String,
    /// What is counted, where `text` is a number.
    pub card: Option<CountCard>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum BadgeKind {
    /// This is a work tree of another repository.
    LinkedWorkTree,
    /// This repository has work trees.
    WorkTrees,
    /// True of the whole family, so it is drawn only on the row that leads one.
    UnpushedBranches,
    Sequencer,
    Stashes,
    UnusualUpstream,
    ReadOnly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CountCard {
    pub title: String,
    pub lines: Vec<CountLine>,
    /// What the list cannot say for itself.
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CountLine {
    pub name: String,
    pub state: String,
}

impl Badge {
    pub fn all_of(repo: &Repo) -> Vec<Self> {
        let updatable = state::can_update(repo);
        let marks = [
            work_trees(repo),
            unpushed_branches(repo),
            in_progress(repo),
            stashes(repo),
            unusual_upstream(repo).filter(|_| updatable),
            read_only(repo).filter(|_| updatable),
        ];
        marks.into_iter().flatten().collect()
    }

    fn word(kind: BadgeKind, text: String, help: String) -> Self {
        Self {
            kind,
            text,
            short_text: None,
            help,
            card: None,
        }
    }

    fn count(kind: BadgeKind, count: i64, card: CountCard) -> Self {
        let them = if count == 1 { "it" } else { "them" };
        Self {
            kind,
            text: count.to_string(),
            short_text: None,
            help: format!("{}. Show {them}", card.title),
            card: Some(card),
        }
    }
}

fn work_trees(repo: &Repo) -> Option<Badge> {
    if repo.worktree {
        return Some(linked_work_tree(repo));
    }
    if repo.worktrees == 0 {
        return None;
    }
    let mut lines: Vec<CountLine> = repo.busy_branches.iter().map(named).collect();
    let unnamed = repo.worktrees - repo.busy_branches.len() as i64;
    if unnamed > 0 {
        lines.push(CountLine {
            name: String::new(),
            state: format!("{} without a branch name", counted(unnamed, "work tree")),
        });
    }
    let card = CountCard {
        title: counted(repo.worktrees, "work tree"),
        lines,
        note: Some(
            "Other checkouts of this repository, each named by the branch it has checked out."
                .to_string(),
        ),
    };
    Some(Badge::count(BadgeKind::WorkTrees, repo.worktrees, card))
}

fn linked_work_tree(repo: &Repo) -> Badge {
    let main = repo.main_path.rsplit(['/', '\\']);
    let word = "work tree".to_string();
    match main.into_iter().find(|part| !part.is_empty()) {
        Some(main) => Badge {
            short_text: Some(word),
            ..Badge::word(
                BadgeKind::LinkedWorkTree,
                format!("work tree of {main}"),
                format!(
                    "A linked work tree of {main}. It shares that repository's .git, which is why \
                     the same remote appears twice"
                ),
            )
        },
        None => Badge::word(
            BadgeKind::LinkedWorkTree,
            word,
            "A linked work tree — it shares its .git with the main checkout, which is why the \
             same remote shows up twice"
                .to_string(),
        ),
    }
}

fn unpushed_branches(repo: &Repo) -> Option<Badge> {
    let branches = &repo.unpushed_branches;
    let count = branches.len() as i64;
    let checked_out = match repo.branch.as_str() {
        "" => "the checked-out branch",
        branch => branch,
    };
    // Git cannot tell a branch made from a remote one that has moved on since from a branch that
    // was never pushed.
    let unsure = match branches.iter().any(|branch| branch.upstream.is_none()) {
        true => {
            " A branch with no upstream is listed even when it was started from a remote branch \
             that has moved on since."
        }
        false => "",
    };
    let line = |branch: &gitdash_core::UnpushedBranch| CountLine {
        name: branch.name.clone(),
        state: match (&branch.upstream, branch.ahead) {
            (Some(upstream), Some(ahead)) => {
                let remote = upstream
                    .strip_suffix(branch.name.as_str())
                    .and_then(|remote| remote.strip_suffix('/'));
                let upstream = remote.unwrap_or(upstream);
                format!("{} ahead of {upstream}", commits(ahead))
            }
            _ => "no upstream".to_string(),
        },
    };
    let card = CountCard {
        title: match count {
            1 => "1 unpushed branch".to_string(),
            _ => format!("{count} unpushed branches"),
        },
        lines: branches.iter().map(line).collect(),
        note: Some(format!(
            "Push and batch Push send only {checked_out}.{unsure}"
        )),
    };
    (count > 0).then(|| Badge::count(BadgeKind::UnpushedBranches, count, card))
}

fn in_progress(repo: &Repo) -> Option<Badge> {
    const NAMED: usize = 8;
    let operation = repo.sequencer.as_str();
    if operation.is_empty() {
        return None;
    }
    let phrase = sequencer::phrase(operation);
    let conflicts = repo.conflicts.len();
    if conflicts == 0 {
        return Some(Badge::word(
            BadgeKind::Sequencer,
            format!("{operation} paused"),
            format!(
                "There is {phrase} stopped with nothing conflicted — open Details to continue or \
                 abort it"
            ),
        ));
    }
    let mut files: Vec<String> = repo
        .conflicts
        .iter()
        .take(NAMED)
        .map(|file| format!("• {file}"))
        .collect();
    if conflicts > NAMED {
        files.push(format!("• and {} more", conflicts - NAMED));
    }
    Some(Badge::word(
        BadgeKind::Sequencer,
        format!("{operation} conflict"),
        format!(
            "There is {phrase} stopped on {conflicts} conflicted file(s):\n{}\n\nOpen Details to \
             continue, skip or abort it",
            files.join("\n")
        ),
    ))
}

fn stashes(repo: &Repo) -> Option<Badge> {
    let card = CountCard {
        title: match repo.stash {
            1 => "1 stash".to_string(),
            count => format!("{count} stashes"),
        },
        lines: repo.stash_summaries.iter().map(named).collect(),
        note: None,
    };
    (repo.stash > 0).then(|| Badge::count(BadgeKind::Stashes, repo.stash, card))
}

fn unusual_upstream(repo: &Repo) -> Option<Badge> {
    let (upstream, branch) = (&repo.upstream, &repo.branch);
    identity::has_unusual_upstream(repo).then(|| {
        Badge::word(
            BadgeKind::UnusualUpstream,
            format!("↗{upstream}"),
            format!("Tracks {upstream}, not origin/{branch}"),
        )
    })
}

fn read_only(repo: &Repo) -> Option<Badge> {
    let remote = match repo.push_access_remote.as_str() {
        "" => "The remote",
        remote => remote,
    };
    state::is_read_only(repo).then(|| {
        Badge::word(
            BadgeKind::ReadOnly,
            "read-only".to_string(),
            format!(
                "{remote} is recorded read-only: it will not take a push from you. Left out of \
                 every batch push and of the push half of sync. An ahead-only row offers its own \
                 Push override; after diverged history is resolved locally, that button returns. \
                 Change it under Push access in the right-click menu"
            ),
        )
    })
}

fn named(name: impl Into<String>) -> CountLine {
    CountLine {
        name: name.into(),
        state: String::new(),
    }
}
