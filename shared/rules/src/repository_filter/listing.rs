//! The list itself: groups, counts, and what each batch button would act on.

use super::choices::{matches_search, SortOrder, StatusFilter, ViewMode};
use crate::name_order;
use crate::repository::{family, identity, state};
use crate::workspaces::WorkspaceRules;
use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;
use std::cmp::Reverse;
use std::collections::HashSet;

/// Everything the list depends on.
pub struct Input<'a> {
    /// In the order the engine reported them, and only those in the active workspace.
    pub repos: Vec<&'a Repo>,
    pub hidden: &'a HashSet<String>,
    pub show_hidden: bool,
    pub search: &'a str,
    pub statuses: &'a [StatusFilter],
    /// Repositories whose last operation warned or failed.
    pub problems: &'a HashSet<String>,
    pub view: ViewMode,
    pub sort: SortOrder,
    pub pinned: &'a HashSet<String>,
    pub keep_pinned: bool,
    pub selected: &'a HashSet<String>,
    pub auto_stash: bool,
}

pub struct Listing<'a> {
    /// Current workspace, search and hidden scope before applying statuses.
    pub total: usize,
    pub pinned_count: usize,
    pub keep_pinned: bool,
    /// These pins are shown for reference only. They do not widen any batch.
    pub extra_pins: HashSet<&'a str>,
    pub visible: Vec<&'a Repo>,
    /// How many repositories each filter would show, in the order of [`StatusFilter::ALL`].
    pub counts: [usize; StatusFilter::ALL.len()],
    pub groups: Vec<Group<'a>>,
    /// Work trees drawn under their main repository.
    pub children: HashSet<&'a str>,
    /// Rows that show what is true of their whole family.
    pub leads: HashSet<&'a str>,
    /// Status matches that can be updated, whether selected or not.
    pub updatable: Vec<&'a Repo>,
    /// Matching, selected and updatable: what Fetch acts on.
    pub actionable: Vec<&'a Repo>,
    pub pullable: Vec<&'a Repo>,
    pub pushable: Vec<&'a Repo>,
    pub syncable: Vec<&'a Repo>,
    /// Status matches with something to push, whether selected or not.
    pub pushable_visible: Vec<&'a Repo>,
}

pub struct Group<'a> {
    /// Tells groups apart. A title cannot: an account may be called "Pinned".
    pub id: String,
    pub kind: GroupKind,
    pub title: String,
    /// The account this group is about, where its remotes name one.
    pub account: Option<String>,
    pub repos: Vec<&'a Repo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum GroupKind {
    Pinned,
    Owner,
    Folder,
}

impl GroupKind {
    /// The workspace rule that would describe this group for good, where there is one.
    pub fn rules(self, title: &str) -> Option<WorkspaceRules> {
        if title == identity::ROOT_FOLDER {
            return None;
        }
        let mut rules = WorkspaceRules::default();
        match self {
            Self::Owner => rules.owners.push(title.to_string()),
            Self::Folder => rules.prefixes.push(title.to_string()),
            Self::Pinned => return None,
        }
        Some(rules)
    }
}

struct Scope<'a> {
    problems: &'a HashSet<String>,
    leads: HashSet<&'a str>,
}

impl Scope<'_> {
    fn matches(&self, repo: &Repo, filter: StatusFilter) -> bool {
        let diverged = repo.ahead > 0 && repo.behind > 0;
        match filter {
            StatusFilter::Behind => repo.behind > 0,
            StatusFilter::Ahead => repo.ahead > 0,
            StatusFilter::Dirty => state::is_dirty(repo),
            StatusFilter::Problem => {
                !state::can_update(repo)
                    || self.problems.contains(&repo.path)
                    || diverged
                    || (repo.ahead > 0 && state::is_read_only(repo))
            }
            StatusFilter::OtherBranches => {
                !repo.unpushed_branches.is_empty() && self.leads.contains(repo.path.as_str())
            }
            StatusFilter::Stash => repo.stash > 0,
            StatusFilter::Diverged => diverged,
        }
    }
}

impl<'a> Listing<'a> {
    pub fn of(input: &Input<'a>) -> Self {
        let mut base = input.repos.clone();
        base.retain(|repo| {
            (input.show_hidden || !input.hidden.contains(&repo.path))
                && matches_search(repo, input.search)
        });
        let scope = Scope {
            problems: input.problems,
            leads: family::leads(&base),
        };
        let total = base.len();
        let mut pinned_count = 0;
        let mut extra_pins = HashSet::new();
        let mut counts = [0; StatusFilter::ALL.len()];
        // Count against the entire scope and retain each matching repository only once.
        let mut visible = base;
        visible.retain(|repo| {
            let mut include = input.statuses.is_empty();
            for (id, count) in StatusFilter::ALL.into_iter().zip(&mut counts) {
                if scope.matches(repo, id) {
                    *count += 1;
                    include |= input.statuses.contains(&id);
                }
            }
            if input.pinned.contains(&repo.path) {
                pinned_count += 1;
                if !include && input.keep_pinned {
                    extra_pins.insert(repo.path.as_str());
                    return true;
                }
            }
            include
        });

        let groups = groups(input, &visible);
        // In the order they are drawn, so a family split over two groups says it once, above.
        let drawn: Vec<&Repo> = groups
            .iter()
            .flat_map(|group| &group.repos)
            .copied()
            .collect();

        let only = |from: &[&'a Repo], test: &dyn Fn(&Repo) -> bool| -> Vec<&'a Repo> {
            from.iter().copied().filter(|repo| test(repo)).collect()
        };
        let can_pull = |repo: &Repo| state::can_pull(repo, input.auto_stash);
        let updatable = only(&visible, &|repo| {
            state::can_update(repo) && !extra_pins.contains(repo.path.as_str())
        });
        let actionable = only(&updatable, &|repo| input.selected.contains(&repo.path));
        Self {
            total,
            pinned_count,
            keep_pinned: input.keep_pinned,
            extra_pins,
            counts,
            children: children(&groups),
            leads: family::leads(&drawn),
            pullable: only(&actionable, &can_pull),
            pushable: only(&actionable, &state::can_push),
            syncable: only(&actionable, &|repo| can_pull(repo) || state::can_push(repo)),
            pushable_visible: only(&updatable, &state::can_push),
            visible,
            groups,
            updatable,
            actionable,
        }
    }
}

/// Commits that pulling or pushing these would move. Each can go one way only.
pub fn commits_to_move(repos: &[&Repo]) -> i64 {
    repos.iter().map(|repo| repo.ahead + repo.behind).sum()
}

fn groups<'a>(input: &Input<'a>, visible: &[&'a Repo]) -> Vec<Group<'a>> {
    let (pinned, others): (Vec<&Repo>, Vec<&Repo>) = visible
        .iter()
        .copied()
        .partition(|repo| input.pinned.contains(&repo.path));

    let mut groups: Vec<Group> = Vec::new();
    for repo in others {
        let (kind, name, title) = match input.view {
            ViewMode::Owner => (GroupKind::Owner, "owner", identity::owner(repo)),
            ViewMode::Path => {
                let folder = identity::top_folder(repo).to_string();
                (GroupKind::Folder, "folder", folder)
            }
        };
        let at = groups.iter().position(|group| group.title == title);
        let at = at.unwrap_or_else(|| {
            groups.push(Group {
                id: format!("{name}:{title}"),
                kind,
                title,
                account: None,
                repos: Vec::new(),
            });
            groups.len() - 1
        });
        let group = &mut groups[at];
        if kind == GroupKind::Owner && !identity::remote_account(repo).is_empty() {
            group.account = Some(group.title.clone());
        }
        group.repos.push(repo);
    }
    groups.sort_by(|a, b| {
        // By account, the biggest first: that is where the user's own work is.
        let size = |group: &Group| match input.view {
            ViewMode::Owner => Reverse(group.repos.len()),
            ViewMode::Path => Reverse(0),
        };
        size(a)
            .cmp(&size(b))
            .then_with(|| name_order::compare(&a.title, &b.title))
    });
    if !pinned.is_empty() {
        let pinned = Group {
            id: "pinned".to_string(),
            kind: GroupKind::Pinned,
            title: "Pinned".to_string(),
            account: None,
            repos: pinned,
        };
        groups.insert(0, pinned);
    }
    for group in &mut groups {
        match input.sort {
            SortOrder::Name => group
                .repos
                .sort_by_cached_key(|repo| name_order::key(&repo.rel)),
            SortOrder::Recent => group.repos.sort_by_key(|repo| Reverse(repo.last_commit)),
        }
        group.repos = family::beside_main(&group.repos);
    }
    groups
}

fn children<'a>(groups: &[Group<'a>]) -> HashSet<&'a str> {
    let mut children = HashSet::new();
    for group in groups {
        let here: HashSet<&str> = group.repos.iter().map(|repo| repo.path.as_str()).collect();
        let under_main = group
            .repos
            .iter()
            .filter(|repo| repo.worktree && here.contains(repo.main_path.as_str()));
        children.extend(under_main.map(|repo| repo.path.as_str()));
    }
    children
}
