//! How branches are listed. The engine reports only the 50 most recently used, so these lists are
//! for showing; whether a typed name exists is a question for the engine.

use gitdash_core::Repo;
use serde::Serialize;
use specta::Type;
use std::collections::HashSet;

const TRUNK: [&str; 5] = ["main", "master", "develop", "dev", "trunk"];

/// Git refuses to check a branch out twice, so one that another work tree holds is not offered.
pub fn is_busy(repo: &Repo, branch: &str) -> bool {
    repo.busy_branches.iter().any(|busy| busy == branch)
}

pub fn busy_help(branch: &str) -> String {
    format!("Another work tree of this repository has {branch} checked out")
}

/// Remote branches with no local branch of the same name.
pub fn remote_only(repo: &Repo) -> Vec<String> {
    let local: HashSet<&str> = repo.branches.iter().map(String::as_str).collect();
    let has_local = |branch: &str| {
        branch
            .split_once('/')
            .is_some_and(|(_, name)| local.contains(name))
    };
    let mut branches = repo.remote_branches.clone();
    branches.retain(|branch| !has_local(branch));
    branches
}

pub fn leaf(branch: &str) -> &str {
    branch.rsplit('/').next().unwrap_or(branch)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BranchMenu {
    pub top: Vec<String>,
    pub groups: Vec<BranchGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BranchGroup {
    pub name: String,
    pub branches: Vec<String>,
}

impl BranchMenu {
    pub fn is_empty(&self) -> bool {
        self.top.is_empty() && self.groups.is_empty()
    }

    /// Trunk branches first, then the most recent, with branches that share a prefix folded into
    /// groups. A prefix with a single branch stays unfolded: a submenu would hide the one row it
    /// saves.
    pub fn of(branches: &[String]) -> Self {
        let mut ordered: Vec<&String> = branches.iter().collect();
        ordered.sort_by_key(|branch| trunk_rank(branch));
        let prefix = |branch: &str| -> Option<String> {
            let (prefix, _) = branch.rsplit_once('/')?;
            (trunk_rank(branch) == TRUNK.len()).then(|| prefix.to_string())
        };

        let mut groups: Vec<BranchGroup> = Vec::new();
        for branch in &ordered {
            let Some(name) = prefix(branch) else { continue };
            match groups.iter_mut().find(|group| group.name == name) {
                Some(group) => group.branches.push(branch.to_string()),
                None => groups.push(BranchGroup {
                    name,
                    branches: vec![branch.to_string()],
                }),
            }
        }
        groups.retain(|group| group.branches.len() > 1);

        let folded = |branch: &str| {
            prefix(branch).is_some_and(|name| groups.iter().any(|group| group.name == name))
        };
        let top = ordered
            .iter()
            .filter(|branch| !folded(branch))
            .map(|branch| branch.to_string())
            .collect();
        Self { top, groups }
    }
}

fn trunk_rank(branch: &str) -> usize {
    let name = leaf(branch).to_lowercase();
    TRUNK
        .iter()
        .position(|trunk| *trunk == name)
        .unwrap_or(TRUNK.len())
}
