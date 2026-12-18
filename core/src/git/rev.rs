//! Resolving the names a user types: to the exact commit a command will act on, and to the
//! branch a name turns out to mean.
//!
//! Both questions have to be answered against the repository itself rather than against a
//! scan, because a scan is a snapshot and it is capped: `probe::status` keeps only the 50
//! most recently touched refs, so a branch can exist and be absent from `Repo::branches`.
//! Anything that decides "does this branch exist?" from that list is wrong for any repository
//! with more branches than the cap.

use super::command;
use std::path::Path;

/// Resolve `name` to the object id of the commit it points at.
///
/// `-q --verify --end-of-options` makes git answer with an id or nothing at all: no
/// abbreviation, no echoing of an unresolved name, and no chance of a ref that starts with a
/// dash being read as an option.
pub fn resolve_commit(dir: &Path, name: &str) -> Result<String, String> {
    let expression = format!("{name}^{{commit}}");
    let out = command::run(
        dir,
        &[
            "rev-parse",
            "-q",
            "--verify",
            "--end-of-options",
            &expression,
        ],
    );
    if out.ok() {
        Ok(out.text().to_string())
    } else {
        let reason = out.err_reason();
        Err(if reason.is_empty() {
            format!("couldn't resolve {name} to a commit")
        } else {
            reason
        })
    }
}

/// What a typed branch name turns out to name in this repository.
pub enum BranchTarget {
    /// A branch that already exists locally. Check it out under this name.
    Local(String),
    /// A branch that exists only on a remote, whether it was typed with its remote in front
    /// (`origin/release`) or without (`release`). Create `local` tracking `remote`, so that a
    /// later pull or push has an upstream.
    Tracking { local: String, remote: String },
    /// No branch of that name anywhere. Whoever asked decides whether to create it or refuse.
    New(String),
}

/// Decide which of the three a typed name is, asking git rather than a cached list.
///
/// The order is the one a person means. A local branch wins outright; `origin/release` is
/// recognised whole before its leaf is considered, so a repository holding both `release` and
/// `origin/release` still resolves the prefixed spelling to the remote one.
pub fn branch_target(dir: &Path, name: &str) -> BranchTarget {
    if exists(dir, &format!("refs/heads/{name}")) {
        return BranchTarget::Local(name.to_string());
    }
    if exists(dir, &format!("refs/remotes/{name}")) {
        // origin/feature/x → feature/x: only the remote comes off, which is why this splits on
        // the first slash and not the last.
        let leaf = name
            .split_once('/')
            .map(|(_, branch)| branch.to_string())
            .unwrap_or_else(|| name.to_string());
        return BranchTarget::Tracking {
            local: leaf,
            remote: name.to_string(),
        };
    }
    match remote_ref(dir, name) {
        Some(remote) => BranchTarget::Tracking {
            local: name.to_string(),
            remote,
        },
        None => BranchTarget::New(name.to_string()),
    }
}

/// Whether a revision has a first parent.
///
/// The first commit of a repository does not, and `<sha>^1` on it fails rather than
/// yielding an empty tree — so anything that builds a two-dot range from a revision has to
/// ask this first. `-q --verify` keeps the answer to the exit code; a rev that does not
/// resolve at all answers false too, which is the safe direction: the caller then reaches
/// for `show`, whose refusal names the actual problem.
pub fn has_parent(dir: &Path, rev: &str) -> bool {
    command::run(
        dir,
        &[
            "rev-parse",
            "-q",
            "--verify",
            "--end-of-options",
            &format!("{rev}^1"),
        ],
    )
    .ok()
}

/// The commit that keeps a stash's New files, which `<sha>^1 <sha>` leaves out.
///
/// `git stash push --include-untracked` records them as a third parent with no history of its own.
/// The third parent of an octopus merge has one, which is what tells the two apart.
pub fn stashed_new_files(dir: &Path, rev: &str) -> Option<String> {
    let out = command::run(
        dir,
        &[
            "rev-list",
            "--parents",
            "--max-count=1",
            "--end-of-options",
            rev,
        ],
    );
    let third = out.lines().next()?.split(' ').nth(3)?.to_string();
    (!has_parent(dir, &third)).then_some(third)
}

pub fn exists<D: command::GitCommandDirectory + ?Sized>(dir: &D, refname: &str) -> bool {
    command::run(dir, &["show-ref", "--verify", "--quiet", refname]).ok()
}

/// Bare branch name → full ref with its remote prefix, e.g. side → origin/side.
///
/// Checked remote by remote rather than with a `refs/remotes/*/name` glob: for-each-ref's
/// wildcards cross slashes, so a hierarchical branch name like `feature/x` would match
/// things nobody intended. There are usually only one or two remotes, and a few extra
/// show-ref calls are not worth introducing a semantic trap for.
pub fn remote_ref(dir: &Path, name: &str) -> Option<String> {
    let mut remotes: Vec<String> = command::run(dir, &["remote"])
        .lines()
        .map(|s| s.to_string())
        .collect();
    // origin first, the rest lexicographically — when the same branch name exists on
    // several remotes, the result has to be stable
    remotes.sort_by_key(|r| (r != "origin", r.clone()));
    remotes
        .into_iter()
        .find(|r| exists(dir, &format!("refs/remotes/{r}/{name}")))
        .map(|r| format!("{r}/{name}"))
}
