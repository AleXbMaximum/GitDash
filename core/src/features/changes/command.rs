//! Committing.
//!
//! It exists because of --report: once an agent has read the report and written a commit
//! message, it needs somewhere to hand that message back. Amend arrived later, for the
//! desktop's commit box, and stays inside the same floor the graph's reset already set:
//! one repository, one explicitly confirmed press, and the previous tip kept reachable
//! (the reflog holds it; the result says so). There is still no --force anywhere.
//!
//! By default only what is **already staged** gets committed. Including unstaged changes
//! requires an explicit --stage-all or --stage <path>, because "I thought I was only
//! committing this one file" is the hardest kind of accident to clean up after.

use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::collections::HashSet;
use std::path::Path;

/// One modification of the index. It is both the step preceding `--commit` and an action
/// in its own right — the GUI's per-file checkboxes are the latter: ticking one takes
/// effect immediately, and a commit commits whatever the index holds at that moment. This
/// leaves "I thought I was only committing this one file" nowhere to hide: the index is
/// the model, and the checkboxes edit it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StageOpts {
    /// git add -A: every change, untracked files included
    pub all: bool,
    /// Preserve existing staged changes; only when there are none, git add -A.
    ///
    /// This is the desktop's primary-action contract. It is decided beside the write from
    /// the live index, not from an earlier UI status snapshot: otherwise an external
    /// `git add` between render and click could make GitDash widen a partial commit.
    pub all_if_empty: bool,
    /// git add -- <these paths>
    pub stage: Vec<String>,
    /// Withdraw from the index, leaving the working tree alone
    pub unstage: Vec<String>,
    /// Permit `unstage` on a path git still reports as unmerged.
    ///
    /// Refused by default because it is not an undo: dropping the unmerged index entry
    /// destroys git's record that the file ever conflicted, and a stopped merge can then be
    /// completed with HEAD's side while the working tree still holds the markers. Nothing
    /// downstream can tell that happened — the sequencer guard reads the very record this
    /// erases. Only an explicitly named spelling asks for it.
    pub allow_conflicted: bool,
}

/// How a commit is written, beyond its message. Both default off; the plain spelling
/// stays exactly what it always was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitOpts {
    /// git commit --amend: replace the branch tip instead of adding to it. With an empty
    /// message the old message is kept (--no-edit); with one, it is replaced.
    pub amend: bool,
    /// The tip reviewed by a desktop user before an amend.
    pub expected_head: Option<String>,
    pub expected_branch: Option<String>,
    pub expected_index: Option<String>,
    /// git commit -s: append a Signed-off-by trailer taken from the committer identity
    pub signoff: bool,
}

/// Which paths have staged deltas from HEAD right now.
fn staged_set(dir: &Path) -> HashSet<String> {
    git::command::run(
        dir,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--ignore-submodules=none",
        ],
    )
    .lines()
    .map(|s| s.to_string())
    .collect()
}

/// Whether the index contains a staged delta from HEAD.
///
/// Exit 1 is the documented `--exit-code` spelling for "different". Every other failure
/// is an inability to answer and must stop the conditional stage-all path: treating a Git
/// or index read error as "nothing staged" would turn a query failure into `git add -A`.
fn has_staged_changes(dir: &Path) -> Result<bool, String> {
    // Repository diff configuration must not hide a staged gitlink. In particular,
    // `diff.ignoreSubmodules=all` makes an otherwise staged submodule disappear from a
    // default diff and would turn "commit this index" into the much wider git add -A path.
    let out = git::command::run(
        dir,
        &[
            "diff",
            "--cached",
            "--quiet",
            "--exit-code",
            "--ignore-submodules=none",
        ],
    );
    match out.code {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            let reason = out.err_reason();
            Err(if reason.trim().is_empty() {
                "couldn't determine whether changes are staged: unknown Git error".to_string()
            } else {
                format!("couldn't determine whether changes are staged: {reason}")
            })
        }
    }
}

/// Carry out a StageOpts. The Err carries a reason meant for the user.
fn apply(dir: &Path, o: &StageOpts) -> Result<(), String> {
    if o.all_if_empty && (o.all || !o.stage.is_empty() || !o.unstage.is_empty()) {
        return Err(
            "--stage-all-if-empty cannot be combined with another staging option".to_string(),
        );
    }

    let stage_all = o.all || (o.all_if_empty && !has_staged_changes(dir)?);
    if stage_all {
        // `git add -A` resolves every unmerged index entry using whatever is in the working
        // tree. The Details UI also blocks conflicts, but this fresh fail-closed check is the
        // safety boundary when its snapshot is stale or the flag is called directly.
        let conflicts = git::working_tree::conflicted_paths(dir, &[])?;
        if let Some(path) = conflicts.first() {
            let more = match conflicts.len() {
                1 => String::new(),
                n => format!(" (and {} other conflicted file(s))", n - 1),
            };
            return Err(format!(
                "{path} is still conflicted{more} — resolve and stage conflicts before committing"
            ));
        }
    }

    if stage_all {
        let out = git::command::run(dir, &["add", "-A"]);
        if !out.ok() {
            return Err(format!("git add failed: {}", out.err_reason()));
        }
    } else if !o.stage.is_empty() {
        let mut args: Vec<&str> = vec!["--literal-pathspecs", "add", "--"];
        args.extend(o.stage.iter().map(|s| s.as_str()));
        let out = git::command::run(dir, &args);
        if !out.ok() {
            return Err(format!("git add failed: {}", out.err_reason()));
        }
    }

    if !o.unstage.is_empty() {
        // Git itself has no floor here: `restore --staged` on an unmerged path succeeds
        // quietly, and `merge --continue` afterwards commits HEAD's side over a working
        // tree that still holds conflict markers. Where Git has no gate, this is the gate.
        //
        // The question is asked with the caller's own literal path spellings, exactly like
        // the write below. A filename containing pathspec magic must never widen either the
        // conflict preflight or the index mutation to a sibling.
        if !o.allow_conflicted {
            let conflicted = git::working_tree::conflicted_paths(dir, &o.unstage)?;
            if let Some(path) = conflicted.first() {
                let more = match conflicted.len() {
                    1 => String::new(),
                    n => format!(" (and {} other conflicted file(s) it selects)", n - 1),
                };
                return Err(format!(
                    "{path} is still conflicted{more} — unstaging it would drop Git's record of the conflict, and the stopped operation could then finish with HEAD's side of the file. Stage it to mark it resolved, or pass --unstage-conflicted to do this anyway"
                ));
            }
        }

        // restore --staged fails in a repository that has no HEAD yet (not a single
        // commit) — there, "unstage" means rm --cached, and the file itself stays in the
        // working tree regardless
        let has_head = git::command::run(dir, &["rev-parse", "--verify", "-q", "HEAD"]).ok();
        let mut args: Vec<&str> = if has_head {
            vec!["--literal-pathspecs", "restore", "--staged", "--"]
        } else {
            vec!["--literal-pathspecs", "rm", "--cached", "-q", "-r", "--"]
        };
        args.extend(o.unstage.iter().map(|s| s.as_str()));
        let out = git::command::run(dir, &args);
        if !out.ok() {
            return Err(format!("git restore --staged failed: {}", out.err_reason()));
        }
    }
    Ok(())
}

/// Touch the index only; do not commit
pub fn stage(repo: &Repo, opts: &StageOpts) -> OpResult {
    let dir = Path::new(&repo.path);
    let before = staged_set(dir);
    if let Err(e) = apply(dir, opts) {
        return OpResult::new(&repo.path, &repo.rel, Status::Failed, e);
    }
    let after = staged_set(dir);

    // Report what the index actually changed, not what was asked for: git add on an
    // already-staged file succeeds while doing nothing, and calling that "staged 1 file"
    // would be a lie
    let added = after.difference(&before).count();
    let removed = before.difference(&after).count();
    if added == 0 && removed == 0 {
        return OpResult::new(
            &repo.path,
            &repo.rel,
            Status::Nothing,
            "The index is unchanged",
        );
    }

    let mut parts: Vec<String> = Vec::new();
    if added > 0 {
        parts.push(format!("staged {added} file(s)"));
    }
    if removed > 0 {
        parts.push(format!("unstaged {removed} file(s)"));
    }
    OpResult::new(&repo.path, &repo.rel, Status::Staged, parts.join(", "))
        .count((added + removed) as i64)
}

pub fn commit(
    repo: &Repo,
    message: &str,
    stage: &StageOpts,
    how: &CommitOpts,
    timeout: u64,
) -> OpResult {
    let dir = Path::new(&repo.path);

    let check_tip = || {
        let refuse = |message| {
            Some(OpResult::new(
                &repo.path,
                &repo.rel,
                Status::Failed,
                message,
            ))
        };
        if let Some(expected) = &how.expected_branch {
            let branch = git::command::run(dir, &["symbolic-ref", "-q", "HEAD"]);
            let matches = if expected == "HEAD" {
                branch.code == 1
            } else {
                branch.ok() && branch.text().trim() == format!("refs/heads/{expected}")
            };
            if !matches {
                return refuse(
                    "The checkout changed since confirmation. Review the last commit again.",
                );
            }
        }
        if let Some(expected) = &how.expected_index {
            if !how.amend || git::working_tree::index_identity(dir).as_ref() != Some(expected) {
                return refuse(
                    "Staged content changed since confirmation. Review the last commit again.",
                );
            }
        }
        if let Some(expected) = &how.expected_head {
            let current = git::command::run(dir, &["rev-parse", "--verify", "HEAD"]);
            if !how.amend || !current.ok() || current.text().trim() != expected {
                return refuse("HEAD changed since confirmation. Review the last commit again.");
            }
        }
        None
    };
    if let Some(error) = check_tip() {
        return error;
    }

    // An amend may keep the old message; an ordinary commit has nothing to keep
    if message.trim().is_empty() && !how.amend {
        return OpResult::new(
            &repo.path,
            &repo.rel,
            Status::Failed,
            "Empty commit message",
        );
    }

    if let Err(e) = apply(dir, stage) {
        return OpResult::new(&repo.path, &repo.rel, Status::Failed, e);
    }

    let staged: Vec<String> = git::command::run(
        dir,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--ignore-submodules=none",
        ],
    )
    .lines()
    .map(|s| s.to_string())
    .collect();
    // An amend with an empty index is a reword — legitimate as long as something about
    // the commit actually changes. A plain commit with an empty index is a mistake.
    if staged.is_empty() && !how.amend {
        return OpResult::new(
            &repo.path,
            &repo.rel,
            Status::Nothing,
            "Nothing staged to commit (use --stage-all or --stage <path>)",
        );
    }
    if staged.is_empty() && how.amend && message.trim().is_empty() && !how.signoff {
        return OpResult::new(
            &repo.path,
            &repo.rel,
            Status::Nothing,
            "Nothing to amend: the index is empty and the message is kept",
        );
    }

    // The commit being replaced, for the receipt — and the proof it stays reachable
    let replaced = how.amend.then(|| {
        git::command::run(dir, &["rev-parse", "--short", "HEAD"])
            .text()
            .to_string()
    });

    let mut args: Vec<&str> = vec!["commit"];
    if how.amend {
        args.push("--amend");
    }
    if message.trim().is_empty() {
        // Only reachable when amending: keep the message exactly as it was
        args.push("--no-edit");
    } else {
        args.extend(["-m", message]);
    }
    if how.signoff {
        args.push("-s");
    }

    // run_timeout is used because a pre-commit hook can run for a long time or hang
    // outright; the hook still executes as normal, since a user who configured one meant
    // it to take effect.
    if let Some(error) = check_tip() {
        return error;
    }
    let out = git::command::run_timeout(dir, &args, timeout);
    if !out.ok() {
        let reason = if out.timed_out {
            format!(
                "timed out (>{}s) — a hook may be waiting for input",
                timeout
            )
        } else {
            // When a hook rejects, the useful information is usually on stdout, not stderr
            let e = out.err_reason();
            if e.trim().is_empty() {
                git::output::extract_error(&out.stdout)
            } else {
                e
            }
        };
        return OpResult::new(
            &repo.path,
            &repo.rel,
            Status::Failed,
            format!("commit failed: {reason}"),
        );
    }

    let sha = git::command::run(dir, &["rev-parse", "--short", "HEAD"])
        .text()
        .to_string();
    let n = staged.len();
    let message = match replaced {
        // The old tip is not lost: the reflog keeps it, and saying so in the receipt is
        // what makes amend an ordinary tool rather than a scary one
        Some(was) => format!(
            "{}: amended {was} into {sha} ({n} file(s); the old commit stays in the reflog)",
            repo.branch
        ),
        None => format!("{}: committed {n} file(s) as {sha}", repo.branch),
    };
    OpResult::new(&repo.path, &repo.rel, Status::Committed, message)
        .count(n as i64)
        .extra("files", crate::support::json::array(&staged))
}

#[cfg(test)]
mod tests {
    use super::{commit, stage, CommitOpts, StageOpts};
    use crate::domain::operation::Status;
    use crate::domain::repository::Repo;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ROOT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "gitdash-commit-{label}-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn text(root: &Path, args: &[&str]) -> String {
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

    fn init_unborn(root: &Path) {
        text(root, &["init", "-q", "-b", "main"]);
        let path = root.join(".git/config");
        let mut config = std::fs::read_to_string(&path).unwrap();
        config.push_str("\n[user]\n\tname = GitDash Test\n\temail = test@gitdash.invalid\n");
        std::fs::write(path, config).unwrap();
    }

    fn init(root: &Path) {
        init_unborn(root);
        text(root, &["commit", "--allow-empty", "-qm", "seed"]);
    }

    fn repo_at(root: &Path) -> Repo {
        Repo {
            path: root.display().to_string(),
            rel: "commit-test".to_string(),
            branch: "main".to_string(),
            ..Repo::default()
        }
    }

    fn stage_file(root: &Path, name: &str) {
        std::fs::write(root.join(name), "x\n").unwrap();
        text(root, &["add", "--", name]);
    }

    #[test]
    fn stage_and_unstage_treat_magic_looking_filenames_literally() {
        let root = scratch("literal-stage");
        init(&root);
        let repo = repo_at(&root);
        std::fs::write(root.join("literal[1].txt"), "brackets\n").unwrap();
        std::fs::write(root.join("literal1.txt"), "sibling\n").unwrap();

        let staged = stage(
            &repo,
            &StageOpts {
                stage: vec!["literal[1].txt".into()],
                ..StageOpts::default()
            },
        );
        assert_ne!(staged.status, Status::Failed, "{}", staged.message);
        assert_eq!(
            text(&root, &["ls-files"]),
            "literal[1].txt",
            "bracket pathspec syntax must not stage the sibling"
        );

        text(&root, &["add", "--", "literal1.txt"]);
        let unstaged = stage(
            &repo,
            &StageOpts {
                unstage: vec!["literal[1].txt".into()],
                ..StageOpts::default()
            },
        );
        assert_ne!(unstaged.status, Status::Failed, "{}", unstaged.message);
        assert_eq!(
            text(&root, &["ls-files"]),
            "literal1.txt",
            "bracket pathspec syntax must not unstage the sibling"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn guarded_amend_rejects_another_branch_and_replaced_staged_content() {
        let root = scratch("amend-guards");
        init(&root);
        let repo = repo_at(&root);
        stage_file(&root, "extra");
        let how = CommitOpts {
            amend: true,
            expected_branch: Some("main".into()),
            expected_head: Some(text(&root, &["rev-parse", "HEAD"])),
            expected_index: Some(crate::git::working_tree::index_identity(&root).unwrap()),
            ..CommitOpts::default()
        };
        let amend = || commit(&repo, "reviewed", &StageOpts::default(), &how, 60);
        text(&root, &["checkout", "-b", "other"]);
        assert_eq!(amend().status, Status::Failed);
        text(&root, &["checkout", "--detach"]);
        assert_eq!(amend().status, Status::Failed);
        text(&root, &["checkout", "main"]);
        std::fs::write(root.join("extra"), "changed again").unwrap();
        text(&root, &["add", "extra"]);
        assert_eq!(amend().status, Status::Failed);
        assert_eq!(
            text(&root, &["rev-parse", "HEAD"]),
            how.expected_head.unwrap()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explicit_commit_all_preserves_conflicts() {
        let root = conflicted("commit-all-conflict");
        let before = text(&root, &["ls-files", "-u"]);
        let result = commit(
            &repo_at(&root),
            "unsafe",
            &StageOpts {
                all: true,
                ..StageOpts::default()
            },
            &CommitOpts::default(),
            60,
        );
        assert_eq!(result.status, Status::Failed);
        assert!(!before.is_empty());
        assert_eq!(text(&root, &["ls-files", "-u"]), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn amend_replaces_the_tip_and_keeps_the_old_commit_reachable() {
        let root = scratch("amend");
        init(&root);
        let repo = repo_at(&root);
        let before = text(&root, &["rev-parse", "HEAD"]);

        let stale = commit(
            &repo,
            "wrong tip",
            &StageOpts::default(),
            &CommitOpts {
                amend: true,
                expected_head: Some("0".repeat(40)),
                signoff: false,
                ..CommitOpts::default()
            },
            60,
        );
        assert_eq!(stale.status, Status::Failed);
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), before);

        stage_file(&root, "extra.txt");
        let res = commit(
            &repo,
            "rewritten",
            &StageOpts::default(),
            &CommitOpts {
                expected_head: Some(before.clone()),
                amend: true,
                signoff: false,
                ..CommitOpts::default()
            },
            60,
        );
        assert_eq!(res.status, Status::Committed, "{}", res.message);

        // Still one commit: the tip was replaced, not extended
        assert_eq!(text(&root, &["rev-list", "--count", "HEAD"]), "1");
        assert_eq!(text(&root, &["log", "-1", "--format=%s"]), "rewritten");
        // The old tip is a different object and the reflog still holds it
        let after = text(&root, &["rev-parse", "HEAD"]);
        assert_ne!(before, after);
        assert_eq!(text(&root, &["rev-parse", "HEAD@{1}"]), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn amend_with_an_empty_message_keeps_the_old_one() {
        let root = scratch("amend-keep");
        init(&root);
        let repo = repo_at(&root);

        stage_file(&root, "extra.txt");
        let res = commit(
            &repo,
            "",
            &StageOpts::default(),
            &CommitOpts {
                expected_head: None,
                amend: true,
                signoff: false,
                ..CommitOpts::default()
            },
            60,
        );
        assert_eq!(res.status, Status::Committed, "{}", res.message);
        assert_eq!(
            text(&root, &["log", "-1", "--format=%s"]),
            "seed",
            "--no-edit must keep the message being amended"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn signoff_appends_the_trailer_to_an_ordinary_commit() {
        let root = scratch("signoff");
        init(&root);
        let repo = repo_at(&root);

        stage_file(&root, "signed.txt");
        let res = commit(
            &repo,
            "signed work",
            &StageOpts::default(),
            &CommitOpts {
                expected_head: None,
                amend: false,
                signoff: true,
                ..CommitOpts::default()
            },
            60,
        );
        assert_eq!(res.status, Status::Committed, "{}", res.message);
        let body = text(&root, &["log", "-1", "--format=%B"]);
        assert!(
            body.contains("Signed-off-by: GitDash Test <test@gitdash.invalid>"),
            "missing trailer in: {body}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_amend_that_would_change_nothing_is_refused_as_nothing() {
        let root = scratch("amend-noop");
        init(&root);
        let repo = repo_at(&root);
        let res = commit(
            &repo,
            "",
            &StageOpts::default(),
            &CommitOpts {
                expected_head: None,
                amend: true,
                signoff: false,
                ..CommitOpts::default()
            },
            60,
        );
        assert_eq!(res.status, Status::Nothing, "{}", res.message);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A merge stopped on a conflict, so `<file>` carries a `UU` record.
    ///
    /// The file is created at the given path so a caller can put it inside a directory —
    /// the shape that exposes whether the guard resolves pathspecs or compares strings.
    fn conflicted_at(label: &str, file: &str) -> PathBuf {
        let root = scratch(label);
        init(&root);
        let path = root.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, "base\n").unwrap();
        text(&root, &["add", "--", file]);
        text(&root, &["commit", "-qm", "base"]);
        text(&root, &["switch", "-q", "-c", "other"]);
        std::fs::write(&path, "theirs\n").unwrap();
        text(&root, &["commit", "-qam", "theirs"]);
        text(&root, &["switch", "-q", "main"]);
        std::fs::write(&path, "ours\n").unwrap();
        text(&root, &["commit", "-qam", "ours"]);
        // The merge is expected to fail, so it cannot go through `text`
        let _ = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["merge", "other"])
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        // Checked through the same reader the code uses, not through the line form: that
        // form C-quotes a non-ASCII name, which is the very difference these tests exist to
        // pin, and a fixture that verified itself with it could not describe its own state.
        assert_eq!(
            crate::git::working_tree::conflicted_paths(&root, &[]).unwrap(),
            vec![file.to_string()],
            "the fixture must actually be conflicted"
        );
        root
    }

    fn conflicted(label: &str) -> PathBuf {
        conflicted_at(label, "f.txt")
    }

    #[test]
    fn unstaging_a_conflicted_path_is_refused_and_the_conflict_record_survives() {
        let root = conflicted("unstage-conflicted");
        let repo = repo_at(&root);
        let result = stage(
            &repo,
            &StageOpts {
                unstage: vec!["f.txt".to_string()],
                ..StageOpts::default()
            },
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(result.message.contains("f.txt"), "{}", result.message);
        assert!(
            result.message.contains("--unstage-conflicted"),
            "the refusal must name its own escape: {}",
            result.message
        );
        assert_eq!(
            crate::git::working_tree::conflicted_paths(&root, &[]).unwrap(),
            vec!["f.txt".to_string()],
            "the unmerged record must be exactly as it was"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_directory_pathspec_cannot_walk_past_the_conflict_guard() {
        // The hole this test exists for: the guard once compared `--unstage`'s values as
        // literal strings against the conflicted filenames, so `--unstage src` — a
        // directory, which `git restore --staged` accepts and expands — matched nothing and
        // dropped the conflict record for everything inside it.
        let root = conflicted_at("unstage-directory", "src/f.txt");
        let repo = repo_at(&root);
        let result = stage(
            &repo,
            &StageOpts {
                unstage: vec!["src".to_string()],
                ..StageOpts::default()
            },
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(result.message.contains("src/f.txt"), "{}", result.message);
        assert_eq!(
            crate::git::working_tree::conflicted_paths(&root, &[]).unwrap(),
            vec!["src/f.txt".to_string()],
            "the unmerged record must survive a directory pathspec"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_path_only_the_nul_form_spells_correctly_is_still_refused() {
        // The line form C-quotes this name, so a guard reading it would compare
        // `"r\303\251sum\303\251.txt"` against the caller's `résumé.txt` and let the
        // unstage through — the paths hardest to notice being exactly the ones it misses.
        let root = conflicted_at("unstage-nonascii", "résumé.txt");
        let repo = repo_at(&root);
        let result = stage(
            &repo,
            &StageOpts {
                unstage: vec!["résumé.txt".to_string()],
                ..StageOpts::default()
            },
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(result.message.contains("résumé.txt"), "{}", result.message);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn magic_looking_filename_does_not_widen_the_conflict_preflight() {
        let root = conflicted_at("unstage-literal-magic", "literal1.txt");
        let repo = repo_at(&root);
        std::fs::write(root.join("literal[1].txt"), "independent staged file\n").unwrap();
        text(
            &root,
            &["--literal-pathspecs", "add", "--", "literal[1].txt"],
        );

        let result = stage(
            &repo,
            &StageOpts {
                unstage: vec!["literal[1].txt".into()],
                ..StageOpts::default()
            },
        );
        assert_ne!(
            result.status,
            Status::Failed,
            "a sibling selected only by bracket pathspec magic must not block the exact file: {}",
            result.message
        );
        assert_eq!(
            text(
                &root,
                &[
                    "--literal-pathspecs",
                    "ls-files",
                    "--stage",
                    "--",
                    "literal[1].txt"
                ]
            ),
            "",
            "only the exact magic-looking file should be unstaged"
        );
        assert_eq!(
            crate::git::working_tree::conflicted_paths(&root, &[]).unwrap(),
            vec!["literal1.txt".to_string()],
            "the sibling conflict must remain untouched"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_named_flag_performs_the_refused_unstage() {
        let root = conflicted("unstage-conflicted-forced");
        let repo = repo_at(&root);
        let result = stage(
            &repo,
            &StageOpts {
                unstage: vec!["f.txt".to_string()],
                allow_conflicted: true,
                ..StageOpts::default()
            },
        );
        assert_ne!(result.status, Status::Failed, "{}", result.message);
        assert!(
            crate::git::working_tree::conflicted_paths(&root, &[])
                .unwrap()
                .is_empty(),
            "the explicit spelling is what drops the record"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staging_a_conflicted_path_stays_the_documented_way_to_resolve_it() {
        let root = conflicted("stage-conflicted");
        let repo = repo_at(&root);
        std::fs::write(root.join("f.txt"), "resolved\n").unwrap();
        let result = stage(
            &repo,
            &StageOpts {
                stage: vec!["f.txt".to_string()],
                ..StageOpts::default()
            },
        );
        assert_ne!(result.status, Status::Failed, "{}", result.message);
        assert!(
            crate::git::working_tree::conflicted_paths(&root, &[])
                .unwrap()
                .is_empty(),
            "staging is how a conflict is marked resolved, and must not be gated"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_else_all_preserves_an_existing_partial_index() {
        let root = scratch("staged-else-all-index");
        init(&root);
        let repo = repo_at(&root);

        std::fs::write(root.join("partial.txt"), "base one\nbase two\n").unwrap();
        text(&root, &["add", "--", "partial.txt"]);
        text(&root, &["commit", "-qm", "baseline"]);

        // The index holds the first edit; the working tree then moves on independently.
        std::fs::write(root.join("partial.txt"), "staged one\nbase two\n").unwrap();
        text(&root, &["add", "--", "partial.txt"]);
        std::fs::write(root.join("partial.txt"), "staged one\nunstaged two\n").unwrap();
        std::fs::write(root.join("untracked.txt"), "leave me out\n").unwrap();

        let result = commit(
            &repo,
            "only the index",
            &StageOpts {
                all_if_empty: true,
                ..StageOpts::default()
            },
            &CommitOpts::default(),
            60,
        );
        assert_eq!(result.status, Status::Committed, "{}", result.message);
        assert_eq!(
            text(&root, &["show", "HEAD:partial.txt"]),
            "staged one\nbase two",
            "the unstaged half of a partially staged file must not leak into the commit"
        );
        let status = text(&root, &["status", "--porcelain"]);
        assert!(status.contains("M partial.txt"), "{status}");
        assert_eq!(
            text(&root, &["diff", "--name-only"]),
            "partial.txt",
            "the remaining partial-file edit must still be unstaged"
        );
        assert!(status.contains("?? untracked.txt"), "{status}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_else_all_adds_every_change_when_nothing_is_staged() {
        let root = scratch("staged-else-all-working-tree");
        init(&root);
        let repo = repo_at(&root);

        std::fs::write(root.join(".gitignore"), "*.ignored\n").unwrap();
        std::fs::write(root.join("modified.txt"), "before\n").unwrap();
        std::fs::write(root.join("deleted.txt"), "delete me\n").unwrap();
        text(&root, &["add", "-A"]);
        text(&root, &["commit", "-qm", "baseline"]);

        std::fs::write(root.join("modified.txt"), "after\n").unwrap();
        std::fs::remove_file(root.join("deleted.txt")).unwrap();
        std::fs::write(root.join("untracked.txt"), "new\n").unwrap();
        std::fs::write(root.join("private.ignored"), "ignored\n").unwrap();

        let result = commit(
            &repo,
            "all working changes",
            &StageOpts {
                all_if_empty: true,
                ..StageOpts::default()
            },
            &CommitOpts::default(),
            60,
        );
        assert_eq!(result.status, Status::Committed, "{}", result.message);

        let mut committed = text(&root, &["show", "--format=", "--name-only", "HEAD"])
            .lines()
            .map(str::to_string)
            .collect::<Vec<_>>();
        committed.sort();
        assert_eq!(
            committed,
            ["deleted.txt", "modified.txt", "untracked.txt"],
            "tracked modifications, deletions and untracked files are the all scope"
        );
        assert_eq!(text(&root, &["status", "--porcelain"]), "");
        assert_eq!(
            text(&root, &["status", "--porcelain", "--ignored"]),
            "!! private.ignored",
            "git add -A must keep ordinary ignored files out"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_else_all_cannot_hide_a_gitlink_through_repository_config() {
        let root = scratch("staged-else-all-gitlink");
        init(&root);
        let repo = repo_at(&root);

        let nested = root.join("embedded");
        std::fs::create_dir_all(&nested).unwrap();
        init(&nested);
        text(&root, &["add", "--", "embedded"]);
        text(&root, &["config", "diff.ignoreSubmodules", "all"]);
        std::fs::write(root.join("untracked.txt"), "must stay out\n").unwrap();

        let result = commit(
            &repo,
            "only the staged gitlink",
            &StageOpts {
                all_if_empty: true,
                ..StageOpts::default()
            },
            &CommitOpts::default(),
            60,
        );
        assert_eq!(result.status, Status::Committed, "{}", result.message);
        assert_eq!(
            text(&root, &["ls-tree", "--name-only", "HEAD"]),
            "embedded",
            "diff.ignoreSubmodules must not widen the commit beyond the staged gitlink"
        );
        assert_eq!(
            text(&root, &["status", "--porcelain", "--untracked-files=all"]),
            "?? untracked.txt",
            "the unrelated untracked file must remain outside the commit"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_else_all_writes_the_first_commit_of_an_unborn_repository() {
        let root = scratch("staged-else-all-unborn");
        init_unborn(&root);
        let repo = repo_at(&root);
        std::fs::write(root.join("first.txt"), "first commit\n").unwrap();

        let result = commit(
            &repo,
            "initial commit",
            &StageOpts {
                all_if_empty: true,
                ..StageOpts::default()
            },
            &CommitOpts::default(),
            60,
        );
        assert_eq!(result.status, Status::Committed, "{}", result.message);
        assert_eq!(text(&root, &["rev-list", "--count", "HEAD"]), "1");
        assert_eq!(text(&root, &["show", "HEAD:first.txt"]), "first commit");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_else_all_fails_closed_when_staged_state_cannot_be_read() {
        let root = scratch("staged-else-all-not-a-repository");
        let repo = repo_at(&root);
        std::fs::write(root.join("untracked.txt"), "must stay untracked\n").unwrap();

        let result = commit(
            &repo,
            "must not stage",
            &StageOpts {
                all_if_empty: true,
                ..StageOpts::default()
            },
            &CommitOpts::default(),
            60,
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert!(
            result
                .message
                .contains("couldn't determine whether changes are staged"),
            "{}",
            result.message
        );
        assert!(
            !root.join(".git").exists(),
            "no staging command may have run"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_else_all_never_marks_conflicts_resolved() {
        let root = conflicted("staged-else-all-conflict");
        let repo = repo_at(&root);

        let result = commit(
            &repo,
            "must not commit markers",
            &StageOpts {
                all_if_empty: true,
                ..StageOpts::default()
            },
            &CommitOpts::default(),
            60,
        );
        assert_eq!(result.status, Status::Failed, "{}", result.message);
        assert_eq!(
            crate::git::working_tree::conflicted_paths(&root, &[]).unwrap(),
            vec!["f.txt".to_string()],
            "the unmerged index record must survive the default commit action"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_plain_commit_still_requires_a_message_and_a_staged_index() {
        let root = scratch("plain");
        init(&root);
        let repo = repo_at(&root);
        let empty_message = commit(
            &repo,
            "  ",
            &StageOpts::default(),
            &CommitOpts::default(),
            60,
        );
        assert_eq!(empty_message.status, Status::Failed);

        let empty_index = commit(
            &repo,
            "msg",
            &StageOpts::default(),
            &CommitOpts::default(),
            60,
        );
        assert_eq!(empty_index.status, Status::Nothing);
        let _ = std::fs::remove_dir_all(&root);
    }
}
