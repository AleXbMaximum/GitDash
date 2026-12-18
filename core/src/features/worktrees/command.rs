//! Creating, removing and pruning work trees.
//!
//! These sit in the same class as `history`: aimed at exactly one named repository,
//! initiated by an explicit press, and confirmed in the GUI before the engine is called. No
//! batch ever reaches them.
//!
//! Safety rests on the same arrangement branch cleanup rests on — **let git be the final
//! gate**. `git worktree remove` refuses on its own while the tree holds modified or
//! untracked files, and `git worktree add` refuses a branch another tree already has checked
//! out. Neither refusal is re-implemented here, because a check of our own could be wrong in
//! the direction that loses work, whereas git's cannot. `--force` is reachable only through
//! `WorktreeOpts::force`, which the GUI sets from a second, separately worded button — the
//! same shape as `--force-delete` for branches.
//!
//! Pruning follows branch cleanup's two-step: report by default, act only when asked.

use crate::domain::manifest::Worktree;
use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

/// What one --repo is asked to do to its work trees. Mirrors `history::Op`: the CLI carries
/// it inside the typed application command, so parse and dispatch stay one match each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// git worktree add <path>, with the branch resolved first — checked out if it exists,
    /// created with `-b` if it does not, created tracking its remote if it exists only there
    Add(String),
    /// git worktree remove <path>; --force only under `WorktreeOpts::force`
    Remove(String),
    /// git worktree prune; --dry-run unless `WorktreeOpts::apply`
    Prune,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeOpts {
    /// The branch the new tree checks out, created if no branch of that name exists yet.
    ///
    /// Which of those it is, is decided here rather than by the caller: see `resolve_branch`.
    /// None lets git name a branch after the directory.
    pub branch: Option<String>,
    /// Where a branch being created starts. None means HEAD, as it does for git. It cannot be
    /// combined with a `branch` that already exists, because such a branch starts where it
    /// already is.
    pub from: Option<String>,
    /// Remove a tree git refuses to remove: one holding uncommitted work, or a locked one.
    /// Set only by the GUI's second confirmation and by `--worktree-force`.
    pub force: bool,
    /// Prune for real instead of reporting what would go.
    pub apply: bool,
}

pub fn run(repo: &Repo, op: &Op, opts: &WorktreeOpts) -> OpResult {
    match op {
        Op::Add(path) => add(repo, path, opts),
        Op::Remove(path) => remove(repo, path, opts.force),
        Op::Prune => prune(repo, opts.apply),
    }
}

/// The dry-run sentence, spelled here beside the operations so the preview and the real path
/// cannot drift apart — the arrangement `history` and `stash` both already have.
///
/// It takes the repository for the same reason `stash::describe` does: the sentence names what
/// the branch turns out to be, and only the repository knows.
pub fn describe(dir: &Path, op: &Op, opts: &WorktreeOpts) -> String {
    match op {
        Op::Add(path) => {
            let branch = branch_phrase(resolve_branch(dir, opts).as_ref());
            let from = match &opts.from {
                Some(f) => format!(" starting at {f}"),
                None => String::new(),
            };
            format!("add a work tree at {path}{branch}{from}")
        }
        Op::Remove(path) if opts.force => {
            format!("force-remove the work tree at {path} (uncommitted work there would be lost)")
        }
        Op::Remove(path) => {
            format!("remove the work tree at {path} (refused if it has uncommitted work)")
        }
        Op::Prune if opts.apply => {
            "prune the registrations of work trees that are gone".to_string()
        }
        Op::Prune => "list the registrations of work trees that are gone".to_string(),
    }
}

/// What the typed branch name turns out to be, asked of the repository itself.
///
/// This decision used to be made by the interface, from `Repo::branches` — a list `probe`
/// truncates to the 50 most recently touched refs. It was wrong in both directions there. An
/// existing branch that fell outside those 50 was handed to `-b`, which git refuses, so a work
/// tree could not be added on it at all; and a typed `origin/release` matched nothing in the
/// list, so `-b origin/release` created a local branch by that literal name, tracking nothing,
/// exiting 0 with only a warning. Neither is reachable from here, because `git::rev` asks git.
fn resolve_branch(dir: &Path, opts: &WorktreeOpts) -> Option<git::rev::BranchTarget> {
    opts.branch
        .as_deref()
        .map(|name| git::rev::branch_target(dir, name))
}

/// The tail both the dry run and the result use, so the two cannot describe it differently.
fn branch_phrase(target: Option<&git::rev::BranchTarget>) -> String {
    match target {
        Some(git::rev::BranchTarget::Local(name)) => format!(" on {name}"),
        Some(git::rev::BranchTarget::Tracking { local, remote }) => {
            format!(" on {local}, tracking {remote}")
        }
        Some(git::rev::BranchTarget::New(name)) => format!(" on a new branch {name}"),
        None => String::new(),
    }
}

// `--end-of-options` before every caller-supplied path and revision, for the reason spelled
// out in `history`: these values arrive verbatim from the GUI and from agent-assembled
// command lines, and an option-shaped one would otherwise be parsed as a flag.

fn add(repo: &Repo, path: &str, opts: &WorktreeOpts) -> OpResult {
    let dir = Path::new(&repo.path);
    let target = resolve_branch(dir, opts);

    // A start point applies only to a branch being created. Passing one for a branch that
    // already exists is a contradiction, and dropping it silently would hide that.
    if let Some(from) = &opts.from {
        let existing = match &target {
            Some(git::rev::BranchTarget::Local(name)) => Some(name),
            Some(git::rev::BranchTarget::Tracking { local, .. }) => Some(local),
            _ => None,
        };
        if let Some(name) = existing {
            return res(
                repo,
                Status::Failed,
                format!(
                    "{name} already exists, so it starts where it is — drop --worktree-from {from}"
                ),
            );
        }
    }

    let mut args = vec!["worktree", "add"];
    match &target {
        // A remote-only branch is created locally and set to track, the same arrangement
        // `checkout` makes, so that a later pull or push has an upstream.
        Some(git::rev::BranchTarget::Tracking { local, .. }) => {
            args.push("--track");
            args.push("-b");
            args.push(local);
        }
        Some(git::rev::BranchTarget::New(name)) => {
            args.push("-b");
            args.push(name);
        }
        Some(git::rev::BranchTarget::Local(_)) | None => {}
    }
    args.push("--end-of-options");
    args.push(path);
    match &target {
        // An existing branch is the commit-ish git checks out; there is no separate start.
        Some(git::rev::BranchTarget::Local(name)) => args.push(name),
        Some(git::rev::BranchTarget::Tracking { remote, .. }) => args.push(remote),
        Some(git::rev::BranchTarget::New(_)) | None => {
            if let Some(from) = &opts.from {
                args.push(from);
            }
        }
    }

    let out = git::command::run(dir, &args);
    if !out.ok() {
        // git's own refusals are the useful part: "already used by worktree at …" for a
        // branch another tree holds, "already exists" for an occupied directory. Relay them
        // rather than paraphrasing — they name the tree in the way, which is what to act on.
        return res(
            repo,
            Status::Failed,
            format!("worktree add failed: {}", out.err_reason()),
        );
    }
    let what = match (&target, &opts.from) {
        (Some(_), _) => branch_phrase(target.as_ref()),
        (None, Some(f)) => format!(" on {f}"),
        (None, None) => String::new(),
    };
    res(
        repo,
        Status::Added,
        format!("Added a work tree at {path}{what}"),
    )
}

/// Remove one, and let git decide whether it may go.
///
/// The absence of a dirty check here is the design, not an omission: git refuses a tree with
/// modified or untracked files, and refuses a locked one, before doing anything. A check of
/// ours could disagree with it — and the disagreement that matters is the one where we allow
/// a removal git would have stopped.
fn remove(repo: &Repo, path: &str, force: bool) -> OpResult {
    let dir = Path::new(&repo.path);
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push("--end-of-options");
    args.push(path);

    let out = git::command::run(dir, &args);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("worktree remove failed: {}", out.err_reason()),
        );
    }
    res(
        repo,
        Status::Deleted,
        format!("Removed the work tree at {path}"),
    )
}

/// Clear the administration of work trees whose directory is gone.
///
/// Report by default and act only under `apply`, the same two steps `--prune-branches` and
/// `--prune-apply` already have — and for the same reason: what is about to be cleared is
/// worth reading first. `-v` is what makes the report have any content at all; without it
/// `--dry-run` prints nothing and the answer would always look like "there is nothing here".
fn prune(repo: &Repo, apply: bool) -> OpResult {
    let dir = Path::new(&repo.path);
    let mut args = vec!["worktree", "prune", "-v"];
    if !apply {
        args.push("--dry-run");
    }

    let out = git::command::run(dir, &args);
    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("worktree prune failed: {}", out.err_reason()),
        );
    }

    // **stderr, not stdout.** `worktree prune -v` reports there and leaves stdout empty,
    // unlike `remote prune --dry-run` in `branches.rs`, which is read from stdout two modules
    // over. Read the wrong stream and the answer is always "nothing to clean up" — not an
    // error anybody would notice, merely a button that quietly stops working.
    let gone = pruned_names(&out.stderr);

    if gone.is_empty() {
        return res(repo, Status::Nothing, "No stale work-tree registrations");
    }
    let n = gone.len();
    if apply {
        return res(
            repo,
            Status::Pruned,
            format!("Pruned {n} stale work-tree registration(s)"),
        )
        .count(n as i64);
    }
    // manual, so the GUI draws it as needing a decision — which is exactly what it needs.
    res(
        repo,
        Status::Manual,
        format!("{n} stale work-tree registration(s) can be pruned — rerun with --worktree-prune-apply to do it"),
    )
    .count(n as i64)
}

/// Rebuild one work tree a manifest recorded.
///
/// Moves in one direction only, the rule manifest cloning holds to: an existing destination is left
/// alone, and nothing is ever overwritten. It needs the repository on disk already, which is
/// why the manifest restore use case applies these after every clone of the same run rather than alongside
/// them — a work tree cannot be added to a repository that is still being fetched.
///
/// The branch is handed over as it stands. After a fresh clone only the default branch exists
/// locally, and `git worktree add <path> <branch>` does the right thing with the rest: it finds
/// the single remote holding that name and creates a tracking branch along with the tree.
///
/// An empty branch means the tree was detached, and that needs `--detach` said out loud:
/// given a path and nothing else, git's convenience is to invent a branch named after the
/// directory and check it out — a branch that never existed on the exporting machine, sitting
/// in `busyBranches` blocking checkouts everywhere else. And when a branch by that name
/// already exists in another tree, the convenience turns into a refusal, failing a restore
/// that `--detach` would have completed.
pub fn restore(root: &Path, w: &Worktree) -> OpResult {
    let dest = root.join(&w.rel);
    let main = root.join(&w.main_rel);
    let path = dest.display().to_string();
    let res = |status: Status, msg: String| OpResult::new(&path, &w.rel, status, msg);

    if dest.exists() {
        return res(Status::Nothing, "Already there, left alone".into());
    }
    if !main.exists() {
        return res(
            Status::Failed,
            format!(
                "{} is not here, so there is no repository to add a work tree to",
                w.main_rel
            ),
        );
    }

    let mut args = vec!["worktree", "add"];
    if w.branch.is_empty() {
        args.push("--detach");
    }
    args.push("--end-of-options");
    args.push(path.as_str());
    if !w.branch.is_empty() {
        args.push(&w.branch);
    }
    let out = git::command::run(&main, &args);
    if !out.ok() {
        return res(
            Status::Failed,
            format!("worktree add failed: {}", out.err_reason()),
        );
    }
    let what = if w.branch.is_empty() {
        String::new()
    } else {
        format!(" on {}", w.branch)
    };
    res(
        Status::Added,
        format!("Added a work tree of {}{what}", w.main_rel),
    )
    .count(1)
}

/// The names out of a prune report: `Removing worktrees/<name>: <reason>`, one line each.
///
/// Both modes print exactly this, which is what makes the dry run trustworthy — it is the
/// same sentence the real run produces. Split out so the format can be tested against literal
/// git output, with no repository to manufacture one.
fn pruned_names(report: &str) -> Vec<String> {
    report
        .lines()
        .filter_map(|l| l.trim().strip_prefix("Removing worktrees/"))
        .map(|s| s.split(':').next().unwrap_or(s).trim().to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> WorktreeOpts {
        WorktreeOpts::default()
    }

    /// Somewhere that holds no repository, so a branch name resolves to `New` — the case the
    /// sentence tests below are about. Removing and pruning do not consult it at all.
    fn nowhere() -> &'static Path {
        Path::new("/Code")
    }

    #[test]
    fn a_forced_removal_says_what_would_be_lost_and_a_plain_one_says_it_would_be_refused() {
        let plain = describe(nowhere(), &Op::Remove("/Code/side".into()), &opts());
        let forced = describe(
            nowhere(),
            &Op::Remove("/Code/side".into()),
            &WorktreeOpts {
                force: true,
                ..opts()
            },
        );
        assert!(
            plain.contains("refused"),
            "the ordinary path leans on git's own refusal, and -n has to say so rather than \
             promising a removal that will not happen: {plain}"
        );
        assert!(
            forced.contains("would be lost"),
            "and the forced one is the only place in this module where work can go, so the \
             preview names that consequence: {forced}"
        );
    }

    #[test]
    fn adding_describes_the_branch_and_the_starting_point_it_was_given() {
        let o = WorktreeOpts {
            branch: Some("feature".into()),
            from: Some("origin/main".into()),
            ..opts()
        };
        assert_eq!(
            describe(nowhere(), &Op::Add("/Code/wt".into()), &o),
            "add a work tree at /Code/wt on a new branch feature starting at origin/main"
        );
        assert_eq!(
            describe(nowhere(), &Op::Add("/Code/wt".into()), &opts()),
            "add a work tree at /Code/wt"
        );
    }

    #[test]
    fn pruning_describes_two_different_things() {
        assert!(describe(nowhere(), &Op::Prune, &opts()).starts_with("list"));
        assert!(
            describe(
                nowhere(),
                &Op::Prune,
                &WorktreeOpts {
                    apply: true,
                    ..opts()
                }
            )
            .starts_with("prune"),
            "report and act are two operations behind one flag, and -n must not blur them"
        );
    }

    #[test]
    fn a_prune_report_yields_the_name_without_the_reason() {
        // Verbatim from git 2.54.
        let names = pruned_names(
            "Removing worktrees/det: gitdir file points to non-existent location\n\
             Removing worktrees/old: gitdir file does not exist\n",
        );
        assert_eq!(names, vec!["det".to_string(), "old".to_string()]);
        assert!(
            pruned_names("").is_empty(),
            "an empty report is nothing to clean up, not a parse failure"
        );
    }

    /// The stream, pinned against real git.
    ///
    /// `worktree prune -v` writes its report to **stderr** and leaves stdout empty. Reading
    /// stdout — which is what every other command in this crate reads, and what
    /// `branches.rs` correctly reads for `remote prune` — makes this report permanently
    /// empty, so the GUI would show "nothing to clean up" over a repository full of stale
    /// registrations. Nothing about that failure looks like a failure, which is why it is
    /// worth a repository to catch.
    #[test]
    fn the_prune_report_is_read_from_the_stream_git_actually_writes_it_to() {
        let Some(fx) = Scratch::new("prune-stream") else {
            return;
        };
        fx.git(&fx.main, &["worktree", "add", "-q", "--detach", "../gone"]);
        std::fs::remove_dir_all(fx.root.join("gone")).unwrap();

        let repo = Repo {
            path: fx.main.display().to_string(),
            rel: "main".into(),
            ..Repo::default()
        };
        let r = prune(&repo, false);

        assert_eq!(
            r.count, 1,
            "one registration is stale and the report has to find it"
        );
        assert_eq!(
            r.status,
            Status::Manual,
            "reported but not applied — the GUI draws manual as needing a decision, which is \
             exactly what a list of things about to be deleted needs"
        );
        fx.wipe();
    }

    /// The two ways the branch decision used to go wrong, pinned against real git.
    ///
    /// Both were invisible from where the decision was made. The interface answered "does this
    /// branch exist?" from `Repo::branches`, which `probe::status` truncates to the 50 most
    /// recently touched refs, and then chose between `-b` and a plain commit-ish. So a branch
    /// outside that window was passed to `-b`, which git refuses — making a work tree on it
    /// unreachable — and `origin/release`, the spelling the branch menu itself shows, matched
    /// nothing in the list and became a *local branch called `origin/release`* tracking
    /// nothing, which git does with exit 0 and only a warning.
    #[test]
    fn an_existing_branch_is_checked_out_and_a_remote_only_one_is_tracked() {
        let Some(fx) = Scratch::new("branch-target") else {
            return;
        };
        let origin = fx.root.join("origin.git").display().to_string();
        fx.git(&fx.main, &["init", "-q", "--bare", origin.as_str()]);
        fx.git(&fx.main, &["remote", "add", "origin", origin.as_str()]);
        fx.git(&fx.main, &["push", "-q", "origin", "main"]);
        // `release` exists only on the remote, exactly as in a fresh clone.
        fx.git(&fx.main, &["branch", "release"]);
        fx.git(&fx.main, &["push", "-q", "origin", "release"]);
        fx.git(&fx.main, &["branch", "-D", "release"]);
        fx.git(&fx.main, &["fetch", "-q", "origin"]);
        // A local branch a capped scan need not have carried.
        fx.git(&fx.main, &["branch", "already-here"]);

        let repo = Repo {
            path: fx.main.display().to_string(),
            rel: "main".into(),
            ..Repo::default()
        };
        let head_of = |dir: &Path| {
            git::command::run(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
                .text()
                .to_string()
        };

        let existing = fx.root.join("wt-existing");
        let r = add(
            &repo,
            &existing.display().to_string(),
            &WorktreeOpts {
                branch: Some("already-here".into()),
                ..opts()
            },
        );
        assert_eq!(
            r.status,
            Status::Added,
            "a branch that already exists must be checked out, not handed to -b: {}",
            r.message
        );
        assert_eq!(head_of(&existing), "already-here");
        assert_eq!(
            r.message,
            format!(
                "Added a work tree at {} on already-here",
                existing.display()
            )
        );

        let tracked = fx.root.join("wt-release");
        let r = add(
            &repo,
            &tracked.display().to_string(),
            &WorktreeOpts {
                branch: Some("origin/release".into()),
                ..opts()
            },
        );
        assert_eq!(r.status, Status::Added, "{}", r.message);
        assert_eq!(
            head_of(&tracked),
            "release",
            "the local branch takes the name without the remote — a branch literally called \
             origin/release is the defect this pins"
        );
        assert_eq!(
            git::command::run(
                &fx.main,
                &["rev-parse", "--abbrev-ref", "release@{upstream}"]
            )
            .text(),
            "origin/release",
            "created with --track, so a later pull or push has an upstream"
        );

        // The bare spelling reaches the same branch, and finds it already local by now.
        let bare = fx.root.join("wt-bare");
        let r = add(
            &repo,
            &bare.display().to_string(),
            &WorktreeOpts {
                branch: Some("nowhere-at-all".into()),
                from: Some("main".into()),
                ..opts()
            },
        );
        assert_eq!(
            r.status,
            Status::Added,
            "a name nothing holds is still created, which is what -b is for: {}",
            r.message
        );
        assert_eq!(head_of(&bare), "nowhere-at-all");

        let clash = add(
            &repo,
            &fx.root.join("wt-clash").display().to_string(),
            &WorktreeOpts {
                branch: Some("already-here".into()),
                from: Some("main".into()),
                ..opts()
            },
        );
        assert_eq!(
            clash.status,
            Status::Failed,
            "a start point for a branch that already exists is a contradiction, and dropping it \
             silently would hide that"
        );
        fx.wipe();
    }

    /// The detached path of `restore`, pinned against real git.
    ///
    /// Given a path and no commit-ish, `git worktree add`'s convenience is to invent a branch
    /// named after the directory and check it out. `--detach` is what stops it, and nothing
    /// about the failure looks like a failure without this test: the restore reports Added,
    /// and what is wrong is a branch on the new machine that never existed on the old one —
    /// or, when the basename collides with a checked-out branch, a refusal where `--detach`
    /// would have succeeded.
    #[test]
    fn a_detached_work_tree_is_restored_detached_not_onto_an_invented_branch() {
        let Some(fx) = Scratch::new("restore-detached") else {
            return;
        };
        let w = Worktree {
            rel: "spike".into(),
            main_rel: "main".into(),
            branch: String::new(),
        };
        let r = restore(&fx.root, &w);
        assert_eq!(
            r.status,
            Status::Added,
            "the restore itself succeeds: {}",
            r.message
        );

        let dest = fx.root.join("spike");
        let head = std::process::Command::new("git")
            .arg("-C")
            .arg(&dest)
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .output()
            .expect("git runs");
        assert_eq!(
            String::from_utf8_lossy(&head.stdout).trim(),
            "HEAD",
            "an empty manifest branch means the tree was detached, and detached is how it \
             comes back — a branch named `spike` here is git's basename convenience, not \
             anything the exporting machine had"
        );

        let branches = std::process::Command::new("git")
            .arg("-C")
            .arg(&fx.main)
            .args(["branch", "--list", "spike"])
            .output()
            .expect("git runs");
        assert_eq!(
            String::from_utf8_lossy(&branches.stdout).trim(),
            "",
            "and no branch was invented along the way"
        );
        fx.wipe();
    }

    /// A repository with one commit, and a worktree or two. Deliberately minimal: the fuller
    /// harness lives in fleet probing, and everything here needs is somewhere git will run.
    struct Scratch {
        root: std::path::PathBuf,
        main: std::path::PathBuf,
    }

    impl Scratch {
        fn new(tag: &str) -> Option<Self> {
            let root =
                std::env::temp_dir().join(format!("gitdash-wt-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).ok()?;
            let main = root.join("main");
            std::fs::create_dir_all(&main).ok()?;
            let fx = Scratch { root, main };
            fx.git(&fx.main, &["init", "-q", "-b", "main"]);
            fx.git(&fx.main, &["config", "user.email", "t@example.com"]);
            fx.git(&fx.main, &["config", "user.name", "t"]);
            std::fs::write(fx.main.join("a.txt"), "a\n").ok()?;
            fx.git(&fx.main, &["add", "--", "a.txt"]);
            fx.git(&fx.main, &["commit", "-qm", "init"]);
            Some(fx)
        }

        fn git(&self, dir: &Path, args: &[&str]) {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .unwrap_or_else(|e| panic!("could not run git {args:?}: {e}"));
            assert!(
                out.status.success(),
                "fixture setup must never fail — git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        fn wipe(&self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
