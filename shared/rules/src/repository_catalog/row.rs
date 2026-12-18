//! Everything one repository's row says, whether it is drawn as a row or as a card.
//!
//! It depends on the repository, on the time, and on nothing the user does to the list. Which rows
//! are selected, pinned or indented is the listing's to say.

use super::badges::Badge;
use crate::credentials::{CredentialAccount, SignedOut};
use crate::operation::divergence;
use crate::repository::branches::{self, BranchMenu};
use crate::repository::{freshness, identity, state};
use crate::time::{self, Now};
use crate::wording::{commits, compact_count};
use crate::working_tree::summary::{self, ChangeSummary};
use gitdash_core::{PushAccess, Repo};
use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;

const STALE_AFTER: i64 = 90 * 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub transfer_generation: u32,
    pub path: String,
    pub rel: String,
    pub title: String,
    /// The row takes part in Fetch, Pull and Push. Any other is dimmed and says why in `skip`.
    pub can_update: bool,
    pub skip: String,
    pub account: Option<Account>,
    pub branch: BranchPicker,
    /// In the order they are drawn.
    pub badges: Vec<Badge>,
    pub last_commit: LastCommit,
    /// Drawn only where the row has no receipt.
    pub remote_age: Option<RemoteAge>,
    pub changes: Option<ChangeSummary>,
    pub actions: Actions,
    pub pull_with: PullWith,
    pub push_access: PushAccessMenu,
    pub web_address: Option<String>,
    /// The hover text of "Remote" in the Open in menu: the address, or why there is none.
    pub web_address_help: String,
    /// Empty when there is none.
    pub remote: String,
    /// The account a failed sign-in can be repaired for, by name.
    pub sign_in: Option<String>,
    /// GitDash holds no credential for the account this repository's remote belongs to.
    pub signed_out: Option<SignedOut>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// As `identity::owner` gives it.
    pub owner: String,
    pub label: String,
    pub help: String,
    /// The chip's colour, from `identity::palette`.
    pub palette: u32,
}

/// The branch name, which is also where the branch is changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct BranchPicker {
    pub label: String,
    pub help: String,
    pub local: BranchChoices,
    /// Branches that are only on a remote.
    pub remote: BranchChoices,
    /// The heading over `remote`.
    pub remote_title: String,
    pub can_create: bool,
    pub create_help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct BranchChoices {
    pub top: Vec<BranchChoice>,
    pub groups: Vec<BranchChoiceGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct BranchChoiceGroup {
    pub name: String,
    pub branches: Vec<BranchChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct BranchChoice {
    pub branch: String,
    pub title: String,
    pub current: bool,
    /// Why this branch cannot be switched to.
    pub busy: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct LastCommit {
    /// Seconds, or 0 in a repository without commits.
    #[specta(type = Number)]
    pub unix: i64,
    pub text: String,
    pub help: String,
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RemoteAge {
    pub text: String,
    pub help: String,
}

/// The verbs at the end of a row. They are also unavailable while anything runs, which is true of
/// every row at once and so is not repeated here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Actions {
    /// Takes the place of the three verbs where a repository's state leaves one thing to do.
    pub exit: Option<StateExit>,
    /// Absent where there is an `exit`, and for a repository that cannot be updated.
    pub transfer: Option<Transfer>,
    pub details_help: String,
    pub fetch_all_remotes_help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub sync: Verb,
    pub push: Verb,
    pub pull: Verb,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Verb {
    pub help: String,
    pub available: bool,
    /// Nothing is known to be waiting for it. It can still be pressed, which asks the remote again.
    pub quiet: bool,
    #[specta(type = Number)]
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct StateExit {
    pub kind: ExitKind,
    pub title: String,
    /// What pressing it leads to.
    pub solution: String,
    /// The state, for a screen reader.
    pub state: String,
    pub help: String,
    /// `2` or `1.2K`, only where the branch has diverged.
    pub ahead: Option<String>,
    pub behind: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ExitKind {
    Resolve,
    PublishBranch,
    PublishProject,
    Trust,
}

/// Pulling into a diverged branch without pushing afterwards.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PullWith {
    pub available: bool,
    pub merge_help: String,
    pub rebase_help: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PushAccessMenu {
    pub title: String,
    /// Why there is nothing to choose.
    pub unavailable: Option<String>,
    pub choices: Vec<PushAccessChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PushAccessChoice {
    pub access: Access,
    pub title: String,
    pub help: String,
    pub chosen: bool,
}

/// Whether the remote takes a push, where `Unknown` is asked about again by the next fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Access {
    Unknown,
    Writable,
    Readonly,
}

impl From<Access> for PushAccess {
    fn from(access: Access) -> Self {
        match access {
            Access::Unknown => Self::Unknown,
            Access::Writable => Self::Writable,
            Access::Readonly => Self::Readonly,
        }
    }
}

impl Row {
    /// `checked_at` is `freshness::checked_at`.
    pub fn of(
        repo: &Repo,
        checked_at: i64,
        auto_stash: bool,
        accounts: &[CredentialAccount],
        now: &Now,
    ) -> Self {
        let mark = freshness::mark(repo, checked_at, now.millis);
        Self {
            transfer_generation: 0,
            path: repo.path.clone(),
            rel: repo.rel.clone(),
            title: identity::title(repo).to_string(),
            can_update: state::can_update(repo),
            skip: repo.skip.clone(),
            account: Account::of(repo),
            branch: BranchPicker::of(repo),
            badges: Badge::all_of(repo),
            last_commit: LastCommit::of(repo, now),
            remote_age: mark
                .zip(freshness::help(repo, checked_at, now.millis))
                .map(|(text, help)| RemoteAge { text, help })
                .filter(|_| state::can_update(repo)),
            changes: ChangeSummary::of(repo),
            actions: Actions::of(repo, checked_at, auto_stash, now),
            pull_with: PullWith::of(repo),
            push_access: PushAccessMenu::of(repo),
            web_address: identity::web_address(&repo.remote),
            web_address_help: identity::web_address(&repo.remote)
                .unwrap_or_else(|| "Can't work out a web URL for this remote".to_string()),
            remote: repo.remote.clone(),
            sign_in: identity::credential_account(repo),
            signed_out: SignedOut::of(repo, accounts),
        }
    }
}

impl Account {
    fn of(repo: &Repo) -> Option<Self> {
        let owner = identity::owner(repo);
        let help = match repo.ssh_alias.as_str() {
            "" => format!("Account: {owner}"),
            alias => format!("Account: {owner} — via SSH alias {alias}"),
        };
        (!identity::remote_account(repo).is_empty()).then(|| Self {
            label: identity::owner_label(repo),
            palette: identity::palette(&owner),
            owner,
            help,
        })
    }
}

impl BranchPicker {
    pub fn of(repo: &Repo) -> Self {
        let branch = &repo.branch;
        let can_create = !repo.head_oid.is_empty();
        let label = match branch.as_str() {
            "" => "—",
            branch => branch,
        };
        Self {
            label: label.to_string(),
            help: format!("On {branch} — switch branch"),
            local: BranchChoices::of(repo, &repo.branches),
            remote: BranchChoices::of(repo, &branches::remote_only(repo)),
            remote_title: "Only on the remote — switching creates a local branch".to_string(),
            can_create,
            create_help: if can_create {
                format!("Create a branch at {branch} and switch to it")
            } else {
                "A repository with no commits yet has nothing to branch from".to_string()
            },
        }
    }
}

impl BranchChoices {
    fn of(repo: &Repo, branches: &[String]) -> Self {
        let choice = |branch: String, title: &str| BranchChoice {
            title: title.to_string(),
            current: branch == repo.branch,
            busy: branches::is_busy(repo, &branch).then(|| branches::busy_help(&branch)),
            branch,
        };
        let menu = BranchMenu::of(branches);
        let group = |group: branches::BranchGroup| BranchChoiceGroup {
            name: group.name,
            branches: group
                .branches
                .into_iter()
                .map(|branch| choice(branch.clone(), branches::leaf(&branch)))
                .collect(),
        };
        Self {
            top: menu
                .top
                .into_iter()
                .map(|branch| choice(branch.clone(), &branch))
                .collect(),
            groups: menu.groups.into_iter().map(group).collect(),
        }
    }
}

impl LastCommit {
    fn of(repo: &Repo, now: &Now) -> Self {
        let unix = repo.last_commit;
        Self {
            unix,
            text: time::relative(unix, now.millis),
            help: match unix > 0 {
                true => format!("Last commit {}", time::absolute((now.local)(unix))),
                false => "No commits yet".to_string(),
            },
            stale: is_stale(repo, now.millis),
        }
    }
}

pub fn is_stale(repo: &Repo, now_millis: i64) -> bool {
    repo.last_commit > 0 && now_millis - repo.last_commit * 1_000 > STALE_AFTER * 1_000
}

impl Actions {
    fn of(repo: &Repo, checked_at: i64, auto_stash: bool, now: &Now) -> Self {
        let exit = StateExit::of(repo);
        let with_transfer = exit.is_none() && state::can_update(repo);
        // Pull and Sync ask the remote again, so they say how old the present answer is.
        let checked = freshness::help(repo, checked_at, now.millis);
        Self {
            exit,
            transfer: with_transfer.then(|| Transfer::of(repo, checked, auto_stash)),
            details_help: details_help(repo),
            fetch_all_remotes_help: "One pinned fetch per configured remote. Downloads objects \
                                     and updates remote-tracking refs; nothing in the working \
                                     tree moves"
                .to_string(),
        }
    }
}

fn details_help(repo: &Repo) -> String {
    let change = match summary::sentence(repo).as_str() {
        "" => String::new(),
        change => format!(" — {change}"),
    };
    match repo.stash {
        stashes if stashes > 0 && state::can_update(repo) => {
            format!("Show diffs, the commit graph and {stashes} stash entries{change}")
        }
        _ => format!("Show diffs and the commit graph{change}"),
    }
}

impl Transfer {
    fn of(repo: &Repo, checked: Option<String>, auto_stash: bool) -> Self {
        let with_checked = |help: String| match &checked {
            Some(checked) => format!("{help}. {checked}"),
            None => help,
        };
        let read_only = state::is_read_only(repo);
        let read_only_remote = match repo.push_access_remote.as_str() {
            "" => "Its remote",
            remote => remote,
        };
        let (dirty, ahead, behind) = (state::is_dirty(repo), repo.ahead, repo.behind);
        let keeps = if auto_stash {
            "Auto stash moves tracked changes to an exact backup before the fast-forward, then \
             verifies their restoration; New and ignored files stay in place and any overlap stops"
        } else {
            "Git preserves disjoint staged and unstaged changes, New files, and ignored paths in \
             place and stops before overwriting an overlap"
        };

        let sync = if state::sync_situation(repo) == state::SyncSituation::Dirty {
            format!("Sync this repository — {keeps}")
        } else if read_only && ahead > 0 {
            format!(
                "Recheck the fresh state; publication stays blocked because {read_only_remote} is \
                 recorded read-only, so use Push separately to override"
            )
        } else {
            "Sync this repository in its known direction".to_string()
        };
        let push = match ahead {
            0 => "Nothing to push".to_string(),
            _ if read_only => format!(
                "{read_only_remote} is recorded read-only, so batch pushes leave it out — press to \
                 push {} anyway",
                commits(ahead)
            ),
            _ => format!("Push {}", commits(ahead)),
        };
        let pull = match (dirty, behind > 0) {
            (true, true) => format!("Try to pull {} — {keeps}", commits(behind)),
            (true, false) => format!("Recheck the remote; if it is behind, {keeps}"),
            (false, true) => format!("Pull {}", commits(behind)),
            (false, false) => "Pull".to_string(),
        };
        Self {
            sync: Verb {
                help: with_checked(sync),
                available: true,
                quiet: ahead == 0 && behind == 0,
                count: 0,
            },
            push: Verb {
                help: push,
                // Not `can_push`: a remote recorded read-only stays out of batches, and this is
                // the one press that overrides the record.
                available: state::has_commits_to_push(repo),
                quiet: ahead == 0,
                count: ahead,
            },
            pull: Verb {
                help: with_checked(pull),
                available: true,
                quiet: behind == 0,
                count: behind,
            },
        }
    }
}

impl StateExit {
    fn of(repo: &Repo) -> Option<Self> {
        let exit = |kind, title: &str, solution: &str, state: &str, help: String| Self {
            kind,
            title: title.to_string(),
            solution: solution.to_string(),
            state: state.to_string(),
            help,
            ahead: None,
            behind: None,
        };
        if state::sync_situation(repo) == state::SyncSituation::Diverged {
            let guidance = divergence::guidance(repo);
            return Some(Self {
                ahead: Some(compact_count(repo.ahead)),
                behind: Some(compact_count(repo.behind)),
                ..exit(
                    ExitKind::Resolve,
                    "Resolve history",
                    guidance.solution,
                    "History diverged",
                    guidance.sentence(),
                )
            });
        }
        if state::can_update(repo) {
            return None;
        }
        if state::can_trust(repo) {
            return Some(exit(
                ExitKind::Trust,
                "Trust folder",
                "Review first",
                "Repository not trusted by git",
                "Trust this folder: let git open a repository owned by another user account. \
                 Until then nothing inside can be read."
                    .to_string(),
            ));
        }
        if state::can_publish_project(repo) {
            return Some(exit(
                ExitKind::PublishProject,
                "Publish project…",
                "Create or attach remote",
                "Local project has no remote",
                format!(
                    "Publish project {}: attach an empty remote and publish {}. No remote \
                     configured yet.",
                    repo.rel, repo.branch
                ),
            ));
        }
        let several = repo.remotes.len() > 1;
        state::can_publish_branch(repo).then(|| {
            exit(
                ExitKind::PublishBranch,
                "Publish branch",
                if several {
                    "Choose a remote"
                } else {
                    "git push -u"
                },
                "Branch not published",
                format!(
                    "Publish {}: push it for the first time and set its upstream. No upstream \
                     yet — Pull and Sync need one.",
                    repo.branch
                ),
            )
        })
    }
}

impl PullWith {
    fn of(repo: &Repo) -> Self {
        let (upstream, branch) = (&repo.upstream, &repo.branch);
        Self {
            available: !upstream.is_empty() && repo.ahead != 0 && repo.behind != 0,
            merge_help: format!(
                "Fetch {upstream}, then merge it into {branch}. Keeps your commits and adds a \
                 merge commit"
            ),
            rebase_help: format!(
                "Fetch {upstream}, then replay {branch} on top of it. Rewrites your local commits"
            ),
        }
    }
}

impl PushAccessMenu {
    fn of(repo: &Repo) -> Self {
        let remote = &repo.push_access_remote;
        if remote.is_empty() {
            let branch = match repo.branch.as_str() {
                "" => "This checkout",
                branch => branch,
            };
            return Self {
                title: "Push access".to_string(),
                unavailable: Some(format!(
                    "{branch} tracks no remote branch, so there is no push destination to record \
                     access for — set an upstream first"
                )),
                choices: Vec::new(),
            };
        }
        let choice = |access, recorded, title: &str, help: String| PushAccessChoice {
            access,
            title: title.to_string(),
            help,
            chosen: repo.push_access == recorded,
        };
        Self {
            title: format!("Push access to {remote}"),
            unavailable: None,
            choices: vec![
                choice(
                    Access::Unknown,
                    PushAccess::Unknown,
                    "Automatic",
                    format!("Let a fetch settle it by asking {remote}"),
                ),
                choice(
                    Access::Writable,
                    PushAccess::Writable,
                    "Writable",
                    format!("Include it in batch pushes without asking {remote} again"),
                ),
                choice(
                    Access::Readonly,
                    PushAccess::Readonly,
                    "Read-only",
                    format!(
                        "Record {remote} as read-only: keep this repository out of every batch \
                         push and out of the push half of sync. An ahead-only row still offers \
                         its own Push override; after local divergence resolution, that button \
                         returns"
                    ),
                ),
            ],
        }
    }
}
