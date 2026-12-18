//! A branch and its upstream that have each gone their own way.

use crate::repository::state;
use crate::wording::counted;
use gitdash_core::Repo;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Guidance {
    pub summary: String,
    pub pull: &'static str,
    pub push: &'static str,
    pub solution: &'static str,
}

pub fn guidance(repo: &Repo) -> Guidance {
    Guidance {
        summary: format!(
            "History diverged: {} and {}.",
            counted(repo.ahead, "local commit"),
            counted(repo.behind, "remote commit")
        ),
        pull: "Pull cannot fast-forward.",
        push: "Push would be non-fast-forward; GitDash never force-pushes.",
        solution: if state::is_read_only(repo) {
            "Merge or Rebase locally."
        } else {
            "Merge or Rebase, then Push."
        },
    }
}

impl Guidance {
    pub fn sentence(&self) -> String {
        [&self.summary, self.pull, self.push, self.solution].join(" ")
    }
}
