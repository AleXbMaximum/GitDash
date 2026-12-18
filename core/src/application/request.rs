//! The application request: a complete, typed description of one invocation.
//!
//! Existing flag spellings are part of the desktop-to-engine protocol. New capabilities use
//! new flags; renaming or removing a spelling requires a coordinated caller migration.
//!
//! Dependency direction: feature request models + domain facts + support path parsing.

use crate::domain::push_access::PushAccess;
use crate::features::branches::command::cleanup::PruneOpts;
use crate::features::changes::{
    command::{CommitOpts, StageOpts},
    discard::contract::DiscardRecoveryMode,
    query::diff::Opts as DiffOpts,
};
use crate::features::remotes::model::RemoteRefExpectation;
use crate::features::{history, stash, worktrees};
use crate::support::path;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// The default: scan → list → confirm → update. Carries the exact per-repository
    /// identities for a read-first remote plan.
    Interactive(Vec<ExpectedState>),
    /// Exact per-repository identities for a read-first remote plan.
    Pull(Vec<ExpectedState>),
    /// Exact per-repository identities for a read-first remote plan.
    Push(Vec<ExpectedState>),
    /// Exact per-repository identities for a read-first remote plan.
    Sync(Vec<ExpectedState>),
    Fetch,
    Checkout {
        branch: String,
    },
    /// Re-gather state and print Repo[] only, changing nothing
    Probe,
    /// Ask the remotes whether they hold anything new, without fetching it. Reaches the
    /// network but writes nothing — see features::remotes::query
    RemoteCheck,
    /// Report what each repository's own ignore rules exclude, for the file watcher to
    /// respect instead of guessing by directory name — see features::changes::query::ignore
    IgnorePaths,
    /// Print repository paths by name, for the shell's cd
    Path {
        pattern: String,
    },
    /// Write a manifest restorable elsewhere — the whole tree, or the `--repo`s named
    Export {
        out: Option<PathBuf>,
    },
    /// Clone back the repositories a manifest lists but that are missing
    Restore {
        manifest: PathBuf,
    },
    /// Run the same git command inside every target repository. Not one of the safety
    /// rules applies here
    Exec {
        args: Vec<String>,
    },
    Detail {
        path: String,
        graph_limit: usize,
    },
    Diff {
        path: String,
        options: DiffOpts,
    },
    /// One commit in full — metadata and per-file churn (with --show-sha)
    Show {
        path: String,
        sha: String,
    },
    /// An explicit history operation against exactly one --repo
    History {
        operation: history::command::Op,
        options: history::command::HistoryOpts,
    },
    /// Every work tree of one repository, wherever on disk they are
    Worktrees {
        path: String,
    },
    /// An explicit work-tree operation against exactly one --repo
    Worktree {
        operation: worktrees::command::Op,
        options: worktrees::command::WorktreeOpts,
    },
    Commit {
        message: String,
        stage: StageOpts,
        how: CommitOpts,
    },
    /// Touch the index only, without committing. This is what `--stage` / `--unstage`
    /// mean when `--commit` is absent
    Stage {
        options: StageOpts,
    },
    /// Discard only the working-tree side of exact literal paths. Without a confirmation token
    /// this is a mode-neutral read-only plan; confirmation selects whether recovery is created.
    Discard {
        paths: Vec<String>,
        confirmation: Option<DiscardConfirmation>,
    },
    /// Restore one GitDash-owned discard recovery, under the same plan/confirm contract.
    UndoDiscard {
        recovery_id: String,
        confirmation_token: Option<String>,
    },
    /// List durable discard recoveries for this exact linked worktree.
    ListDiscardRecoveries,
    /// Remove one reviewed recovery ref with an expected-old OID compare-and-delete.
    DropDiscardRecovery {
        recovery_id: String,
        expected_recovery_oid: String,
    },
    Stash {
        options: stash::command::Opts,
    },
    /// Publish one exact local branch OID under an expected-old remote lease, then set its
    /// upstream only after the server result is verified. Exactly one --repo.
    PublishBranch {
        name: String,
        /// Which remote; None means the repository's only remote, and several remotes
        /// without a choice is a refusal rather than a guess.
        remote: Option<String>,
        expected_local_oid: String,
        expected_remote: RemoteRefExpectation,
    },
    /// Publish the checked-out branch of a committed, as-yet-unpublished repository to a
    /// newly created remote. Every movable identity and the destination URL are explicit so
    /// the engine can stop if either side changed after confirmation.
    PublishProject {
        branch: String,
        remote: String,
        remote_url: String,
        expected_head: String,
    },
    /// Delete one exact remote branch OID under an expected-old lease, named in the tracking
    /// spelling the interface shows (`origin/feature`). Exactly one --repo.
    DeleteRemoteBranch {
        name: String,
        expected_remote_oid: String,
    },
    /// Record a `safe.directory` exception so Git will open one repository that belongs to
    /// another user. Exactly one --repo, and the only command here that writes to the user's
    /// global Git configuration rather than into a repository.
    Trust,
    /// Fetch from every configured remote of one repository, one pinned fetch each.
    /// Exactly one --repo; the batch `--fetch-only` still reaches the upstream alone.
    FetchAllRemotes,
    /// Clone one repository into the primary root. The only other operation besides
    /// `--restore` that creates a repository, and like it, an existing destination is left
    /// alone rather than overwritten.
    Clone {
        url: String,
        /// Where under the root, relative. Empty means the name the URL ends with.
        into: String,
    },
    /// Record by hand whether these repositories may be pushed to, in each one's config.
    /// Unknown means "clear it and let a fetch settle it again".
    PushAccess(PushAccess),
    Prune {
        options: PruneOpts,
    },
    Report {
        all: bool,
        with_diff: bool,
        out: Option<PathBuf>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscardConfirmation {
    pub token: String,
    pub recovery_mode: DiscardRecoveryMode,
}

/// One raw `--expected-state` tuple. `path` keeps the command-line spelling until the app
/// binds it to the repository resolved from the matching `--repo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedState {
    pub path: String,
    pub branch: String,
    pub upstream: String,
    pub remote: String,
    pub remote_ref: String,
    pub head: String,
    pub target: String,
}

pub struct Invocation {
    /// Every directory to scan. Repeatable on the command line, and the interface always
    /// passes all of them — a repository found under two overlapping roots is still one
    /// repository, and fleet scanning collapses it.
    pub roots: Vec<PathBuf>,
    pub scan_report: bool,
    pub unavailable_roots: Vec<usize>,
    pub max_depth: usize,
    pub timeout: u64,
    pub jobs: usize,
    pub net_jobs: usize,
    pub dry_run: bool,
    pub assume_yes: bool,
    pub pull_dirty: bool,
    pub auto_stash: bool,
    pub fetch_before_pull: bool,
    pub push_read_only: bool,
    pub push_access_probe: bool,
    pub notify: bool,
    pub quiet: bool,
    pub json: bool,
    pub repos: Vec<String>,
    /// Write every git invocation to stderr as it finishes (`--trace-git`). A diagnostic,
    /// never behaviour: nothing decides differently because it is on.
    pub trace_git: bool,
    pub command: Command,
    pub with_cleanup: bool,
}

impl Default for Invocation {
    fn default() -> Self {
        // Set to an empty string (a slip such as GITDASH_ROOT=) counts as unset and falls
        // back to the default — the same meaning as the bash version's ${VAR:-default}
        // GITDASH_ROOT stays singular: it is a fallback for when no --root is given at
        // all, and a list in an environment variable would need a separator convention that
        // paths themselves are allowed to contain.
        let root = std::env::var("GITDASH_ROOT")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| path::expand_tilde(&s))
            .unwrap_or_else(|| path::home().join("Code"));
        Invocation {
            roots: vec![root],
            scan_report: false,
            unavailable_roots: Vec::new(),
            max_depth: env_num("GITDASH_MAX_DEPTH", 6),
            timeout: env_num("GITDASH_TIMEOUT", 120) as u64,
            jobs: 0,
            net_jobs: 0,
            dry_run: false,
            assume_yes: false,
            pull_dirty: false,
            auto_stash: false,
            fetch_before_pull: false,
            push_read_only: false,
            // On by default, unlike the other two above it: those change what happens to
            // your files, whereas this only settles a question that a batch push is going
            // to run into anyway — and settling it during a fetch costs one round trip
            // once per clone, against a failed push every single round for as long as
            // nobody notices.
            push_access_probe: true,
            notify: false,
            quiet: false,
            json: false,
            repos: Vec::new(),
            trace_git: false,
            command: Command::Interactive(Vec::new()),
            with_cleanup: false,
        }
    }
}

impl Invocation {
    /// The one root a *destination* is built under.
    ///
    /// A manifest describes one tree rather than a set of them, and this is that tree —
    /// none of it a display choice. The header names it, `--export` measures every `rel`
    /// against it (a repository titled against another root is left out rather than written
    /// down as living somewhere it does not; see the fleet export use case), and
    /// `--restore` clones into it. With several roots configured the first wins — the one
    /// the interface lists first, and the one a bare `--root` gives. Everything that merely
    /// reads uses `roots` in full.
    ///
    /// Indexing rather than defaulting: `roots` cannot be empty. `Default` seeds it and the
    /// parser clears-then-pushes, so no argv empties it, and quietly falling back to some
    /// other directory would be worse than the panic that a broken invariant deserves.
    pub fn primary(&self) -> &Path {
        &self.roots[0]
    }

    /// The roots as one string, for a line a person reads.
    pub fn roots_display(&self) -> String {
        self.roots
            .iter()
            .map(|r| r.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Whether to take the single-instance lock.
    ///
    /// What the lock protects is **batches of network operations**: two full fetch rounds
    /// colliding open dozens of connections to the same set of remotes at once, and the
    /// ahead/behind each computes fight the other. It does not protect "writes in general"
    /// — what actually stops concurrent edits from corrupting one repository is git's own
    /// index.lock, which is far more reliable than this coarse lock.
    ///
    /// So local, instantaneous operations (commit / stash / checkout) do not take it.
    /// Otherwise, during the minutes a scheduled background fetch takes to complete a
    /// round, a commit by the user or an agent would be silently refused — when the two do
    /// not conflict at all. This was one of the bash version's two flaws (the other being
    /// that --detail took the lock too).
    pub fn requires_network_round_lock(&self) -> bool {
        if let Command::Prune { options } = &self.command {
            return options.remote;
        }
        if self.dry_run {
            return false;
        }
        match &self.command {
            Command::Detail { .. }
            | Command::Diff { .. }
            | Command::Show { .. }
            | Command::Report { .. } => false,
            Command::Probe | Command::Path { .. } | Command::Export { .. } => false,
            // One `git worktree list` in one repository, and it writes nothing
            Command::Worktrees { .. } => false,

            // --remote-check reaches the network, so this arm is a judgement rather than an
            // obvious classification. It stays out of the lock because of what the lock is
            // for: guarding rounds of transfer heavy enough that two of them at once punish
            // the remote. ls-remote is one ref listing per repository with no object
            // transfer, and it is built to run on a short schedule in the background — put
            // it behind the lock and a background check would start blocking the pull the
            // user just clicked, which is the precise failure the lock's own design notes
            // warn about. It writes nothing, so nothing it does can collide with anything.
            Command::RemoteCheck => false,
            // Local, read-only, and one `git status` per repository
            Command::IgnorePaths => false,

            // Restore is a network operation and it creates new directories — two rounds
            // colliding open dozens of connections to the same set of remotes, exactly what
            // this lock is here to block
            Command::Restore { .. } => true,
            // One ref update on the remote each — network writes, so they take the lock
            // the same way `--prune-branches` with its remote half does. The lock does not
            // queue: a live holder makes this run exit having done nothing, which the
            // interface surfaces as a failed receipt carrying the lock's own reason.
            Command::PublishBranch { .. }
            | Command::PublishProject { .. }
            | Command::DeleteRemoteBranch { .. }
            | Command::FetchAllRemotes
            // Clone downloads a whole repository, so it belongs behind the same lock a
            // restore round takes
            | Command::Clone { .. } => true,
            // What was handed in may be fetch --all, so treat it as a network operation
            Command::Exec { .. } => true,
            // History operations are local too: one repository, no network, and git's own
            // index.lock is what guards the repository itself
            Command::Stash { .. }
            | Command::Commit { .. }
            | Command::Checkout { .. }
            | Command::Stage { .. }
            | Command::Discard { .. }
            | Command::UndoDiscard { .. }
            | Command::ListDiscardRecoveries
            | Command::DropDiscardRecovery { .. }
            // One line into the global config and one rev-parse to see whether it worked.
            // No network, and no repository state to collide over — the repository is the
            // thing Git is refusing to touch.
            | Command::Trust
            | Command::PushAccess(_) => false,
            Command::History { .. } => false,
            // Work-tree operations are local too: one repository, no network. Adding one does
            // copy a checkout onto disk, which is slow — but slow is not what this lock is
            // about, and taking it would let a scheduled fetch round block the user for
            // minutes over an operation it cannot collide with.
            Command::Worktree { .. } => false,
            // pull / push / sync / fetch: only act when --repo was given;
            // a bare --json is a listing, a pure read
            Command::Interactive(_)
            | Command::Pull(_)
            | Command::Push(_)
            | Command::Sync(_)
            | Command::Fetch => !self.repos.is_empty() || !self.json,
            // Handled before dry-run because even report mode reaches the remote.
            Command::Prune { .. } => unreachable!("prune lock policy handled above"),
        }
    }

    /// Whether this invocation must validate and walk its roots before dispatch.
    ///
    /// One exhaustive match with no wildcard arm, so a new command has to answer the scan-root
    /// question explicitly rather than inheriting an answer from whichever group it lands
    /// nearest. Named targets always win: with `--repo` given there is nothing to walk.
    pub fn needs_scan_root(&self) -> bool {
        if !self.repos.is_empty() {
            return false;
        }
        match &self.command {
            // An expected-state tuple names the exact `--repo` spelling that carried it, so a
            // guarded plan with no target is an error that must reach binding to be reported.
            // Scanning instead would answer a question the user did not ask.
            Command::Interactive(plan)
            | Command::Pull(plan)
            | Command::Push(plan)
            | Command::Sync(plan) => plan.is_empty(),
            // Single-read actions carry their repository as the action value.
            Command::Detail { .. }
            | Command::Diff { .. }
            | Command::Show { .. }
            | Command::Worktrees { .. } => false,
            Command::Fetch
            | Command::Checkout { .. }
            | Command::Probe
            | Command::RemoteCheck
            | Command::IgnorePaths
            | Command::Path { .. }
            | Command::Export { .. }
            | Command::Restore { .. }
            | Command::Exec { .. }
            | Command::History { .. }
            | Command::Worktree { .. }
            | Command::Commit { .. }
            | Command::Stage { .. }
            | Command::Discard { .. }
            | Command::UndoDiscard { .. }
            | Command::ListDiscardRecoveries
            | Command::DropDiscardRecovery { .. }
            | Command::Stash { .. }
            | Command::PublishBranch { .. }
            | Command::PublishProject { .. }
            | Command::DeleteRemoteBranch { .. }
            | Command::FetchAllRemotes
            // Clone has no repository to resolve; it needs the root it clones into
            | Command::Clone { .. }
            | Command::PushAccess(_)
            // Grouped with the other exactly-one-repo commands, and reached for the same
            // reason they are not: the parser refuses it without a --repo, so the early
            // return above is the arm that actually answers.
            | Command::Trust
            | Command::Prune { .. }
            | Command::Report { .. } => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direct(command: Command) -> Invocation {
        Invocation {
            command,
            repos: Vec::new(),
            ..Invocation::default()
        }
    }

    #[test]
    fn single_read_paths_do_not_depend_on_a_scan_root() {
        for action in [
            Command::Detail {
                path: "/repo".to_string(),
                graph_limit: 100,
            },
            Command::Diff {
                path: "/repo".to_string(),
                options: Default::default(),
            },
            Command::Show {
                path: "/repo".to_string(),
                sha: "HEAD".to_string(),
            },
            Command::Worktrees {
                path: "/repo".to_string(),
            },
        ] {
            assert!(!direct(action).needs_scan_root());
        }
        assert!(direct(Command::Probe).needs_scan_root());

        let guarded = direct(Command::Pull(vec![ExpectedState {
            path: "/repo".to_string(),
            branch: "main".to_string(),
            upstream: "refs/remotes/origin/main".to_string(),
            remote: "origin".to_string(),
            remote_ref: "refs/heads/main".to_string(),
            head: "1111111111111111111111111111111111111111".to_string(),
            target: "2222222222222222222222222222222222222222".to_string(),
        }]));
        assert!(
            !guarded.needs_scan_root(),
            "a guard with no --repo must reach binding to report that error, not start a scan"
        );
    }

    #[test]
    fn a_named_repository_never_needs_a_scan_root() {
        let mut opts = direct(Command::Probe);
        opts.repos = vec!["/repo".to_string()];
        assert!(!opts.needs_scan_root());
    }
}

pub(crate) fn env_num(key: &str, fallback: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(fallback)
}
