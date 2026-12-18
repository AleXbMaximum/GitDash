//! Stable facts in a repository-tree manifest.

pub struct Entry {
    pub rel: String,
    pub url: String,
    pub branch: String,
}

pub struct Worktree {
    pub rel: String,
    pub main_rel: String,
    pub branch: String,
}

/// Restore applies repositories before the work trees that refer to them.
#[derive(Default)]
pub struct Manifest {
    pub repos: Vec<Entry>,
    pub worktrees: Vec<Worktree>,
}

impl Manifest {
    pub fn is_empty(&self) -> bool {
        self.repos.is_empty() && self.worktrees.is_empty()
    }
}
