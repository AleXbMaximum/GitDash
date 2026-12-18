//! History operations: the explicit single-repository actions behind the commit graph's
//! right-click menu — branch create/delete, tag, cherry-pick, revert, merge, rebase,
//! reset.
//!
//! These sit deliberately apart from the batch layer's floor. A batch still never merges,
//! rebases, resets or deletes anything; everything here is (1) aimed at exactly one named
//! repository, (2) initiated by an explicit press on a specific commit or branch, and
//! (3) confirmed in the GUI before the engine is called. What stays true throughout the
//! engine: push never adds --force, and an operation that stops on conflicts leaves git's
//! own state intact and spells the way out in the message.

mod actions;
mod guard;
mod preflight;

use crate::domain::operation::{result as res, OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;

/// What one --repo is asked to do to its history. Mirrors `stash::Action`: the CLI carries
/// it inside the typed application command, so parse and dispatch stay one match each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// git branch <name> [<sha>]; `HistoryOpts::checkout` switches to it afterwards
    CreateBranch(String),
    /// git branch -d <name>; -D only under `HistoryOpts::force`
    DeleteBranch(String),
    /// git branch -m <old> <new> — the new name rides in `HistoryOpts::to`
    RenameBranch(String),
    /// git checkout --detach <commit-ish> — the graph's "look at this commit" action.
    /// Its own spelling rather than `--checkout`, which switches branches and refuses
    /// anything that is not one.
    CheckoutCommit(String),
    /// git tag -d <name> — local only; a pushed tag stays on the remote
    DeleteTag(String),
    /// git archive -o <HistoryOpts::out> <commit-ish> — the tracked files at one commit,
    /// as the file the extension names (zip, tar, tar.gz)
    Archive(String),
    /// Finish, skip or abandon whatever merge / rebase / cherry-pick / revert is stopped
    /// part-way through. The operation is not named by the caller: git's own markers say
    /// which one is holding the repository, and a confirmation aimed at a merge must not
    /// run `git rebase --abort` because the state moved in between.
    Resume(Resume),
    /// git tag <name> [<sha>]
    Tag(String),
    /// git cherry-pick <sha>
    CherryPick(String),
    /// git revert --no-edit <sha>
    Revert(String),
    /// git merge --ff --no-edit <ref>
    Merge(String),
    /// git rebase <ref>
    Rebase(String),
    /// git reset --<mode> <sha>
    Reset(String),
}

/// The three ways out of a stopped operation, exactly as git spells them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resume {
    Continue,
    Skip,
    Abort,
}

impl Resume {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "continue" => Some(Resume::Continue),
            "skip" => Some(Resume::Skip),
            "abort" => Some(Resume::Abort),
            _ => None,
        }
    }

    pub const fn flag(self) -> &'static str {
        match self {
            Resume::Continue => "--continue",
            Resume::Skip => "--skip",
            Resume::Abort => "--abort",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum ResetMode {
    Soft,
    /// git's own default, and the middle ground: the branch moves and the index resets,
    /// but not one file in the working tree is touched
    #[default]
    Mixed,
    Hard,
}

impl ResetMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "soft" => Some(ResetMode::Soft),
            "mixed" => Some(ResetMode::Mixed),
            "hard" => Some(ResetMode::Hard),
            _ => None,
        }
    }

    pub const fn flag(self) -> &'static str {
        match self {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            ResetMode::Soft => "soft",
            ResetMode::Mixed => "mixed",
            ResetMode::Hard => "hard",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryOpts {
    /// Where CreateBranch / Tag point; None means HEAD
    pub at: Option<String>,
    /// RenameBranch's new name. The old one travels in the Op, this one beside it, so the
    /// parser can accept the two flags in either order.
    pub to: Option<String>,
    /// CreateBranch also switches to the new branch (git checkout after git branch).
    /// A failed switch still reports the branch as created — half-done is said plainly.
    pub checkout: bool,
    /// Tag with a message makes it annotated (git tag -a -m); None stays lightweight
    pub message: Option<String>,
    /// Where Archive writes. The parser guarantees it for `--archive`.
    pub out: Option<std::path::PathBuf>,
    /// Optional identity guards supplied by a confirmation that spans more than one engine
    /// call. They turn a concurrent checkout or upstream edit into a refusal, rather than
    /// applying the confirmed operation to a different branch.
    pub expected_branch: Option<String>,
    pub expected_upstream: Option<String>,
    pub expected_head: Option<String>,
    pub expected_target: Option<String>,
    /// Which stopped operation a Resume confirmation was written about — the sequencer's
    /// own word (`merge`, `rebase`, `cherry-pick`, `revert`).
    ///
    /// A guard of its own rather than a reuse of `expected_target`: that one is a commit
    /// the operation must still resolve to, and an operation's name is not a commit. The
    /// case it exists for is a dialog left open while the state moves — aborting a rebase
    /// on a confirmation that said "merge" is exactly the accident every other guard here
    /// prevents.
    pub expected_operation: Option<String>,
    /// DeleteBranch with -D. Only the GUI's second, explicitly labelled confirmation
    /// button and the CLI's --force-delete set it.
    pub force: bool,
    pub mode: ResetMode,
}

pub fn run(repo: &Repo, op: &Op, opts: &HistoryOpts) -> OpResult {
    match op {
        Op::Merge(target) => match preflight::prepare_integration(repo, op, target, opts, false) {
            Ok(prepared) => {
                actions::merge(repo, target, &prepared.pinned, prepared.branch.as_deref())
            }
            Err(result) => result,
        },
        Op::Rebase(target) => match preflight::prepare_integration(repo, op, target, opts, true) {
            Ok(prepared) => actions::rebase(repo, target, &prepared.pinned),
            Err(result) => result,
        },
        _ => {
            if let Some(result) = guard::guard_identity(repo, op, opts) {
                return result;
            }
            match op {
                Op::CreateBranch(name) => {
                    actions::create_branch(repo, name, opts.at.as_deref(), opts.checkout)
                }
                Op::DeleteBranch(name) => actions::delete_branch(repo, name, opts.force),
                Op::RenameBranch(name) => {
                    // The parser guarantees --to; a programmatic caller that skips it is
                    // refused here rather than silently renaming to nothing.
                    match opts.to.as_deref() {
                        Some(to) => actions::rename_branch(repo, name, to),
                        None => res(
                            repo,
                            Status::Failed,
                            "--rename-branch needs --to <new-name>",
                        ),
                    }
                }
                Op::Tag(name) => {
                    actions::tag(repo, name, opts.at.as_deref(), opts.message.as_deref())
                }
                Op::DeleteTag(name) => actions::delete_tag(repo, name),
                Op::CheckoutCommit(sha) => actions::checkout_commit(repo, sha),
                Op::Archive(target) => match opts.out.as_deref() {
                    Some(out) => actions::archive(repo, target, out),
                    None => res(repo, Status::Failed, "--archive needs -o <path>"),
                },
                Op::CherryPick(sha) => actions::cherry_pick(repo, sha),
                Op::Revert(sha) => actions::revert(repo, sha),
                Op::Reset(sha) => actions::reset(repo, sha, opts.mode),
                Op::Resume(step) => {
                    actions::resume(repo, *step, opts.expected_operation.as_deref())
                }
                Op::Merge(_) | Op::Rebase(_) => unreachable!(),
            }
        }
    }
}

/// The dry-run sentence. Spelled here beside the operations themselves so the preview and
/// the real path cannot drift apart.
pub fn describe(repo: &Repo, op: &Op, opts: &HistoryOpts) -> String {
    let at = |sha: &Option<String>| match sha {
        Some(s) => format!(" at {}", actions::short(s)),
        None => String::new(),
    };
    match op {
        Op::CreateBranch(name) if opts.checkout => {
            format!("create branch {name}{} and switch to it", at(&opts.at))
        }
        Op::CreateBranch(name) => format!("create branch {name}{}", at(&opts.at)),
        Op::DeleteBranch(name) if opts.force => {
            format!("force-delete branch {name} (unmerged commits would be lost)")
        }
        Op::DeleteBranch(name) => format!("delete branch {name} (refused if unmerged)"),
        Op::RenameBranch(name) => format!(
            "rename branch {name} to {} (a remote branch, if any, keeps its old name)",
            opts.to.as_deref().unwrap_or("?")
        ),
        Op::CheckoutCommit(sha) => format!(
            "check out {} with a detached HEAD (no branch moves)",
            actions::short(sha)
        ),
        Op::Archive(target) => format!(
            "archive the tracked files at {} into {}",
            actions::short(target),
            opts.out
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "?".into())
        ),
        Op::Tag(name) if opts.message.is_some() => {
            format!("tag{} as {name} (annotated)", at(&opts.at))
        }
        Op::Tag(name) => format!("tag{} as {name}", at(&opts.at)),
        Op::DeleteTag(name) => {
            format!("delete tag {name} (local only — a pushed tag stays on the remote)")
        }
        Op::CherryPick(sha) => format!("cherry-pick {} onto {}", actions::short(sha), repo.branch),
        Op::Revert(sha) => format!("revert {} with a new commit", actions::short(sha)),
        Op::Merge(target) => format!("merge {target} into {}", repo.branch),
        Op::Rebase(target) => format!("rebase {} onto {target}", repo.branch),
        // The "nothing stopped" case gets its own whole sentence rather than a fallback
        // word dropped into a slot the surrounding words assume is an operation name —
        // and it agrees with what the real run reports.
        Op::Resume(step) => match git::sequencer::detect(std::path::Path::new(&repo.path)) {
            None => {
                "do nothing — no merge, rebase, cherry-pick or revert is in progress".to_string()
            }
            Some(operation) => {
                let operation = operation.as_str();
                match step {
                    Resume::Continue => format!("continue the stopped {operation}"),
                    Resume::Skip => format!("skip this step of the stopped {operation}"),
                    Resume::Abort => {
                        format!("abort the stopped {operation}, returning to where it began")
                    }
                }
            }
        },
        Op::Reset(sha) if opts.mode == ResetMode::Hard => format!(
            "reset {} to {} (hard — uncommitted changes would be discarded)",
            repo.branch,
            actions::short(sha)
        ),
        Op::Reset(sha) => {
            format!(
                "reset {} to {} ({})",
                repo.branch,
                actions::short(sha),
                opts.mode.name()
            )
        }
    }
}

#[cfg(test)]
mod fixture {
    use super::{HistoryOpts, ResetMode};
    use crate::domain::repository::Repo;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ROOT: AtomicUsize = AtomicUsize::new(0);

    pub(super) fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "gitdash-history-{label}-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    pub(super) fn sh(root: &Path, args: &[&str]) {
        text(root, args);
    }

    pub(super) fn text(root: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    pub(super) fn init(root: &Path) {
        sh(root, &["init", "-q", "-b", "main"]);
        let path = root.join(".git/config");
        let mut config = std::fs::read_to_string(&path).unwrap();
        config.push_str("\n[user]\n\tname = GitDash Test\n\temail = test@gitdash.invalid\n");
        std::fs::write(path, config).unwrap();
        sh(root, &["commit", "--allow-empty", "-qm", "seed"]);
    }

    pub(super) fn repo_at(root: &Path) -> Repo {
        Repo {
            path: root.display().to_string(),
            rel: "history-test".to_string(),
            branch: "main".to_string(),
            ..Repo::default()
        }
    }

    pub(super) fn opts() -> HistoryOpts {
        HistoryOpts {
            at: None,
            to: None,
            checkout: false,
            message: None,
            out: None,
            expected_branch: None,
            expected_upstream: None,
            expected_head: None,
            expected_target: None,
            expected_operation: None,
            force: false,
            mode: ResetMode::Mixed,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::ResetMode;

    #[test]
    fn every_reset_mode_round_trips_through_parse() {
        for mode in [ResetMode::Soft, ResetMode::Mixed, ResetMode::Hard] {
            assert_eq!(ResetMode::parse(mode.name()), Some(mode));
        }
        assert_eq!(
            ResetMode::parse("keep"),
            None,
            "an unknown mode is refused, not defaulted"
        );
    }
}
