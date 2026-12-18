//! Read-only inspection of a repository's stash stack.

use crate::domain::repository::Repo;
use crate::git;
use crate::support::json::{self, Obj};
use std::path::Path;

/// One entry on the stash stack. Also the wire shape — the JSON is written from these
/// fields, and ts-rs exports `app/src/client/generated/engine/StashEntry.ts` from the same declaration.
#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct StashEntry {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub index: i64,
    /// `stash@{0}`. Goes out as `ref`, which is a reserved word in Rust.
    #[cfg_attr(feature = "ts", ts(rename = "ref"))]
    #[cfg_attr(feature = "wire", serde(rename = "ref"))]
    pub reference: String,
    /// Callers should keep the sha and pass it back via --stash-sha when running
    /// apply/drop: once the stack changes an index points at a different entry,
    /// whereas a sha does not.
    pub sha: String,
    pub message: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub date: i64,
    /// Every file the entry holds, its New files last.
    pub files: Vec<String>,
    /// Those of `files` Git did not track. No commit has them, so the entry may be their only copy.
    pub new_files: Vec<String>,
}

impl StashEntry {
    pub fn to_json(&self) -> String {
        Obj::new()
            .n("index", self.index)
            .s("ref", &self.reference)
            .s("sha", &self.sha)
            .s("message", &self.message)
            .n("date", self.date)
            .arr("files", &self.files)
            .arr("new_files", &self.new_files)
            .done()
    }
}

/// What `--stash list` returns for one repository.
#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct StashList {
    pub path: String,
    pub rel: String,
    pub stashes: Vec<StashEntry>,
}

impl StashList {
    pub fn to_json(&self) -> String {
        let entries: Vec<String> = self.stashes.iter().map(StashEntry::to_json).collect();
        Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .raw("stashes", &json::raw_array(&entries))
            .done()
    }
}

/// How many tracked files, and how many New ones, an entry lists.
const LISTED: usize = 50;

fn listed(dir: &Path, args: &[&str]) -> Vec<String> {
    git::command::run(dir, args)
        .lines()
        .take(LISTED)
        .map(|s| s.to_string())
        .collect()
}

pub fn list(repo: &Repo) -> StashList {
    let dir = Path::new(&repo.path);
    let raw = git::command::run(
        dir,
        &["stash", "list", "--format=%gd%x09%H%x09%gs%x09%ct%x09%P"],
    );

    let stashes: Vec<StashEntry> = raw
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let mut parts = line.split('\t');
            let name = parts.next().unwrap_or("").to_string();
            let sha = parts.next().unwrap_or("").to_string();
            let subject = parts.next().unwrap_or("").to_string();
            let date: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);

            // Which files each stash holds — more useful than the description when deciding
            // whether to apply it. Git keeps the New ones apart, in a third parent.
            let mut files = listed(dir, &["stash", "show", "--name-only", &name]);
            let new_files = match parts.next().and_then(|parents| parents.split(' ').nth(2)) {
                Some(kept) => listed(dir, &["ls-tree", "-r", "--full-tree", "--name-only", kept]),
                None => Vec::new(),
            };
            files.extend(new_files.iter().cloned());

            StashEntry {
                index: i as i64,
                reference: name,
                sha,
                message: subject,
                date,
                files,
                new_files,
            }
        })
        .collect();

    StashList {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
        stashes,
    }
}

/// The output of `--stash list`
pub fn list_json(repo: &Repo) -> String {
    list(repo).to_json()
}
