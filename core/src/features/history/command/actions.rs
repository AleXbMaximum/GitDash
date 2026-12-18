use super::{ResetMode, Resume};
use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

// `--end-of-options` sits before every caller-supplied name or revision below. These
// argv values arrive verbatim from the GUI and from agent-assembled command lines, and
// without the separator git parses an option-shaped value (`--output=…`, `--force`) as
// its own flag — on a diff-porcelain command that can overwrite an arbitrary file.

pub(super) fn create_branch(repo: &Repo, name: &str, at: Option<&str>, checkout: bool) -> OpResult {
    let dir = Path::new(&repo.path);
    let mut args = vec!["branch", "--end-of-options", name];
    if let Some(sha) = at {
        args.push(sha);
    }
    let out = git::command::run(dir, &args);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("branch failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    let place = at
        .map(short)
        .map(|s| format!(" at {s}"))
        .unwrap_or_default();
    if !checkout {
        return res(
            repo,
            Status::Branched,
            format!("Created branch {name}{place}"),
        );
    }
    // Two steps rather than `checkout -b`, so the branch is created exactly as the plain
    // spelling creates it and only the switch can fail. When it does — uncommitted work in
    // the way, usually — the half that happened is reported plainly instead of averaged
    // into one failure.
    let switched = git::command::run(dir, &["checkout", "--end-of-options", name]);
    if !switched.ok() {
        return res(
            repo,
            Status::Manual,
            format!(
                "Created branch {name}{place}, but switching failed: {}",
                switched.err_reason()
            ),
        );
    }
    res(
        repo,
        Status::Branched,
        format!("Created branch {name}{place} and switched to it"),
    )
}

pub(super) fn rename_branch(repo: &Repo, from: &str, to: &str) -> OpResult {
    let dir = Path::new(&repo.path);
    // Plain -m only: it refuses to overwrite an existing branch, and there is no -M
    // spelling anywhere in this tool — renaming over a branch is deleting it.
    let out = git::command::run(dir, &["branch", "-m", "--end-of-options", from, to]);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("rename failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    res(
        repo,
        Status::Branched,
        format!("Renamed branch {from} to {to} (a remote branch, if any, keeps its old name)"),
    )
}

pub(super) fn delete_branch(repo: &Repo, name: &str, force: bool) -> OpResult {
    let dir = Path::new(&repo.path);
    let out = git::command::run(
        dir,
        &[
            "branch",
            if force { "-D" } else { "-d" },
            "--end-of-options",
            name,
        ],
    );
    if !out.ok() {
        // git's own refusals are the useful part here — "not fully merged" for -d on an
        // unmerged branch, "checked out at" for the current one — so relay them
        return res(
            repo,
            Status::Failed,
            format!("delete failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    res(repo, Status::Deleted, format!("Deleted branch {name}"))
}

pub(super) fn tag(repo: &Repo, name: &str, at: Option<&str>, message: Option<&str>) -> OpResult {
    let dir = Path::new(&repo.path);
    let mut args = vec!["tag"];
    // A message makes it annotated: a real tag object with author and date, which is what
    // release tooling reads. Without one the tag stays the lightweight ref it always was.
    if let Some(text) = message {
        args.extend(["-a", "-m", text]);
    }
    args.extend(["--end-of-options", name]);
    if let Some(sha) = at {
        args.push(sha);
    }
    let out = git::command::run(dir, &args);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("tag failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    let place = at.map(short).unwrap_or_else(|| "HEAD".into());
    let kind = if message.is_some() {
        " (annotated)"
    } else {
        ""
    };
    res(
        repo,
        Status::Tagged,
        format!("Tagged {place} as {name}{kind}"),
    )
}

pub(super) fn delete_tag(repo: &Repo, name: &str) -> OpResult {
    let dir = Path::new(&repo.path);
    let out = git::command::run(dir, &["tag", "-d", "--end-of-options", name]);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("tag delete failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    res(
        repo,
        Status::Deleted,
        format!("Deleted tag {name} (local only — a pushed tag stays on the remote)"),
    )
}

pub(super) fn checkout_commit(repo: &Repo, sha: &str) -> OpResult {
    let dir = Path::new(&repo.path);
    // --detach spelled out even though a raw sha implies it: the value may be a tag name,
    // and without the flag that would try to check out a branch of the same name instead.
    // git's own refusal protects uncommitted work, exactly as branch checkout relies on.
    let out = git::command::run(dir, &["checkout", "--detach", "--end-of-options", sha]);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("checkout failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    res(
        repo,
        Status::Switched,
        format!(
            "Detached HEAD at {} — no branch moves; switch to a branch to leave",
            short(sha)
        ),
    )
}

pub(super) fn archive(repo: &Repo, target: &str, out_path: &Path) -> OpResult {
    let dir = Path::new(&repo.path);
    // Every git invocation runs with `-C <repo dir>`, so a relative -o would land inside
    // the work tree — and then show up as an untracked file on this repository's own row.
    // Anchor it to the invocation's directory, which is the base `--export` and `--report`
    // already give the same flag. An absolute path (every call the desktop makes) is
    // untouched.
    let resolved = if out_path.is_absolute() {
        out_path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(out_path))
            .unwrap_or_else(|_| out_path.to_path_buf())
    };
    let Some(out_str) = resolved.to_str() else {
        return res(
            repo,
            Status::Failed,
            "archive path is not valid UTF-8".to_string(),
        );
    };
    // -o picks the format from the extension (.zip, .tar, .tar.gz), which is also what
    // the save dialog offers. Only tracked files at that commit go in — never the working
    // tree, untracked files, or .git itself.
    let out = git::command::run(dir, &["archive", "-o", out_str, "--end-of-options", target]);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("archive failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    // The resolved path, not the spelling given: the receipt names where the file is
    res(
        repo,
        Status::Archived,
        format!("Archived {} into {}", short(target), resolved.display()),
    )
}

/// Did this run leave its stop-marker behind — when none was there before it started?
///
/// The snapshot half is the load-bearing part. A marker already present means an
/// **earlier** operation is mid-flight and git refused to even start this one; blaming
/// this op — worse, advising an `--abort` that would throw away the user's half-resolved
/// conflicts from that earlier operation — was precisely the bug here. When the marker
/// pre-existed, the honest answer is git's own refusal, relayed as a failure.
fn newly_stopped(before: bool, now: bool) -> bool {
    !before && now
}

pub(super) fn cherry_pick(repo: &Repo, sha: &str) -> OpResult {
    let dir = Path::new(&repo.path);
    let already = in_progress(dir, "CHERRY_PICK_HEAD");
    let out = git::command::run(dir, &["cherry-pick", "--end-of-options", sha]);
    if out.ok() {
        return res(
            repo,
            Status::Picked,
            format!("Cherry-picked {} onto {}", short(sha), repo.branch),
        );
    }
    if newly_stopped(already, in_progress(dir, "CHERRY_PICK_HEAD")) {
        if has_conflicts(dir) {
            return res(
                repo,
                Status::Manual,
                format!(
                    "Cherry-pick of {} stopped on conflicts — resolve and commit, or run git cherry-pick --abort",
                    short(sha)
                ),
            )
            .git_says(&out.stderr);
        }
        // Applied to nothing: the change is already here (a squash-merge, usually), and
        // git stops rather than create an empty commit. --abort works too, but --skip is
        // the answer to the question actually being asked.
        return res(
            repo,
            Status::Manual,
            format!(
                "Cherry-pick of {} produces an empty commit — the change is already on {}; run git cherry-pick --skip (or --abort)",
                short(sha),
                repo.branch
            ),
        );
    }
    res(
        repo,
        Status::Failed,
        format!("cherry-pick failed: {}", out.err_reason()),
    )
    .git_says(&out.stderr)
}

pub(super) fn revert(repo: &Repo, sha: &str) -> OpResult {
    let dir = Path::new(&repo.path);
    let already = in_progress(dir, "REVERT_HEAD");
    let out = git::command::run(dir, &["revert", "--no-edit", "--end-of-options", sha]);
    if out.ok() {
        return res(
            repo,
            Status::Reverted,
            format!("Reverted {} with a new commit", short(sha)),
        );
    }
    if newly_stopped(already, in_progress(dir, "REVERT_HEAD")) {
        if has_conflicts(dir) {
            return res(
                repo,
                Status::Manual,
                format!(
                    "Revert of {} stopped on conflicts — resolve and commit, or run git revert --abort",
                    short(sha)
                ),
            )
            .git_says(&out.stderr);
        }
        return res(
            repo,
            Status::Manual,
            format!(
                "Revert of {} produces an empty commit — nothing left to undo; run git revert --skip (or --abort)",
                short(sha)
            ),
        );
    }
    res(
        repo,
        Status::Failed,
        format!("revert failed: {}", out.err_reason()),
    )
    .git_says(&out.stderr)
}

pub(super) fn merge(repo: &Repo, target: &str, pinned: &str, branch: Option<&str>) -> OpResult {
    let dir = Path::new(&repo.path);
    let already = in_progress(dir, "MERGE_HEAD");
    // Hidden repository config must not turn a confirmed history operation into a second,
    // implicit stash workflow whose restore can conflict after Git reports merge success;
    // nor may an ignored local file disappear because the target starts tracking its path.
    // --ff overrides merge.ff=only while retaining a fast-forward when one is possible.
    // branch.<current>.mergeOptions can also append a second strategy after --strategy=ort,
    // so clear only the exact branch verified during preparation.
    let args = [
        "merge",
        "--ff",
        "--strategy=ort",
        "--no-autostash",
        "--no-overwrite-ignore",
        "--no-edit",
        "--end-of-options",
        pinned,
    ];
    let out = if let Some(branch) = branch {
        let merge_options = format!("branch.{branch}.mergeOptions");
        git::command::run_with_config(dir, &[(merge_options.as_str(), "")], &args)
    } else {
        git::command::run(dir, &args)
    };
    if out.ok() {
        if out.stdout.contains("Already up to date") {
            return integrated_result(
                repo,
                dir,
                Status::Uptodate,
                format!("Already up to date with {target}"),
            );
        }
        return integrated_result(
            repo,
            dir,
            Status::Merged,
            format!("Merged {target} into {}", repo.branch),
        );
    }
    if newly_stopped(already, in_progress(dir, "MERGE_HEAD")) {
        return res(
            repo,
            Status::Manual,
            format!(
                "Merge of {target} stopped on conflicts — resolve and commit, or run git merge --abort"
            ),
        )
        // git lists every conflicted path here, and that list is the thing to act on.
        .git_says(&out.stdout);
    }
    res(
        repo,
        Status::Failed,
        format!("merge failed: {}", out.err_reason()),
    )
    .git_says(&out.stderr)
}

pub(super) fn rebase(repo: &Repo, target: &str, pinned: &str) -> OpResult {
    let dir = Path::new(&repo.path);
    let already = rebase_in_progress(dir);
    let out = git::command::run(
        dir,
        &[
            "rebase",
            "--merge",
            "--strategy=ort",
            "--no-rebase-merges",
            "--no-reapply-cherry-picks",
            "--no-update-refs",
            "--no-fork-point",
            "--no-autostash",
            "--end-of-options",
            pinned,
        ],
    );
    if out.ok() {
        return integrated_result(
            repo,
            dir,
            Status::Rebased,
            format!("Rebased {} onto {target}", repo.branch),
        );
    }
    if newly_stopped(already, rebase_in_progress(dir)) {
        if has_conflicts(dir) {
            return res(
                repo,
                Status::Manual,
                format!(
                    "Rebase onto {target} stopped on conflicts — resolve and run git rebase --continue, or git rebase --abort"
                ),
            )
            .git_says(&out.stdout);
        }
        return res(
            repo,
            Status::Manual,
            format!(
                "Rebase onto {target} stopped with nothing to apply — run git rebase --skip or --continue, or git rebase --abort"
            ),
        );
    }
    res(
        repo,
        Status::Failed,
        format!("rebase failed: {}", out.err_reason()),
    )
    .git_says(&out.stderr)
}

fn integrated_result(repo: &Repo, dir: &Path, status: Status, message: String) -> OpResult {
    match git::rev::resolve_commit(dir, "HEAD") {
        Ok(head) => res(repo, status, message).head_oid(head),
        Err(reason) => res(
            repo,
            Status::Manual,
            format!(
                "{message}, but GitDash couldn't verify the exact resulting HEAD ({reason}); refresh before any follow-up push"
            ),
        ),
    }
}

pub(super) fn reset(repo: &Repo, sha: &str, mode: ResetMode) -> OpResult {
    let dir = Path::new(&repo.path);
    let out = git::command::run(dir, &["reset", mode.flag(), "--end-of-options", sha]);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("reset failed: {}", out.err_reason()),
        )
        .git_says(&out.stderr);
    }
    res(
        repo,
        Status::Reset,
        format!(
            "Reset {} to {} ({}) — the previous position is kept as ORIG_HEAD",
            repo.branch,
            short(sha),
            mode.name()
        ),
    )
}

/// Finish, skip or abandon the operation currently holding the repository.
///
/// Which operation is never taken from the caller: git's markers are asked immediately
/// before acting, so a confirmation written about a merge cannot run `git rebase --abort`
/// because the state moved in between. `expected` is the operation the confirmation named;
/// a mismatch stops rather than acting on whatever is there now.
pub(super) fn resume(repo: &Repo, step: Resume, expected: Option<&str>) -> OpResult {
    let dir = Path::new(&repo.path);
    let Some(operation) = git::sequencer::detect(dir) else {
        return res(
            repo,
            Status::Nothing,
            "No merge, rebase, cherry-pick or revert is in progress",
        );
    };
    if let Some(expected) = expected {
        if expected != operation.as_str() {
            return res(
                repo,
                Status::Manual,
                format!(
                    "This repository is now in a {} rather than the {expected} you confirmed — refresh and choose again",
                    operation.as_str()
                ),
            );
        }
    }
    if step == Resume::Skip && !operation.skippable() {
        return res(
            repo,
            Status::Failed,
            "A merge is a single step, so there is nothing to skip — continue it or abort it",
        );
    }
    // Continuing needs every conflict resolved and staged; git says so itself, but its
    // wording talks about the editor rather than about what to do here.
    if step == Resume::Continue {
        let unresolved = conflicted_paths(dir);
        if !unresolved.is_empty() {
            return res(
                repo,
                Status::Manual,
                format!(
                    "{} file(s) are still conflicted — resolve them and stage each one, then continue",
                    unresolved.len()
                ),
            );
        }
    }

    // No --no-edit: `git merge --continue` accepts no arguments at all. What keeps the
    // editor shut is GIT_EDITOR=true, set on every invocation in git::command.
    let args = [operation.as_str(), step.flag()];
    let out = git::command::run_timeout(dir, &args, 120);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!(
                "{} {} failed: {}",
                operation.as_str(),
                step.flag(),
                out.err_reason()
            ),
        );
    }

    // Still stopped after a continue or skip means the next step conflicted in its turn —
    // an ordinary outcome of a multi-commit rebase, and a manual one rather than a failure.
    if let Some(now) = git::sequencer::detect(dir) {
        let remaining = conflicted_paths(dir);
        return res(
            repo,
            Status::Manual,
            if remaining.is_empty() {
                format!(
                    "The {} moved on and is stopped again — nothing is conflicted, so continue it",
                    now.as_str()
                )
            } else {
                format!(
                    "The {} moved on and stopped on {} conflicted file(s)",
                    now.as_str(),
                    remaining.len()
                )
            },
        );
    }

    let message = match step {
        Resume::Continue => format!("Finished the {}", operation.as_str()),
        Resume::Skip => format!("Skipped that step; the {} finished", operation.as_str()),
        Resume::Abort => format!(
            "Aborted the {} — the repository is back where it began",
            operation.as_str()
        ),
    };
    let status = match step {
        Resume::Abort => Status::Reset,
        _ => match operation {
            git::sequencer::Sequencer::Merge => Status::Merged,
            git::sequencer::Sequencer::Rebase => Status::Rebased,
            // An am applies patches as commits, which is what a pick does
            git::sequencer::Sequencer::CherryPick | git::sequencer::Sequencer::Am => Status::Picked,
            git::sequencer::Sequencer::Revert => Status::Reverted,
        },
    };
    integrated_result(repo, dir, status, message)
}

/// Whether a stopped operation left its head marker behind. Resolved through rev-parse
/// rather than by path, because a linked worktree's .git is a file, not a directory.
pub(super) fn in_progress(dir: &Path, marker: &str) -> bool {
    git::command::run(dir, &["rev-parse", "--verify", "-q", marker]).ok()
}

/// Files currently in conflict — what separates "stopped on conflicts" from "stopped with
/// nothing to apply". Both leave the same sequencer marker behind, and the way out
/// differs (--abort after resolving versus --skip).
fn has_conflicts(dir: &Path) -> bool {
    !conflicted_paths(dir).is_empty()
}

/// The conflicted files, for the sentences that count them.
///
/// An unreadable answer becomes an empty list here rather than an error: these call sites
/// are describing a stop that has already happened, and "0 files conflict" reads the same
/// as the message they would otherwise print. The guard in `features::changes` uses the
/// same reader and does the opposite, because there a wrong answer lets a write through.
fn conflicted_paths(dir: &Path) -> Vec<String> {
    git::working_tree::conflicted_paths(dir, &[]).unwrap_or_default()
}

/// A stopped rebase has no single head marker; its state is a directory under .git,
/// whose real location --git-path resolves (worktrees again)
pub(super) fn rebase_in_progress(dir: &Path) -> bool {
    for state in ["rebase-merge", "rebase-apply"] {
        let out = git::command::run(dir, &["rev-parse", "--git-path", state]);
        if out.ok() {
            let p = out.text().to_string();
            let path = Path::new(&p);
            let resolved = if path.is_absolute() {
                path.to_path_buf()
            } else {
                dir.join(path)
            };
            if resolved.exists() {
                return true;
            }
        }
    }
    false
}

/// A 40-hex sha shortens to 7 characters for display; anything else (a branch name, an
/// already-short sha) reads best as given
pub(super) fn short(sha: &str) -> String {
    if sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        sha[..7].to_string()
    } else {
        sha.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{init, opts, repo_at, scratch, sh, text};
    use super::super::{run, Op};
    use super::*;
    use crate::domain::operation::Status;

    #[test]
    fn a_full_sha_shortens_and_anything_else_stays() {
        assert_eq!(short("0123456789abcdef0123456789abcdef01234567"), "0123456");
        assert_eq!(short("main"), "main");
        assert_eq!(short("abc1234"), "abc1234");
    }

    /// A repository whose `main` and `side` both changed the same line, so any integration
    /// of one into the other stops.
    fn conflicting(label: &str) -> std::path::PathBuf {
        let root = scratch(label);
        init(&root);
        std::fs::write(root.join("f.txt"), "base\n").unwrap();
        sh(&root, &["add", "--", "f.txt"]);
        sh(&root, &["commit", "-qm", "base"]);
        sh(&root, &["switch", "-q", "-c", "side"]);
        std::fs::write(root.join("f.txt"), "side\n").unwrap();
        sh(&root, &["commit", "-qam", "side change"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("f.txt"), "main\n").unwrap();
        sh(&root, &["commit", "-qam", "main change"]);
        root
    }

    #[test]
    fn resume_finishes_a_stopped_merge_only_once_its_conflicts_are_staged() {
        let root = conflicting("resume-merge");
        let repo = repo_at(&root);
        let before = text(&root, &["rev-parse", "HEAD"]);
        assert_eq!(
            run(&repo, &Op::Merge("side".to_string()), &opts()).status,
            Status::Manual,
            "the merge must stop on the conflict"
        );

        // Continuing with the conflict unresolved is refused, and says why
        let early = run(&repo, &Op::Resume(Resume::Continue), &opts());
        assert_eq!(early.status, Status::Manual, "{}", early.message);
        assert!(
            early.message.contains("still conflicted"),
            "{}",
            early.message
        );

        // A merge has one step, so there is nothing to skip
        let skipped = run(&repo, &Op::Resume(Resume::Skip), &opts());
        assert_eq!(skipped.status, Status::Failed, "{}", skipped.message);

        std::fs::write(root.join("f.txt"), "resolved\n").unwrap();
        sh(&root, &["add", "--", "f.txt"]);
        let done = run(&repo, &Op::Resume(Resume::Continue), &opts());
        assert_eq!(done.status, Status::Merged, "{}", done.message);
        assert_ne!(text(&root, &["rev-parse", "HEAD"]), before);
        assert_eq!(
            run(&repo, &Op::Resume(Resume::Abort), &opts()).status,
            Status::Nothing,
            "with nothing in progress there is nothing to abort"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn abort_returns_a_stopped_rebase_to_where_it_began() {
        let root = conflicting("resume-abort");
        let repo = repo_at(&root);
        let before = text(&root, &["rev-parse", "HEAD"]);
        assert_eq!(
            run(&repo, &Op::Rebase("side".to_string()), &opts()).status,
            Status::Manual
        );

        let aborted = run(&repo, &Op::Resume(Resume::Abort), &opts());
        assert_eq!(aborted.status, Status::Reset, "{}", aborted.message);
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), before);
        assert_eq!(text(&root, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_confirmation_written_about_another_operation_stops_instead_of_acting() {
        let root = conflicting("resume-guard");
        let repo = repo_at(&root);
        assert_eq!(
            run(&repo, &Op::Merge("side".to_string()), &opts()).status,
            Status::Manual
        );

        let mismatched = run(
            &repo,
            &Op::Resume(Resume::Abort),
            &super::super::HistoryOpts {
                expected_operation: Some("rebase".to_string()),
                ..opts()
            },
        );
        assert_eq!(mismatched.status, Status::Manual, "{}", mismatched.message);
        assert!(
            mismatched.message.contains("rather than the rebase"),
            "{}",
            mismatched.message
        );
        // …and nothing happened: the merge is still stopped
        assert_eq!(
            crate::git::sequencer::detect(&root),
            Some(crate::git::sequencer::Sequencer::Merge)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn tag_variants_checkout_commit_and_archive_behave_as_described() {
        let root = scratch("graph-completion");
        init(&root);
        let repo = repo_at(&root);
        let head = text(&root, &["rev-parse", "HEAD"]);

        // Annotated tag: a real tag object, not a lightweight ref
        let annotated = run(
            &repo,
            &Op::Tag("v1".to_string()),
            &super::super::HistoryOpts {
                message: Some("first release".to_string()),
                ..opts()
            },
        );
        assert_eq!(annotated.status, Status::Tagged, "{}", annotated.message);
        assert_eq!(text(&root, &["cat-file", "-t", "v1"]), "tag");

        // Lightweight stays a plain ref
        let light = run(&repo, &Op::Tag("v2".to_string()), &opts());
        assert_eq!(light.status, Status::Tagged, "{}", light.message);
        assert_eq!(text(&root, &["cat-file", "-t", "v2"]), "commit");

        // Delete removes exactly the named tag
        let deleted = run(&repo, &Op::DeleteTag("v2".to_string()), &opts());
        assert_eq!(deleted.status, Status::Deleted, "{}", deleted.message);
        assert_eq!(text(&root, &["tag", "--list", "v2"]), "");

        // Archive writes the tracked files at the commit
        let out = root.join("snapshot.zip");
        let archived = run(
            &repo,
            &Op::Archive(head.clone()),
            &super::super::HistoryOpts {
                out: Some(out.clone()),
                ..opts()
            },
        );
        assert_eq!(archived.status, Status::Archived, "{}", archived.message);
        assert!(out.exists(), "the archive file must exist");

        // Detached checkout moves HEAD off the branch without moving the branch
        let main_before = text(&root, &["rev-parse", "refs/heads/main"]);
        let detached = run(&repo, &Op::CheckoutCommit(head.clone()), &opts());
        assert_eq!(detached.status, Status::Switched, "{}", detached.message);
        assert_eq!(
            text(&root, &["rev-parse", "--abbrev-ref", "HEAD"]),
            "HEAD",
            "HEAD must be detached"
        );
        assert_eq!(text(&root, &["rev-parse", "refs/heads/main"]), main_before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_configuration_cannot_replace_or_refuse_the_confirmed_ort_result() {
        let root = scratch("merge-configured-strategy");
        init(&root);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("incoming.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "incoming.txt"]);
        sh(&root, &["commit", "-qm", "incoming change"]);
        let target = text(&root, &["rev-parse", "incoming"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("local.txt"), "local\n").unwrap();
        sh(&root, &["add", "local.txt"]);
        sh(&root, &["commit", "-qm", "local change"]);
        sh(&root, &["branch", "-m", "a=b"]);
        let head = text(&root, &["rev-parse", "HEAD"]);
        let expected_tree = text(
            &root,
            &[
                "merge-tree",
                "--write-tree",
                "--no-messages",
                &head,
                &target,
            ],
        );
        sh(&root, &["config", "branch.a=b.mergeOptions", "-s ours"]);
        sh(&root, &["config", "merge.ff", "only"]);
        assert_eq!(
            text(&root, &["config", "--get", "branch.a=b.mergeOptions"]),
            "-s ours"
        );
        let mut repo = repo_at(&root);
        repo.branch = "a=b".to_string();

        let result = run(&repo, &Op::Merge("incoming".to_string()), &opts());

        assert_eq!(result.status, Status::Merged);
        assert_eq!(result.head_oid, text(&root, &["rev-parse", "HEAD"]));
        assert_eq!(
            text(&root, &["rev-parse", "HEAD^{tree}"]),
            expected_tree,
            "the committed tree must be the planned ort result"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("incoming.txt")).unwrap(),
            "incoming\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_does_not_expand_into_other_branches_through_repository_config() {
        let root = scratch("rebase-update-refs");
        init(&root);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("incoming.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "incoming.txt"]);
        sh(&root, &["commit", "-qm", "incoming change"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("first.txt"), "first\n").unwrap();
        sh(&root, &["add", "first.txt"]);
        sh(&root, &["commit", "-qm", "first local commit"]);
        sh(&root, &["branch", "side"]);
        let side = text(&root, &["rev-parse", "side"]);
        std::fs::write(root.join("second.txt"), "second\n").unwrap();
        sh(&root, &["add", "second.txt"]);
        sh(&root, &["commit", "-qm", "second local commit"]);
        sh(&root, &["config", "rebase.updateRefs", "true"]);

        let result = run(
            &repo_at(&root),
            &Op::Rebase("incoming".to_string()),
            &opts(),
        );

        assert_eq!(result.status, Status::Rebased);
        assert_eq!(
            text(&root, &["rev-parse", "side"]),
            side,
            "one confirmed branch must not silently rewrite another local branch"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
