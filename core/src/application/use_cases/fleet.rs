//! Fleet-page use cases over the tree or the named repositories: listing, refresh,
//! monitoring, location, and manifest export.
//!
//! Everything that takes `--repo` answers "which repositories am I acting on" through
//! `targets::selected`, so the answer is written once. `list` is the exception that proves it:
//! it is the whole-tree listing and takes no narrowing, which is why `probe` — the same shape
//! with a narrowing — hands off to it when there is none.

use std::path::Path;

use crate::application::request::Invocation;
use crate::application::targeting as targets;
use crate::domain::repository::Repo;
use crate::features::branches::query as branch_cleanup;
use crate::features::changes::query::ignore;
use crate::features::fleet::{locate as fleet_locate, probe as fleet_probe};
use crate::features::manifest::model::{entries, tsv as manifest_format};
use crate::features::remotes::query as remote_check_query;
use crate::support::{json, pool};

pub(crate) fn scan(opts: &Invocation) -> Vec<Repo> {
    let found = fleet_probe::scan(&opts.roots, opts.max_depth, opts.jobs);
    with_cleanup(found.repos, opts.with_cleanup, opts.jobs)
}

fn with_cleanup(repos: Vec<Repo>, enabled: bool, jobs: usize) -> Vec<Repo> {
    if !enabled {
        return repos;
    }
    pool::map(&repos, jobs, |repo| {
        let mut repo = repo.clone();
        if repo.supports_branch_cleanup() {
            let path = Path::new(&repo.path);
            let target = branch_cleanup::default_branch(path);
            repo.merged_branches =
                branch_cleanup::mergeable_count(path, &repo.branch, &target) as i64;
        }
        repo
    })
}

pub fn list(opts: &Invocation) -> i32 {
    let found = fleet_probe::scan(&opts.roots, opts.max_depth, opts.jobs);
    let repos = with_cleanup(found.repos, opts.with_cleanup, opts.jobs);
    let items: Vec<String> = repos.iter().map(|r| r.to_json()).collect();
    let array = json::raw_array(&items);
    if opts.scan_report {
        // Positions refer to the original --root arguments, before canonicalizing
        // aliases or dropping inaccessible roots. An empty directory is a success.
        let failed: Vec<_> = opts
            .unavailable_roots
            .iter()
            .map(usize::to_string)
            .collect();
        println!(
            "{}",
            json::Obj::new()
                .raw("repositories", &array)
                .raw("unavailable", &json::raw_array(&failed))
                .done()
        );
    } else {
        println!("{array}");
    }
    // stderr, in the idiom --export already uses for what it left out and why. stdout is
    // the documented agent contract — a bare array — so wrapping it in an object to carry
    // one number would break every consumer to report an absence.
    if found.deeper > 0 {
        eprintln!(
            "Did not look inside {} folder(s) deeper than --max-depth {}. Add one directly as a folder to include it.",
            found.deeper, opts.max_depth
        );
    }
    // A repository Git refused is in the array above as a row of its own, carrying its reason;
    // a folder the walk could not open has no row to be, because nothing inside it was ever
    // reached. That asymmetry is why only this one is announced here.
    for (dir, reason) in found.unreadable_dirs.iter().take(UNREADABLE_DIRS_NAMED) {
        eprintln!("Could not look inside {}: {reason}", dir.display());
    }
    if let Some(rest) = found
        .unreadable_dirs
        .len()
        .checked_sub(UNREADABLE_DIRS_NAMED)
        .filter(|rest| *rest > 0)
    {
        eprintln!("…and {rest} more folder(s) that could not be read");
    }
    0
}

/// How many unreadable folders are named before the rest become a count.
///
/// Pointing a root at a home directory or a volume can reach dozens at once, and a wall of
/// them would push the one line that matters — a repository's own failure — out of the pane
/// that shows the first. Enough to act on, and the total still gets said.
const UNREADABLE_DIRS_NAMED: usize = 5;

/// `--probe`: re-read the state of the named repositories only, in exactly the same shape
/// as `--json`.
///
/// It exists because `--repo` had only ever meant "write" — `--repo X --json` **pulls** X,
/// and there was no way to say "just look at these few again". Filesystem watching wants
/// precisely the latter, a handful of repositories at a time and possibly several times a
/// minute, which cannot mean walking the whole tree on each one.
///
/// Without --repo it degrades to list, sparing the caller a branch.
pub fn probe(opts: &Invocation) -> i32 {
    if opts.repos.is_empty() {
        return list(opts);
    }
    // A path that is no longer a repository (deleted, moved away) is skipped entirely. The
    // caller merges these results by path, so the omitted entry keeps the shape it had at
    // the last scan until a full rescan clears it — better than injecting a half-broken
    // record.
    let repos = targets::selected_repos(opts);
    let items: Vec<String> = with_cleanup(repos, opts.with_cleanup, opts.jobs)
        .iter()
        .map(Repo::to_json)
        .collect();
    println!("{}", json::raw_array(&items));
    0
}

/// `--remote-check`: ask each remote whether it holds anything this clone does not, without
/// fetching any of it.
///
/// It is what a background check should run. `--fetch-only` answers the same question but
/// pays for it twice over: it downloads objects, and it rewrites refs inside `.git`, which
/// on a watched tree is itself a change the watcher then has to deal with. This writes
/// nothing and downloads nothing — see `features::remotes::query` for how, and for what it gives up
/// (the count; this says yes or no).
///
/// Without --repo it checks the whole tree, matching how the other read paths behave.
pub fn remote_check(opts: &Invocation) -> i32 {
    // A path that is no longer a repository is left out rather than reported as a failed
    // check, which would read as a network problem
    let repos = targets::selected_repos(opts);
    let items: Vec<String> = remote_check_query::check(&repos, opts.net_jobs, opts.timeout)
        .iter()
        .map(|c| c.to_json())
        .collect();
    println!("{}", json::raw_array(&items));
    0
}

/// `--ignore-paths`: what each repository's own ignore rules exclude, so that the file
/// watcher can respect them instead of guessing by directory name.
///
/// See `features::changes::query::ignore` for why guessing was a bug rather than an approximation, and why
/// this is a command of its own rather than a flag on `--probe`.
pub fn ignore_paths(opts: &Invocation) -> i32 {
    let repos = targets::selected_repos(opts);
    println!(
        "{}",
        ignore::to_json_array(&ignore::list(&repos, opts.jobs))
    );
    0
}

/// `--path <pattern>`: the matching repository paths, one per line, closest match first.
///
/// On no match it exits 1 and **prints nothing at all to stdout** — in usage like
/// `cd "$(gitdash --path typo)"`, one stray line means cd'ing somewhere wrong.
///
/// It ranks whatever `--repo` names, like every other read path, rather than the whole tree.
/// The shell function this exists for passes no `--repo` at all, so that costs it nothing —
/// but ranking a set somebody handed you is the only reading of the flag that agrees with
/// what it means everywhere else.
pub fn locate(opts: &Invocation, pattern: &str) -> i32 {
    let repos = targets::selected_repos(opts);
    let hits = fleet_locate::locate(&repos, pattern);
    if hits.is_empty() {
        eprintln!(
            "No repository matches {pattern:?} under {}",
            opts.roots_display()
        );
        return 1;
    }
    for r in hits {
        println!("{}", r.path);
    }
    0
}

/// `--export`: write a manifest that can be restored on another machine.
///
/// With `--repo` it exports exactly those repositories and walks nothing, the same shape as
/// every other read path here. That is a fix rather than a feature: the flag already parsed,
/// and export accepted it and then scanned the whole tree anyway, contradicting the documented
/// guarantee that a targeted repository skips the tree scan. It is what lets the interface
/// export the workspace being looked at.
///
/// A path that is no longer a repository is named on stderr and makes the exit code 1, rather
/// than vanishing as it does in `probe`. It cannot go into the manifest — there is no url to
/// write — but a repository quietly missing from one is otherwise only discovered on the
/// machine that was supposed to receive it.
///
/// The result is sorted by `rel` whichever way the repositories were found. A scan is sorted
/// already, and `--repo` arrives in whatever order the caller assembled its argv; without
/// this, re-exporting the same set would diff as a whole-file rewrite.
pub fn export(opts: &Invocation, out: Option<&Path>) -> i32 {
    let (repos, missing) = targets::selected(opts);
    let (found, skipped) = entries::from_repos(&repos, opts.primary());

    let text = manifest_format::render(&found, &opts.primary().display().to_string());
    // Mention the omissions on stderr. The manifest itself is meant to be read by machines
    // and should not have explanatory lines mixed in; but "only 39 of 42 repositories were
    // exported" is something a person has to be told
    if skipped.unreadable > 0 {
        eprintln!(
            "Skipped {} repository(ies) Git would not open — nothing about them could be read, so there is no address to write down",
            skipped.unreadable
        );
    }
    if skipped.no_remote > 0 {
        eprintln!(
            "Skipped {} repository(ies) with no remote",
            skipped.no_remote
        );
    }
    if skipped.orphan_worktree > 0 {
        eprintln!(
            "Skipped {} linked worktree(s) whose repository is not in this manifest — a work tree is restored into its repository, and there is nothing here to restore these into",
            skipped.orphan_worktree
        );
    }
    if skipped.outside > 0 {
        eprintln!(
            "Skipped {} repository(ies) outside every --root — a manifest records where to put a clone relative to the root, and these have no such place",
            skipped.outside
        );
    }
    if skipped.other_root > 0 {
        eprintln!(
            "Skipped {} repository(ies) belonging to another --root — a manifest describes one tree, and this one is {}; export the other roots one at a time to get a manifest each",
            skipped.other_root,
            opts.primary().display()
        );
    }
    if !skipped.unwritable.is_empty() {
        eprintln!(
            "Skipped {} repository(ies) a manifest line cannot hold — restore would misread these lines, so rename the folder (or fix the address) to include it:",
            skipped.unwritable.len()
        );
        for (rel, reason) in &skipped.unwritable {
            eprintln!("  {rel:?}: {reason}");
        }
    }
    for p in &missing {
        eprintln!("Not a git repository, so nothing to export: {p}");
    }

    match out {
        Some(path) => match std::fs::write(path, &text) {
            Ok(_) => {
                eprintln!(
                    "Wrote {} ({} repositories)",
                    path.display(),
                    found.repos.len()
                );
                i32::from(!missing.is_empty())
            }
            Err(e) => {
                eprintln!("Couldn't write {}: {e}", path.display());
                1
            }
        },
        None => {
            print!("{text}");
            i32::from(!missing.is_empty())
        }
    }
}
