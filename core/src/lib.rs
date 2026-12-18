//! gitdash — recursively scan and manage git repositories in bulk.
//!
//! The standalone CLI and desktop sidecar share this Rust engine: one command-line contract,
//! one JSON surface, and one safety floor across macOS and Windows. The engine avoids
//! platform-specific shell dependencies and probes repositories in parallel.
//!
//! The ownership trees (their exact allowed edges are documented in ARCHITECTURE.md):
//!
//!   support   zero-dependency pieces: json / pool / lock / log / time / path / notify
//!   git       the only doorway to the git binary
//!   domain    stable repository, manifest, and operation concepts
//!   features      vertical capabilities, each with query / command boundaries
//!   application   typed dispatch, targeting, scheduling and use cases
//!   interfaces    argv parsing and help
//!   contract      external JSON / TypeScript verification
//!
//! See core/ARCHITECTURE.md for the full explanation. `run` does four things only: parse,
//! validate the roots this command needs, take the lock, dispatch. `main.rs` is its only
//! caller.
//!
//! Every module stays private. Other crates see only the named list below: the typed request
//! and its parser, the records the engine writes as JSON, and the folder every GitDash program
//! shares. This is the one place in the
//! engine allowed a `pub use`; anything added to it becomes a contract with code that cannot
//! see the module it came from.

mod application;
mod domain;
mod features;
mod git;
mod interfaces;
mod support;

/// Only with the `ts` or `wire` feature: the seam between this engine and its readers — the
/// JSON we write versus the TypeScript types we export and the serde shapes we derive, plus
/// the tone table we generate.
#[cfg(all(test, any(feature = "ts", feature = "wire")))]
mod contract;

pub use application::request::{Command, DiscardConfirmation, ExpectedState, Invocation};
pub use features::branches::command::cleanup::PruneOpts;
pub use features::changes::command::{CommitOpts, StageOpts};
pub use features::changes::query::diff::Opts as DiffOpts;
pub use features::history::command::{
    HistoryOpts, Op as HistoryOp, ResetMode, Resume as HistoryResume,
};
pub use features::remotes::model::RemoteRefExpectation;
pub use features::stash::command::{Action as StashAction, Opts as StashOpts};
pub use features::worktrees::command::{Op as WorktreeOp, WorktreeOpts};
pub use interfaces::cli::encode::{DirtyTree, Request};
pub use interfaces::cli::parse::parse;

pub use domain::operation::{OpResult, Reason, Status, Tone};
pub use domain::push_access::PushAccess;
pub use git::credentials::folder::shared_folder;
pub use domain::repository::{
    PublishEligibility, RemoteBranchTip, Repo, RepoSkipKind, UnpushedBranch, WorkingTreeChange,
    WorkingTreeChangeCategory, WorkingTreeConflictKind, WorkingTreeSideStatus,
    WorkingTreeStatusEntry,
};
pub use features::changes::discard::contract::{
    DiscardOperation, DiscardOperationResult, DiscardPathAction, DiscardPathKind, DiscardPathPlan,
    DiscardRecoveryDropResult, DiscardRecoveryDropStatus, DiscardRecoveryInventory,
    DiscardRecoveryMode, DiscardRecoverySummary, DiscardStatus, DiscardUndoPathEffect,
};
pub use features::changes::query::diff::{FileDiff, FileDiffStatus, RepoDiff};
pub use features::changes::query::ignore::IgnoreList;
pub use features::history::query::detail::{GraphCommit, RepoDetail};
pub use features::history::query::show::{CommitDetail, CommitFile};
pub use features::remotes::query::RemoteCheck;
pub use features::stash::query::{StashEntry, StashList};
pub use features::worktrees::query::{Worktree, WorktreeList};

use support::{lock, log::Log};

/// Establish once, up front, that git can actually be run.
///
/// Without it, a git that cannot be spawned is only ever reported one repository at a time:
/// every directory the walk nominated comes back as its own unreadable row repeating the same
/// sentence, and a tree that holds no repositories says nothing whatsoever. That is the
/// *default* first run on a Mac with no Xcode Command Line Tools, where /usr/bin/git is only a
/// stub, so it is worth one extra process to say it once, plainly, ahead of everything else.
fn ensure_git_usable() {
    match git::command::preflight() {
        Ok(()) => {}
        Err(git::command::PreflightError::Unusable(reason)) => {
            eprintln!("git is installed but not usable: {reason}");
            #[cfg(target_os = "macos")]
            if reason.contains("xcode-select") || reason.contains("invalid active developer path") {
                eprintln!();
                eprintln!("/usr/bin/git on macOS is a stub until the Command Line Tools are");
                eprintln!("installed. Run:  xcode-select --install");
            }
            std::process::exit(1);
        }
        Err(git::command::PreflightError::Unavailable(error)) => {
            eprintln!("Couldn't run git: {error}");
            #[cfg(target_os = "macos")]
            eprintln!("Install the Xcode Command Line Tools (xcode-select --install), or put git on PATH.");
            #[cfg(not(target_os = "macos"))]
            eprintln!("Make sure git is installed and on PATH.");
            std::process::exit(1);
        }
    }
}

/// Serve one Git credential-helper request and exit, before anything else in `main` runs.
///
/// This deliberately sits in front of parsing, the git preflight and the single-instance
/// lock. The lock is the reason it has to: Git invokes this helper *from inside* an operation
/// that GitDash already holds the lock for, so taking it here would have a fetch wait on its
/// own credential lookup forever. Nothing on this path runs git or touches a repository, so
/// the preflight has nothing to establish either.
///
/// Git reads the answer from stdout, which is why every diagnostic here goes to stderr.
fn serve_credential_request(argv: &[String]) -> bool {
    let Some(operation) = argv
        .iter()
        .position(|arg| arg == "--credential")
        .and_then(|at| argv.get(at + 1))
    else {
        return false;
    };
    let store = git::credentials::store::path();

    // `list` is GitDash's own, not Git's: the desktop host asks which accounts are signed in,
    // and it belongs on this path rather than the normal command surface for the same reason
    // the rest does — it must not wait on the lock a running batch is holding.
    if operation == "list" {
        match git::credentials::store::list(&store) {
            Ok(entries) => {
                for entry in entries {
                    println!("{}\t{}", entry.scope, entry.username);
                }
            }
            Err(reason) => {
                eprintln!("GitDash could not read its credential store: {reason}");
                std::process::exit(1);
            }
        }
        return true;
    }

    // Git sends `erase` after a refused request. The token is kept (see the helper); the run
    // log is the one place a refusal during a background check would otherwise show.
    if operation == "erase" {
        if let Ok(what) = git::credentials::helper::refusal(std::io::stdin().lock()) {
            Log::open().write(&format!(
                "  [credential] {what} — kept: the server refused the saved token"
            ));
        }
        return true;
    }

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if let Err(reason) =
        git::credentials::helper::run(&store, operation, stdin.lock(), stdout.lock())
    {
        // Git never sends these two, so nothing below about a broken helper applies to them,
        // and whoever signed in or out has to learn that it did not happen.
        if operation == "save" || operation == "forget" {
            eprintln!("GitDash could not update its credential store: {reason}");
            std::process::exit(1);
        }
        eprintln!("GitDash could not answer git's credential request: {reason}");
        // Exit 0 regardless. A non-zero helper is a *broken helper* to Git and aborts the
        // operation with a message about the helper; zero with no output is "this helper has
        // nothing", which lets the failure stay a plain authentication failure that the
        // sign-in path can act on.
    }
    true
}

/// The whole `gitdash` process, from argv to exit code.
pub fn run() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if serve_credential_request(&argv) {
        return;
    }
    let mut invocation = match interfaces::cli::parse::parse(&argv) {
        Ok(o) => o,
        Err(e) if e == "--help" => {
            print!("{}", interfaces::cli::help::HELP);
            return;
        }
        Err(e) if e == "--version" => {
            println!("gitdash {}", interfaces::cli::help::VERSION);
            return;
        }
        // Opened first so the directory exists before it is named: revealing a path that
        // is not there yet teaches that the control is broken, and a fresh install has
        // written no log line.
        Err(e) if e == "--log-dir" => {
            let _ = support::log::Log::open();
            println!("{}", support::path::log_dir().display());
            return;
        }
        Err(e) => {
            eprintln!("{e}");
            eprintln!("Run `gitdash --help` for usage.");
            std::process::exit(2);
        }
    };

    // Before anything runs git, and after parsing so the flag has been seen. Diagnostic
    // only — nothing below this line behaves differently because tracing is on.
    git::command::set_trace(invocation.trace_git);

    ensure_git_usable();

    let needs_scan = invocation.needs_scan_root();
    if needs_scan {
        // Opened, not merely stat'd. A directory macOS is withholding still answers is_dir
        // perfectly well, and the walk would then find nothing in it and report an empty
        // tree — the denial has to be caught at the one place it can still be explained.
        // Each root is judged on its own. One unreadable root — an unmounted volume, a
        // folder since deleted — is reported and dropped, and the rest are scanned; with
        // several configured, letting one of them take the whole run down would be the
        // wrong trade. It is only fatal when **none** is left, because then there is
        // nothing to scan and a silent empty listing would read as "no repositories".
        let mut readable = Vec::with_capacity(invocation.roots.len());
        let mut denied = false;
        for (index, root) in invocation.roots.iter().enumerate() {
            match std::fs::read_dir(root) {
                Ok(_) => {
                    readable.push(root.clone());
                    continue;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    eprintln!("Root directory does not exist: {}", root.display());
                }
                Err(e) => {
                    eprintln!("Cannot read {}: {e}", root.display());
                    denied |= e.kind() == std::io::ErrorKind::PermissionDenied;
                }
            }
            invocation.unavailable_roots.push(index);
        }
        #[cfg(target_os = "macos")]
        if denied {
            eprintln!();
            eprintln!("macOS withholds Desktop, Documents, Downloads, iCloud Drive and");
            eprintln!("removable volumes until an application is allowed to read them.");
            eprintln!("Grant it under System Settings > Privacy & Security > Files and");
            eprintln!("Folders, or give Full Disk Access for external and network volumes.");
        }
        #[cfg(not(target_os = "macos"))]
        let _ = denied;
        if readable.is_empty() {
            std::process::exit(1);
        }
        invocation.roots = readable;
    }
    // git's --show-toplevel yields the physical path with symlinks resolved, and the root
    // needs the same treatment, or the prefixes will not line up when relative paths are
    // computed. simplify strips the \\?\ prefix that Windows canonicalize throws in — keep
    // it and nothing will ever match the C:/… git prints.
    //
    // Deduplicated afterwards, because two roots spelled differently can be the same
    // directory once symlinks are resolved, and walking it twice would be pure waste.
    // (Overlapping-but-distinct roots need no such care: fleet scanning collapses candidates
    // by their toplevel, so a repository under both is still one row.)
    let mut seen = std::collections::HashSet::new();
    invocation.roots = invocation
        .roots
        .iter()
        .map(|r| {
            r.canonicalize()
                .map(support::path::simplify)
                .unwrap_or_else(|_| r.clone())
        })
        .filter(|r| seen.insert(r.clone()))
        .collect();

    let log = Log::open();

    // The lock has to be released **before** process::exit: exit neither unwinds the stack
    // nor runs destructors, so a lock relying on "Drop happens on the way out" would never
    // be cleaned up even once, every run would leave a stale directory behind, and the next
    // instance could only get in via the stale-takeover detour (on Windows it would simply
    // be misjudged as a live instance). So the whole lock-holding stretch is wrapped in a
    // block, making Drop run deterministically at the end of it and before exit.
    let code = {
        // Exit 0 when the lock cannot be taken: this is usually a scheduled background job
        // colliding with a manual run, which is not an error. See
        // application::request::Invocation::requires_network_round_lock for
        // the scope of the lock.
        let _guard = if invocation.requires_network_round_lock() {
            match lock::acquire() {
                Ok(l) => Some(l),
                Err(e) => {
                    eprintln!("{e}, quitting.");
                    std::process::exit(0);
                }
            }
        } else {
            None
        };

        application::dispatch(&invocation, &log)
    };
    std::process::exit(code);
}
