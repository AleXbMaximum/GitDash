//! Read-only branch cleanup survey.

use crate::features::branches::model::{Candidate, Cleanup, PROTECTED};
use crate::git;
use std::collections::HashSet;
use std::path::Path;

/// Find the repository's trunk conservatively.
pub fn default_branch(toplevel: &Path) -> String {
    for remote in ["origin", "upstream"] {
        let out = git::command::run(
            toplevel,
            &[
                "symbolic-ref",
                "--short",
                &format!("refs/remotes/{remote}/HEAD"),
            ],
        );
        if out.ok() && !out.text().is_empty() {
            return out.text().to_string();
        }
    }
    for name in ["origin/main", "origin/master", "main", "master"] {
        if git::command::run(toplevel, &["rev-parse", "--verify", "-q", name]).ok() {
            return name.to_string();
        }
    }
    "HEAD".into()
}

/// Gather the cleanup picture without touching refs.
pub fn survey(dir: &Path, current: &str, target: &str) -> Cleanup {
    let target_local = target
        .split_once('/')
        .map(|(_, branch)| branch)
        .unwrap_or(target);
    let merged: HashSet<String> = git::command::run(
        dir,
        &["branch", "--merged", target, "--format=%(refname:short)"],
    )
    .lines()
    .map(|line| line.trim().to_string())
    .collect();

    let mut candidates = Vec::new();
    let mut held_back = Vec::new();
    for line in git::command::run(
        dir,
        &[
            "for-each-ref",
            "--format=%(refname:short)%09%(upstream:track)",
            "refs/heads",
        ],
    )
    .lines()
    {
        let (name, track) = line.split_once('\t').unwrap_or((line, ""));
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let gone = track.contains("gone");
        let protected = name == current || name == target_local || PROTECTED.contains(&name);

        if merged.contains(name) {
            if !protected {
                candidates.push(Candidate {
                    name: name.to_string(),
                    reason: if gone { "gone" } else { "merged" },
                });
            }
        } else if gone && !PROTECTED.contains(&name) {
            held_back.push(name.to_string());
        }
    }
    Cleanup {
        candidates,
        held_back,
    }
}

pub fn mergeable_count(dir: &Path, current: &str, target: &str) -> usize {
    survey(dir, current, target).candidates.len()
}
