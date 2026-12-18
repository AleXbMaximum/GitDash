//! Every work tree of one repository (--worktrees).
//!
//! Fleet probing already answers the two questions the listing has — how many there are,
//! and which branches they hold — and it answers them off the filesystem, because a scan
//! cannot afford a git process per repository to fill in a badge. This is the other half:
//! one `git worktree list --porcelain`, asked when somebody opens the detail sheet, and
//! authoritative where the cheap answer is only sufficient.
//!
//! Two things only git can tell you, and they are the reason this exists at all:
//!
//!   · **Where the worktrees are.** A worktree is commonly kept in a sibling directory,
//!     precisely so it does not sit inside the repository folder — and fleet discovery only
//!     walks the configured roots, so such a tree is invisible to the scan. git knows about
//!     it regardless of where it is.
//!   · **Whether a registration still means anything.** A directory deleted by hand leaves
//!     its administration behind; git calls that `prunable` and says why. Counting entries
//!     under `.git/worktrees` cannot tell a live tree from that.
//!
//! Read-only: `worktree list` reports and changes nothing. Creating and removing them is
//! the sibling command module.

use crate::domain::repository::Repo;
use crate::git;
use crate::support::json::{self, Obj};
use std::path::Path;

/// One repository's work trees, main one first — the order git itself reports them in.
///
/// Also the wire shape: the JSON is written from these fields and ts-rs exports
/// `app/src/client/generated/engine/WorktreeList.ts` from the same declaration.
#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct WorktreeList {
    /// The repository this was asked of. Any tree of a repository answers for all of them,
    /// so this records which one was asked rather than which one is the main.
    pub path: String,
    pub rel: String,
    pub entries: Vec<Worktree>,
}

impl WorktreeList {
    pub fn to_json(&self) -> String {
        let entries: Vec<String> = self.entries.iter().map(Worktree::to_json).collect();
        Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .raw("entries", &json::raw_array(&entries))
            .done()
    }
}

/// One work tree.
#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct Worktree {
    pub path: String,
    /// The commit it has checked out. Empty for a bare repository, which has none.
    pub head: String,
    /// The branch, bare (`side`, never `refs/heads/side`) so it can be compared against
    /// `Repo::branch` and the branch listings without translating first. Empty when detached.
    pub branch: String,
    pub detached: bool,
    pub bare: bool,
    /// The main work tree, which git always lists first. Carried explicitly rather than left
    /// to position, because the interface filters and sorts this list.
    pub main: bool,
    /// Somebody ran `git worktree lock` — usually a tree on removable media. Removal and
    /// pruning both refuse while it holds.
    pub locked: bool,
    /// Why it was locked. A lock without a reason is allowed, so this being empty says
    /// nothing about `locked`.
    pub locked_reason: String,
    /// git considers the registration stale — most often because the directory is gone.
    /// The worktree prune command is what clears these.
    pub prunable: bool,
    pub prunable_reason: String,
}

impl Worktree {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("path", &self.path)
            .s("head", &self.head)
            .s("branch", &self.branch)
            .b("detached", self.detached)
            .b("bare", self.bare)
            .b("main", self.main)
            .b("locked", self.locked)
            .s("lockedReason", &self.locked_reason)
            .b("prunable", self.prunable)
            .s("prunableReason", &self.prunable_reason)
            .done()
    }
}

pub fn collect(repo: &Repo) -> WorktreeList {
    let out = git::command::run(Path::new(&repo.path), &["worktree", "list", "--porcelain"]);
    WorktreeList {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
        entries: parse(&out.stdout),
    }
}

pub fn to_json(repo: &Repo) -> String {
    collect(repo).to_json()
}

/// The porcelain format: one stanza per work tree, separated by a blank line, each opening
/// with `worktree <path>`. The main tree is the first stanza.
///
/// The raw stdout rather than `lines()`, because the blank line **is** the record separator
/// and `lines()` filters it out — every tree would then merge into the first stanza.
fn parse(text: &str) -> Vec<Worktree> {
    let mut all = Vec::new();
    let mut current: Option<Worktree> = None;

    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            all.extend(current.take());
            continue;
        }
        // `key` alone or `key value` — locked and prunable arrive either way, since a reason
        // is optional for both. Splitting on the first space and defaulting to empty covers
        // the two shapes without asking which one this is.
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "worktree" => {
                all.extend(current.take());
                current = Some(Worktree {
                    path: value.to_string(),
                    // git lists the main work tree first and marks it in no other way.
                    main: all.is_empty(),
                    ..Default::default()
                });
            }
            _ => {
                let Some(w) = current.as_mut() else { continue };
                match key {
                    "HEAD" => w.head = value.to_string(),
                    "branch" => {
                        w.branch = value
                            .strip_prefix("refs/heads/")
                            .unwrap_or(value)
                            .to_string()
                    }
                    "detached" => w.detached = true,
                    "bare" => w.bare = true,
                    "locked" => {
                        w.locked = true;
                        w.locked_reason = value.to_string();
                    }
                    "prunable" => {
                        w.prunable = true;
                        w.prunable_reason = value.to_string();
                    }
                    _ => {}
                }
            }
        }
    }
    // The last stanza has no blank line after it when git's output does not end in one.
    all.extend(current);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exactly what git 2.54 printed for a repository with a branch worktree, a detached one
    /// whose directory had been deleted, and a locked one.
    const PORCELAIN: &str = "\
worktree /Code/main-repo
HEAD e574d02f7f198ade20532f9ce477d4b4e73b0156
branch refs/heads/main

worktree /Code/det-tree
HEAD e574d02f7f198ade20532f9ce477d4b4e73b0156
detached
prunable gitdir file points to non-existent location

worktree /Code/side-tree
HEAD e574d02f7f198ade20532f9ce477d4b4e73b0156
branch refs/heads/side
locked on a USB stick
";

    #[test]
    fn each_blank_line_ends_a_work_tree() {
        let w = parse(PORCELAIN);
        assert_eq!(
            w.len(),
            3,
            "the blank line is the record separator, which is why this parses the raw stdout \
             rather than lines() — that filters empty lines out, and all three trees would \
             then pile into the first stanza"
        );
    }

    #[test]
    fn the_first_stanza_is_the_main_work_tree_and_nothing_else_says_so() {
        let w = parse(PORCELAIN);
        assert!(
            w[0].main,
            "git lists the main tree first and marks it in no other way"
        );
        assert!(!w[1].main);
        assert!(!w[2].main);
    }

    #[test]
    fn a_branch_arrives_bare_rather_than_as_a_ref() {
        let w = parse(PORCELAIN);
        assert_eq!(
            w[0].branch, "main",
            "git writes refs/heads/main. Left as it comes, nothing could compare it against \
             Repo::branch or against the branch listings without translating first"
        );
        assert_eq!(w[2].branch, "side");
    }

    #[test]
    fn a_detached_tree_reports_its_commit_and_no_branch() {
        let w = parse(PORCELAIN);
        assert!(w[1].detached);
        assert_eq!(w[1].branch, "");
        assert_eq!(w[1].head, "e574d02f7f198ade20532f9ce477d4b4e73b0156");
    }

    #[test]
    fn locked_and_prunable_carry_the_reason_git_gave() {
        let w = parse(PORCELAIN);
        assert!(w[1].prunable);
        assert_eq!(
            w[1].prunable_reason,
            "gitdir file points to non-existent location"
        );
        assert!(w[2].locked);
        assert_eq!(w[2].locked_reason, "on a USB stick");
    }

    #[test]
    fn a_bare_marker_sets_the_flag_without_a_reason() {
        let w = parse("worktree /Code/x\nlocked\nprunable\n");
        assert_eq!(
            (w[0].locked, w[0].prunable),
            (true, true),
            "both markers are allowed to appear alone. Requiring a value would leave a locked \
             tree looking unlocked, and removal would then be offered on one git will refuse"
        );
        assert_eq!(
            (w[0].locked_reason.as_str(), w[0].prunable_reason.as_str()),
            ("", "")
        );
    }

    #[test]
    fn the_last_stanza_survives_output_that_does_not_end_in_a_blank_line() {
        let w = parse("worktree /Code/a\nHEAD abc\n\nworktree /Code/b\nHEAD def");
        assert_eq!(
            w.len(),
            2,
            "the tail is flushed after the loop, not only on a separator"
        );
        assert_eq!(w[1].path, "/Code/b");
    }

    #[test]
    fn no_output_at_all_is_an_empty_list_rather_than_a_panic() {
        assert!(
            parse("").is_empty(),
            "git failing leaves stdout empty, and that is not a crash"
        );
    }
}
