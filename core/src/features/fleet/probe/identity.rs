//! Resolve repository and worktree identity before state gathering.

use crate::git;
use crate::support::path;
use std::fs;
use std::path::{Path, PathBuf};

/// "What kind of repository is this", answered by a single rev-parse.
///
/// Both facts can only be told from the shape of .git, and `status` cannot see either: a
/// submodule belongs to its parent repository, and a linked worktree makes the same remote
/// appear twice in the listing.
///
/// The two directories are kept rather than compared and discarded, because they are also the
/// address of every **other** work tree of this repository: `family` reads the worktree
/// administration straight out of `common_dir`, which is what spares a scan a second git
/// process per repository.
#[derive(Clone, Default)]
pub struct Identity {
    pub submodule: bool,
    pub worktree: bool,
    /// This tree's own administrative directory: `.git` in the main work tree,
    /// `<main>/.git/worktrees/<name>` in a linked one.
    pub git_dir: PathBuf,
    /// The `.git` every work tree of this repository shares.
    pub common_dir: PathBuf,
}

/// Git's refusal to open a directory, in the two parts a caller needs.
///
/// One shape rather than a bare string because a refusal is not only a sentence to display:
/// dubious ownership is the one kind the person can lift from inside GitDash, and telling it
/// apart takes Git's own words. Everything else — a broken gitdir pointer, a permission wall —
/// carries `safe_directory: None`, and the interface offers no remedy it cannot deliver.
pub(super) struct Refusal {
    /// What the row says, already reduced to Git's most useful line.
    pub(super) reason: String,
    /// The `safe.directory` value that would clear it, in Git's spelling. See
    /// `git::output::dubious_ownership` for why the spelling is Git's and not ours.
    pub(super) safe_directory: Option<String>,
}

/// Resolve a candidate directory into (repository root, identity), or say why Git would not.
///
/// The reason travels instead of being discarded, because the callers cannot read a refusal
/// the same way. A directory the tree walk nominated holds a `.git`, so "no" there is never
/// "there is no repository here" — it is dubious ownership on a checkout copied from another
/// machine, a permission wall, a broken gitdir pointer — and the reason is the only account
/// such a repository will ever get. A path handed in on `--repo` may simply have been deleted,
/// which is not a failure to report. Answering `Option` gave both callers the same silence, and
/// the tree scan spent it dropping the row.
///
/// Four rev-parse flags are folded into one call, and the output order is fixed:
/// toplevel / git-dir / git-common-dir / superproject. **The variable one must come
/// last** — `--show-superproject-working-tree` prints no line at all when this is not a
/// submodule, so putting it in the middle would shift the index of every line after it.
pub(super) fn identify(dir: &Path) -> Result<(PathBuf, Identity), Refusal> {
    let out = git::command::run(
        dir,
        &[
            "rev-parse",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
            "--show-superproject-working-tree",
        ],
    );
    if !out.ok() {
        // code -1 is `Out::spawn_failed` — git could not be started at all, which is not the
        // same answer as "this directory is not a repository" (git's 128). Conflating them
        // makes a broken git look like an empty tree, so say it out loud on stderr too: a git
        // that stopped working is one fact about the whole run, not one per row. main's
        // preflight normally catches this first; this is the backstop for a mid-scan break.
        if out.code == -1 {
            eprintln!("{}: {}", dir.display(), out.stderr.trim());
        }
        // Git can fail with nothing to say, and an empty parenthesis in the row would read as
        // a defect in GitDash rather than as Git's answer.
        let reason = out.err_reason();
        return Err(Refusal {
            reason: match reason.trim().is_empty() {
                true => format!("git exited {}", out.code),
                false => reason,
            },
            // The raw stderr, not `err_reason`: that one keeps a single line and cuts it at
            // 120 characters, and a deep path would be truncated into a config value that
            // matches nothing.
            safe_directory: git::output::dubious_ownership(&out.stderr).map(str::to_string),
        });
    }
    let mut lines = out.lines();
    let top = lines
        .next()
        .ok_or_else(|| Refusal {
            reason: "rev-parse printed no toplevel".to_string(),
            safe_directory: None,
        })?
        .to_string();
    let git_dir = anchor(dir, lines.next().unwrap_or_default());
    let common_dir = anchor(dir, lines.next().unwrap_or_default());
    Ok((
        PathBuf::from(top),
        Identity {
            submodule: lines.next().is_some(),
            // In the main work tree both are ".git"; a linked worktree's git-dir points at
            // the main repository's .git/worktrees/<name>, and common-dir is the shared .git
            worktree: !same_dir(&git_dir, &common_dir),
            git_dir,
            common_dir,
        },
    ))
}

/// Whether two of rev-parse's directory answers name one directory, whatever their spellings.
///
/// The two spellings have different origins, which is exactly when a string comparison lies:
/// asked from a subdirectory, git answers `--git-dir` absolutely — with every symlink
/// resolved, so `/var/folders/…` comes back as `/private/var/folders/…` — while
/// `--git-common-dir` arrives as `../../.git` and is joined onto the caller's own unresolved
/// spelling. `anchor` cancels the `..`; only the filesystem can cancel the symlinks. Get this
/// wrong and every probe below a toplevel calls the main checkout a linked worktree of
/// itself, at which point `--export` drops the repository from the manifest.
///
/// The lexical short-circuit is the common case — in the main work tree both answers are
/// `.git`, anchored identically — so the two extra syscalls are paid only where the answers
/// genuinely differ: real linked worktrees, and the mixed-spelling shapes above. Both sides
/// are canonicalized or neither, so the `\\?\` prefix Windows adds appears on both or not at
/// all. When either side cannot be resolved (the repository vanished mid-scan), differing
/// spellings stay different — the same answer the comparison gave before it learned about
/// symlinks.
fn same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// One of rev-parse's directory answers, made absolute with its `..` components resolved.
///
/// git resolves these against the directory it was run in and prints a bare `.git` for an
/// ordinary repository, while `family` reads them from somewhere else entirely — so a
/// relative answer has to be pinned to the directory it was relative to before anyone else
/// touches it.
///
/// The `normalize` is for the probes aimed below a toplevel, where the join produces
/// `…/deep/sub/../../.git`: `family` would still read through it (the filesystem resolves
/// `..`), but `main_path` is `common_dir.parent()`, and the parent of that spelling is
/// `…/deep/sub/../..` — a string the interface can never match a row against. Resolving `..`
/// is also as far as lexical work can go; whether two differently-spelled answers are the
/// same directory is `same_dir`'s question, because symlinks only the filesystem can see are
/// involved.
fn anchor(base: &Path, printed: &str) -> PathBuf {
    let p = Path::new(printed);
    path::normalize(if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    })
}

/// What the other work trees of this repository are doing.
///
/// Read off disk rather than from `git worktree list`, and that is the whole of the design: a
/// scan runs this once for every repository under the roots, where a seventh process each is a
/// cost the listing cannot carry to fill in a badge. `features::worktrees::query` is the authoritative
/// answer — one git call, paid for when the detail sheet asks for it.
pub(super) struct Family {
    pub(super) main_path: String,
    pub(super) count: i64,
    pub(super) busy_branches: Vec<String>,
    /// See `Repo::last_fetch`.
    pub(super) last_fetch: i64,
}

pub(super) fn family(id: &Identity) -> Family {
    let mut busy_branches = Vec::new();
    let mut count = 0;
    // The shared dir holds the main work tree's FETCH_HEAD, or a bare repository's.
    let mut last_fetch = fetched_at(&id.common_dir);

    // Whether the shared git dir has a main work tree wrapped around it at all. Only a main
    // checkout's is named `.git`; a bare repository's is the repository (`x.git`, or any name
    // at all), and `--separate-git-dir` parks it wherever it was pointed. In both of those
    // layouts the directory above holds no working files, so there is no main row to pair
    // with — and the HEAD inside belongs to no work tree, meaning the branch it names is not
    // checked out anywhere and blocks nothing.
    let has_main_tree = id.common_dir.file_name().is_some_and(|n| n == ".git");

    // The shared .git holds the main work tree's HEAD directly, and one directory per linked
    // worktree under `worktrees/`, each with a HEAD of its own. So a linked tree finds the main
    // one here, and everyone finds the rest below.
    if id.worktree && has_main_tree {
        if let Some(b) = head_branch(&id.common_dir.join("HEAD")) {
            busy_branches.push(b);
        }
    }

    // Which entry is *ours* is matched on the directory name, not on the whole path: git prints
    // forward slashes on Windows and `join` writes backslashes, so two spellings of one
    // directory would compare unequal and this tree would report its own branch as taken by
    // somebody else. Names are unique within one repository, which is all this needs.
    let own = id.worktree.then(|| id.git_dir.file_name()).flatten();
    if let Ok(entries) = fs::read_dir(id.common_dir.join("worktrees")) {
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let admin = entry.path();
            // Before git's tests below: an entry git would ignore still fetched into the refs
            // this family shares.
            last_fetch = last_fetch.max(fetched_at(&admin));
            // The same two tests git applies. Without a gitdir file git ignores the entry
            // outright. One whose checkout is gone is no longer a work tree to count, but git
            // keeps refusing its branch until the entry is pruned.
            let Some(checkout) = registered_checkout(&admin) else {
                continue;
            };
            if checkout.exists() || admin.join("locked").exists() {
                count += 1;
            }
            if own == Some(entry.file_name().as_os_str()) {
                continue;
            }
            if let Some(b) = head_branch(&admin.join("HEAD")) {
                busy_branches.push(b);
            }
        }
    }

    // read_dir yields in whatever order the filesystem holds, and this goes out in --json:
    // reports have to be diffable as they stand.
    busy_branches.sort();
    Family {
        // The directory holding the shared .git — the main work tree in every ordinary layout.
        // Spelled as git spells it, because `common_dir` came from rev-parse and `parent` only
        // truncates: that is what lets it equal the `path` of the main repository's own row,
        // which is how the interface pairs the two. Only when there *is* such a row: for a
        // bare repository the parent is whatever directory the bare dir happens to sit in,
        // and a made-up main_path would indent this tree under an entirely unrelated row.
        main_path: match id.worktree && has_main_tree {
            true => id
                .common_dir
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            false => String::new(),
        },
        count,
        busy_branches,
        last_fetch,
    }
}

/// When the fetch recorded in this administrative directory reached its remote, or 0.
///
/// Git truncates FETCH_HEAD before it connects and writes it only after the remote answers,
/// so a failed fetch leaves it empty with a fresh mtime. Only a non-empty file is evidence.
/// A successful fetch that matched no refs at all also leaves it empty, and reads as none.
fn fetched_at(admin: &Path) -> i64 {
    fs::metadata(admin.join("FETCH_HEAD"))
        .ok()
        .filter(|meta| meta.len() > 0)
        .and_then(|meta| meta.modified().ok())
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs() as i64)
}

/// Where a worktree entry says its checkout's `.git` is, or None when git would not list the
/// entry. A relative spelling is relative to the entry itself, as git resolves it.
fn registered_checkout(admin: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(admin.join("gitdir")).ok()?;
    let dotgit = text.trim_end();
    (!dotgit.is_empty()).then(|| admin.join(dotgit))
}

/// The branch one work tree has checked out, or None when it is detached.
///
/// A detached HEAD holds a bare sha and names no branch. Reporting the sha would grey out
/// nothing in the branch menu while looking for all the world like a bug in it.
fn head_branch(head: &Path) -> Option<String> {
    let text = fs::read_to_string(head).ok()?;
    Some(text.trim().strip_prefix("ref: refs/heads/")?.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{probe_at, wipe, Fixture};

    #[test]
    fn ordinary_worktrees_share_identity_and_busy_branch_state() {
        let fx = Fixture::new("worktree");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        let wt = fx.worktree_of(&down, "side");
        fx.git(&wt, &["branch", "--set-upstream-to=origin/main", "side"]);

        let main = probe_at(&fx, &down);
        let side = probe_at(&fx, &wt);
        assert!(!main.worktree);
        assert!(side.worktree);
        assert_eq!(side.skip, "");
        assert_eq!(main.main_path, "");
        assert_eq!(side.main_path, main.path);
        assert_eq!(side.family_id, main.family_id);
        assert_eq!((main.worktrees, side.worktrees), (1, 1));
        assert_eq!(main.busy_branches, vec!["side".to_string()]);
        assert_eq!(side.busy_branches, vec!["main".to_string()]);

        fx.detach(&wt);
        let detached = probe_at(&fx, &down);
        assert_eq!(detached.worktrees, 1);
        assert!(detached.busy_branches.is_empty());
        wipe(fx.root());
    }

    /// An agent that deletes a checkout's directory and its gitdir file can leave the rest of
    /// the entry behind. Git ignores that entry; one that still has its gitdir file keeps
    /// blocking its branch until pruned, though there is no checkout left to count.
    #[test]
    fn worktree_entries_git_would_prune_are_not_counted_and_orphans_hold_no_branch() {
        let fx = Fixture::new("worktree-dead");
        let main = fx.repo("main");
        fx.worktree_of(&main, "live");
        let gone = fx.worktree_of(&main, "gone");
        let orphan = fx.worktree_of(&main, "orphan");
        wipe(&gone);
        wipe(&orphan);
        std::fs::remove_file(main.join(".git/worktrees/orphan/gitdir")).unwrap();

        let m = probe_at(&fx, &main);
        assert_eq!(m.worktrees, 1, "only a checkout still on disk is counted");
        assert_eq!(
            m.busy_branches,
            vec!["gone".to_string(), "live".to_string()],
            "git still refuses `gone` (already checked out) and checks out `orphan` happily"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_checkout_inside_claudes_worktrees_folder_is_marked_as_an_agents() {
        let fx = Fixture::new("worktree-agent");
        let main = fx.repo("main");
        let agent = main.join(".claude/worktrees/agent");
        let at = agent.display().to_string();
        fx.git(&main, &["worktree", "add", "-b", "agent", &at]);

        assert!(
            probe_at(&fx, &agent).agent_checkout,
            "matched on the toplevel git prints, which uses forward slashes on Windows"
        );
        assert!(!probe_at(&fx, &main).agent_checkout);
        wipe(fx.root());
    }

    /// Asked from below the toplevel, git answers `--git-dir` absolutely and
    /// `--git-common-dir` as `../../.git` — mixed spellings of the same two directories.
    #[test]
    fn a_probe_aimed_at_a_subdirectory_answers_like_one_aimed_at_the_toplevel() {
        let fx = Fixture::new("worktree-subdir");
        let main = fx.repo("main");
        let side = fx.worktree_of(&main, "side");
        let sub = main.join("deep").join("sub");
        std::fs::create_dir_all(&sub).unwrap();

        let at_top = probe_at(&fx, &main);
        let below = probe_at(&fx, &sub);
        assert!(
            !below.worktree,
            "without anchor()'s normalize the joined ../../.git compares unequal to the \
             absolute git-dir, and the main checkout is reported as a linked worktree of \
             itself — at which point --export drops it from the manifest as something a \
             clone cannot restore"
        );
        assert_eq!(
            (below.main_path.as_str(), &below.busy_branches),
            (at_top.main_path.as_str(), &at_top.busy_branches),
            "family data must not depend on where inside the repository the probe landed — \
             unresolved, main_path ends in /../.. and busy_branches gains this tree's own \
             branch"
        );

        // The same shape one level down: a subdirectory of a *linked* worktree.
        let wt_sub = side.join("nested");
        std::fs::create_dir_all(&wt_sub).unwrap();
        let wt_below = probe_at(&fx, &wt_sub);
        assert!(
            wt_below.worktree,
            "a worktree's subdirectory still belongs to a worktree"
        );
        assert_eq!(
            wt_below.main_path,
            probe_at(&fx, &side).main_path,
            "and it names the same main checkout the toplevel probe names"
        );
        wipe(fx.root());
    }

    /// The layout with no main work tree at all: a bare repository whose checkouts are all
    /// linked worktrees.
    #[test]
    fn a_work_tree_of_a_bare_repository_names_no_main_and_borrows_no_busy_branch() {
        let fx = Fixture::new("worktree-bare");
        let seed = fx.repo("seed");
        fx.git(
            fx.root(),
            &["clone", "--bare", &seed.display().to_string(), "store.git"],
        );
        let bare = fx.root().join("store.git");
        let wt = fx.root().join("bare-wt");
        let wt_two = fx.root().join("bare-wt-two");
        fx.git(
            &bare,
            &["worktree", "add", "-b", "b1", &wt.display().to_string()],
        );
        fx.git(
            &bare,
            &["worktree", "add", "-b", "b2", &wt_two.display().to_string()],
        );

        let r = probe_at(&fx, &wt);
        let r_two = probe_at(&fx, &wt_two);
        assert!(
            r.worktree,
            "git-dir and git-common-dir differ here exactly as for any linked tree"
        );
        assert_eq!(
            r.main_path, "",
            "the parent of store.git is just whatever folder it sits in — a made-up \
             main_path would indent this row under an entirely unrelated repository"
        );
        assert!(
            !r.busy_branches.contains(&"main".to_string()),
            "the bare HEAD names main, but no work tree holds it: git will check it out \
             happily, and listing it as busy greys out a switch that would have worked \
             (busy: {:?})",
            r.busy_branches
        );
        assert_eq!(
            r.family_id, r_two.family_id,
            "work trees backed by a bare common directory still need one network-write lane"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_separate_git_dir_main_and_its_linked_tree_share_the_network_family() {
        let fx = Fixture::new("worktree-separate-git-dir");
        let main = fx.root().join("main");
        let store = fx.root().join("administration");
        fx.git(
            fx.root(),
            &[
                "init",
                "-b",
                "main",
                "--separate-git-dir",
                &store.display().to_string(),
                &main.display().to_string(),
            ],
        );
        fx.configure(&store);
        fx.commit(&main, "README.md", "seed\n");
        let side = fx.worktree_of(&main, "side");

        let m = probe_at(&fx, &main);
        let s = probe_at(&fx, &side);

        assert!(!m.worktree, "the main checkout is still the main checkout");
        assert_eq!(
            s.main_path, "",
            "an external administration directory must not be presented as a parent work tree"
        );
        assert_eq!(
            m.family_id, s.family_id,
            "mainPath cannot identify this layout, so git-common-dir must keep its fetches serial"
        );
        wipe(fx.root());
    }

    /// A fetch the fixture expects to fail; `Fixture::git` refuses to.
    fn failed_fetch(dir: &std::path::Path) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["fetch", "--quiet", "origin"])
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "the fixture needs this fetch to fail"
        );
    }

    #[test]
    fn last_fetch_counts_only_fetches_that_reached_the_remote_across_the_family() {
        let fx = Fixture::new("last-fetch");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        let wt = fx.worktree_of(&down, "side");
        assert_eq!(
            probe_at(&fx, &down).last_fetch,
            0,
            "a clone leaves no FETCH_HEAD, and nothing else is evidence of a fetch"
        );

        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        fx.git(&down, &["fetch", "origin"]);
        let main = probe_at(&fx, &down);
        assert!(
            main.last_fetch >= before - 1,
            "{} is the fetch just made",
            main.last_fetch
        );
        assert_eq!(
            probe_at(&fx, &wt).last_fetch,
            main.last_fetch,
            "the linked tree shares the refs that fetch updated"
        );

        fx.git(
            &down,
            &["config", "remote.origin.url", "/gitdash-no-such-remote"],
        );
        failed_fetch(&wt);
        assert_eq!(
            probe_at(&fx, &wt).last_fetch,
            main.last_fetch,
            "the failure emptied only the side tree's FETCH_HEAD, and an empty one is no \
             evidence: the main tree's success still stands"
        );
        failed_fetch(&down);
        assert_eq!(
            probe_at(&fx, &down).last_fetch,
            0,
            "git truncated FETCH_HEAD and moved its mtime before failing to connect; reading \
             that mtime would claim the failed attempt as a fresh look at the remote"
        );

        fx.git(
            &down,
            &["config", "remote.origin.url", &up.display().to_string()],
        );
        fx.git(&wt, &["fetch", "origin"]);
        assert!(
            probe_at(&fx, &down).last_fetch >= before - 1,
            "a fetch made from the linked tree refreshes the main tree's picture too"
        );
        wipe(fx.root());
    }
}
