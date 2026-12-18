//! What stands around an open repository: its header, the ways to look at it, and the actions at
//! the bottom.

use crate::commands::WindowCommand;
use crate::operation::divergence;
use crate::platform::DesktopPlatform;
use crate::repository::{freshness, identity, state};
use crate::repository_catalog::row::ExitKind;
use gitdash_core::Repo;
use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;

/// Under the "Uncommitted" filter, when the last repository in it has become clean.
pub const NOTHING_LEFT: &str = "Nothing uncommitted is left in this list.";
pub const NO_DIFF: &str = "The engine returned no diff.";

/// Which files the left column lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Source {
    #[default]
    Changes,
    Stash,
    Worktrees,
}

/// What the wide pane shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Tab {
    #[default]
    Content,
    Graph,
}

/// The two panes a person types into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum DockTab {
    #[default]
    Agent,
    Term,
}

impl Source {
    pub const ALL: [Self; 3] = [Self::Changes, Self::Stash, Self::Worktrees];
}

impl Tab {
    pub const ALL: [Self; 2] = [Self::Content, Self::Graph];
}

impl DockTab {
    pub const ALL: [Self; 2] = [Self::Agent, Self::Term];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub title: String,
    pub accessible_name: String,
    /// `↑3`, only where there is something.
    pub ahead: Option<String>,
    pub behind: Option<String>,
    pub read_only: Option<ReadOnlyMark>,
    /// The remote and how old the picture of it is. "In sync" is only ever "as of then".
    pub remote: String,
    pub remote_help: String,
    pub sources: Vec<SourceChoice>,
    pub tabs: Vec<TabChoice>,
    pub dock_tabs: Vec<DockChoice>,
    /// What the wide pane says while the stash source has no entry picked.
    pub stash_pick_title: String,
    pub stash_pick_hint: String,
    pub actions: FrameActions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ReadOnlyMark {
    pub text: String,
    pub help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SourceChoice {
    pub id: Source,
    pub title: String,
    pub shortcut: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TabChoice {
    pub id: Tab,
    pub title: String,
    pub shortcut: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DockChoice {
    pub id: DockTab,
    pub title: String,
    pub help: String,
}

/// The actions are also unavailable while anything runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FrameActions {
    /// The state rules out the three verbs.
    Exit(Exit),
    Transfer(FrameTransfer),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Exit {
    pub title: String,
    pub explanation: String,
    pub solution: Option<String>,
    pub accessible_name: String,
    /// The one way on, where this state has one.
    pub action: Option<ExitAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ExitAction {
    pub id: ExitKind,
    pub label: String,
    pub help: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FrameTransfer {
    pub pull_help: String,
    pub sync_help: String,
    pub push_help: String,
    pub can_push: bool,
    /// Commits to push, for the button's own number.
    #[specta(type = Number)]
    pub to_push: i64,
}

impl Frame {
    /// `repo` carries the newest counts, which can be newer than the list's.
    pub fn of(
        repo: &Repo,
        checked_at: i64,
        auto_stash: bool,
        now_millis: i64,
        platform: DesktopPlatform,
    ) -> Self {
        let title = identity::title(repo).to_string();
        let age = freshness::label(repo, checked_at, now_millis);
        let remote = [Some(repo.remote.clone()), age]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let arrow = |arrow: char, count: i64| (count > 0).then(|| format!("{arrow}{count}"));
        Self {
            accessible_name: format!("{title} — repository details"),
            title,
            ahead: arrow('↑', repo.ahead),
            behind: arrow('↓', repo.behind),
            read_only: state::is_read_only(repo).then(|| ReadOnlyMark {
                text: "read-only".to_string(),
                help: "The remote will not take a push from you. Batch pushes leave it out; the \
                       Push button below still tries"
                    .to_string(),
            }),
            remote_help: match freshness::help(repo, checked_at, now_millis) {
                Some(help) => format!("{remote}\n\n{help}"),
                None => remote.clone(),
            },
            remote,
            sources: numbered(Source::ALL)
                .map(|(digit, id)| SourceChoice {
                    id,
                    title: source_title(id, repo),
                    shortcut: platform.alt_shortcut(digit),
                })
                .collect(),
            tabs: numbered(Tab::ALL)
                .map(|(digit, id)| TabChoice {
                    id,
                    title: match id {
                        Tab::Content => "Content",
                        Tab::Graph => "Graph",
                    }
                    .to_string(),
                    shortcut: platform.shortcut(digit, false),
                })
                .collect(),
            dock_tabs: DockTab::ALL
                .map(|id| {
                    let title = match id {
                        DockTab::Agent => "Agent",
                        DockTab::Term => "Terminal",
                    };
                    DockChoice {
                        id,
                        title: title.to_string(),
                        help: format!(
                            "{title} — press again to put it away ({})",
                            platform.shortcut('j', false)
                        ),
                    }
                })
                .into(),
            stash_pick_title: "Pick a stash entry".to_string(),
            stash_pick_hint: "What it holds — the changes it would put back — appears here."
                .to_string(),
            actions: FrameActions::of(repo, auto_stash, platform),
        }
    }
}

fn numbered<T, const N: usize>(choices: [T; N]) -> impl Iterator<Item = (char, T)> {
    ('1'..).zip(choices)
}

/// A count stands on the two that are easily forgotten. It leaves out the main work tree, which is
/// in that list only for orientation.
fn source_title(source: Source, repo: &Repo) -> String {
    let (title, count) = match source {
        Source::Changes => ("Changes", 0),
        Source::Stash => ("Stash", repo.stash),
        Source::Worktrees => ("Work trees", repo.worktrees),
    };
    match count {
        count if count > 0 => format!("{title} ({count})"),
        _ => title.to_string(),
    }
}

impl FrameActions {
    pub fn of(repo: &Repo, auto_stash: bool, platform: DesktopPlatform) -> Self {
        if !state::can_update(repo) {
            return Self::Exit(Exit::skipped(repo));
        }
        if state::sync_situation(repo) == state::SyncSituation::Diverged {
            return Self::Exit(Exit::diverged(repo));
        }
        Self::Transfer(FrameTransfer::of(repo, auto_stash, platform))
    }
}

impl Exit {
    fn skipped(repo: &Repo) -> Self {
        let branch = &repo.branch;
        let (explanation, action) = if state::can_publish_project(repo) {
            (
                "This committed branch has no remote; publishing creates or attaches one, then \
                 sets its upstream.",
                Some(ExitAction {
                    id: ExitKind::PublishProject,
                    label: "Publish project…".to_string(),
                    help: Some(format!(
                        "Create or attach an empty remote and publish {branch}"
                    )),
                }),
            )
        } else if state::can_publish_branch(repo) {
            (
                "Pull and Sync need an upstream; publishing the branch sets one.",
                Some(ExitAction {
                    id: ExitKind::PublishBranch,
                    label: "Publish branch…".to_string(),
                    help: Some(format!(
                        "Push {branch} for the first time and set its upstream"
                    )),
                }),
            )
        } else {
            ("Pull, Sync and Push have nothing to act on here.", None)
        };
        Self {
            title: repo.skip.clone(),
            explanation: explanation.to_string(),
            solution: None,
            accessible_name: repo.skip.clone(),
            action,
        }
    }

    fn diverged(repo: &Repo) -> Self {
        let guidance = divergence::guidance(repo);
        Self {
            title: format!(
                "History diverged · ↑{} local · ↓{} remote",
                repo.ahead, repo.behind
            ),
            explanation: format!("{} {}", guidance.pull, guidance.push),
            solution: Some(guidance.solution.to_string()),
            accessible_name: guidance.sentence(),
            action: Some(ExitAction {
                id: ExitKind::Resolve,
                label: "Resolve…".to_string(),
                help: None,
            }),
        }
    }
}

impl FrameTransfer {
    fn of(repo: &Repo, auto_stash: bool, platform: DesktopPlatform) -> Self {
        let keys = |command: WindowCommand| command.shortcut_text(platform);
        let keeps = if auto_stash {
            "Auto stash moves tracked changes to an exact backup first, then verifies their \
             restoration; New and ignored files stay in place and any overlap stops"
        } else {
            "Git preserves disjoint staged and unstaged changes, New files, and ignored paths in \
             place and stops before overwriting an overlap"
        };
        let (upstream, pull) = (&repo.upstream, keys(WindowCommand::Pull));
        let push = keys(WindowCommand::Push);
        let read_only_remote = match repo.push_access_remote.as_str() {
            "" => "Its remote",
            remote => remote,
        };
        Self {
            pull_help: if state::is_dirty(repo) {
                format!("Try a fast-forward from {upstream}; {keeps} ({pull})")
            } else {
                format!("Fast-forward from {upstream} ({pull})")
            },
            sync_help: format!(
                "Recheck the remote, then move in the one confirmed direction ({})",
                keys(WindowCommand::SaveOrSync)
            ),
            push_help: if repo.behind > 0 {
                format!("Remote has new commits — Pull first ({push})")
            } else if state::is_read_only(repo) {
                format!(
                    "{read_only_remote} is recorded read-only, so batch pushes leave it out — \
                     press to push anyway ({push})"
                )
            } else {
                format!("Push local commits ({push})")
            },
            can_push: repo.ahead > 0 && repo.behind == 0,
            to_push: repo.ahead,
        }
    }
}

/// A way to the next or the previous repository of the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Step {
    pub path: Option<String>,
    pub help: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Previous,
    Next,
}

impl Step {
    pub fn of(direction: Direction, to: Option<&Repo>, platform: DesktopPlatform) -> Self {
        let (word, key, end) = match direction {
            Direction::Previous => ("Previous", '[', "First in the list"),
            Direction::Next => ("Next", ']', "Last in the list"),
        };
        Self {
            path: to.map(|repo| repo.path.clone()),
            help: match to {
                Some(repo) => format!(
                    "{word} in the list: {} ({})",
                    identity::folder_name(repo),
                    platform.shortcut(key, false)
                ),
                None => end.to_string(),
            },
        }
    }
}

/// The path to step to from `current`, or nothing at either end.
///
/// `order` is the list as it is drawn. A repository can leave it while it is open: a commit takes it
/// out of "Uncommitted". Stepping then goes on from where it stood, which `remembered` still knows:
/// the last order that held it.
pub fn step_target<'a>(
    order: &'a [String],
    remembered: &'a [String],
    current: &str,
    direction: Direction,
) -> Option<&'a str> {
    let in_list = |path: &&String| order.contains(path);
    let from = |list: &'a [String]| list.iter().position(|path| path == current);
    if let Some(at) = from(order) {
        let to = match direction {
            Direction::Previous => at.checked_sub(1)?,
            Direction::Next => at + 1,
        };
        return order.get(to).map(String::as_str);
    }
    let at = from(remembered)?;
    let to = match direction {
        Direction::Previous => remembered[..at].iter().rev().find(in_list),
        Direction::Next => remembered[at + 1..].iter().find(in_list),
    };
    to.map(String::as_str)
}
