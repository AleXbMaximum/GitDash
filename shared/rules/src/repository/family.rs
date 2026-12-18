//! A repository and its linked work trees, which share one `.git`.

use gitdash_core::Repo;
use std::collections::{HashMap, HashSet};

/// The list with every linked work tree right after its main repository, where that is in the
/// list too.
pub fn beside_main<'a>(list: &[&'a Repo]) -> Vec<&'a Repo> {
    // A main row can only be one that stands by itself. Git never makes a work tree of a work
    // tree, but if it looked that way both rows must still be shown.
    let mains: HashSet<&str> = list
        .iter()
        .filter(|repo| !repo.worktree)
        .map(|repo| repo.path.as_str())
        .collect();
    let mut children: HashMap<&str, Vec<&Repo>> = HashMap::new();
    let mut alone = Vec::with_capacity(list.len());
    for repo in list.iter().copied() {
        if repo.worktree && mains.contains(repo.main_path.as_str()) {
            children.entry(&repo.main_path).or_default().push(repo);
        } else {
            alone.push(repo);
        }
    }
    let with_children = |main: &'a Repo| {
        let children = children
            .get(main.path.as_str())
            .into_iter()
            .flatten()
            .copied();
        std::iter::once(main).chain(children)
    };
    alone.into_iter().flat_map(with_children).collect()
}

/// The one row of each family that shows what is true of the whole repository: its main work tree
/// where that is in the list, otherwise its first row there. On every row it would look like
/// several facts.
pub fn leads<'a>(list: &[&'a Repo]) -> HashSet<&'a str> {
    let mut leads: HashMap<&str, &Repo> = HashMap::new();
    for repo in list {
        // Git could not open it, so its family is unknown. It stands alone.
        let family = match repo.family_id.as_str() {
            "" => &repo.path,
            family => family,
        };
        let lead = leads.entry(family).or_insert(repo);
        if lead.worktree && !repo.worktree {
            *lead = repo;
        }
    }
    leads.into_values().map(|repo| repo.path.as_str()).collect()
}
