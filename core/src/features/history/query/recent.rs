//! Recent commit subjects used to explain a repository's message style.

use crate::git;
use std::path::Path;

pub struct Commit {
    pub sha: String,
    pub subject: String,
}

pub fn list(dir: &Path, limit: usize) -> Vec<Commit> {
    let limit = limit.to_string();
    git::command::run(dir, &["log", "-n", &limit, "--format=%h%x09%s"])
        .lines()
        .map(|line| {
            let (sha, subject) = line.split_once('\t').unwrap_or((line, ""));
            Commit {
                sha: sha.to_string(),
                subject: subject.to_string(),
            }
        })
        .collect()
}
