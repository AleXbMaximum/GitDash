//! Gather the state of a single repository.
//!
//! This is where the Rust version gains most over the bash one, in two ways:
//!
//! 1. **Baseline git calls per repo drop from 10 to 6.** The key is that a single
//!    `status --porcelain=v2 --branch` yields the branch name, the upstream, ahead/behind
//!    and the per-file staged/unstaged state all at once — the bash version needed four
//!    separate calls for that (rev-parse --abbrev-ref, rev-parse @{u},
//!    rev-list --left-right --count and status --porcelain), plus awk to cut the fields. A
//!    dirty repository adds one local `diff --numstat` call for each changed index side.
//!    Untracked paths are classified in one batched attribute query and streamed from disk,
//!    which lets the listing report complete line churn without loading full patches.
//!
//! 2. **Repos run in parallel** (see pool::map in scan / probe_paths_mapped). bash could only
//!    go one at a time.
//!
//! Nothing here touches the network: ahead/behind are computed from the refs the last
//! fetch brought in, so a scan always runs at local speed.

mod diff_stats;
mod identity;
mod status;

use self::identity::{Identity, Refusal};
use super::discover::discover;
use crate::domain::repository::{Repo, RepoSkipKind, WorkingTreeStatusEntry};
use crate::git;
use crate::support::pool;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Bind the staged delta to the list it describes. If they raced, keep the
/// list readable but withhold the identity required to authorize an amend.
pub(crate) fn reviewed_changes(
    toplevel: &Path,
) -> Result<(Vec<WorkingTreeStatusEntry>, String), String> {
    use git::working_tree::{staged_delta, staged_identity};
    let before = staged_delta(toplevel);
    let changes = status::working_tree_status_entries(toplevel)?;
    let identity = before
        .filter(|delta| staged_delta(toplevel).as_ref() == Some(delta))
        .and_then(|delta| staged_identity(toplevel, &delta))
        .unwrap_or_default();
    Ok((changes, identity))
}

/// One requested spelling paired with the repository identity found through it.
///
/// The mapped form retains aliases after sharing their expensive probe. The app needs that
/// association to bind a confirmation guard without resolving the path again, then
/// deduplicates the actual operation by `Repo::path` as before.
pub(crate) struct ProbedPath {
    pub(crate) requested: String,
    /// The repository reached through `requested`, or `None` when it is no longer one.
    ///
    /// A failed probe used to carry the requested path back as its error, which is the field
    /// sitting beside it — so the outcome is an `Option` rather than a `Result` repeating the
    /// spelling it was given.
    pub(crate) repo: Option<Repo>,
}

/// What one scan found, and what it did not manage to look at.
///
/// One shape rather than four functions, matching `discover::Found` one layer down: a caller
/// that does not care about the other fields says so by taking `.repos`, which is cheaper to
/// read than a second name one letter apart.
pub struct Scanned {
    pub repos: Vec<Repo>,
    /// Directories reached at the depth limit with no repository above them — places another
    /// repository could be, and this scan did not look.
    pub deeper: usize,
    /// Directories below a root that could not be listed at all, each with the reason.
    ///
    /// A repository inside one of these is absent from `repos` and from every count, and no
    /// row can be made for something the walk never reached. Named rather than counted because
    /// the remedy is per directory: a permissions grant, or a folder that should not be a root.
    pub unreadable_dirs: Vec<(PathBuf, String)>,
}

/// One directory the walk nominated, resolved as far as a single rev-parse can take it.
///
/// The refusal is a variant rather than an absence because `discover` only nominates a
/// directory that holds a `.git`: Git declining one is a repository the person has and cannot
/// open, not an empty patch of disk.
enum Candidate {
    /// Git answered: the repository root, and what kind of work tree this is.
    Repository(PathBuf, Identity),
    /// Git refused, in its own words.
    Unreadable(PathBuf, Refusal),
}

impl Candidate {
    /// The directory two spellings have to agree on to be one probe.
    ///
    /// The toplevel for a repository Git resolved, since `--repo A` and `--repo A/sub` are one
    /// repository; the candidate itself when there is no toplevel to be had.
    fn key(&self) -> &Path {
        match self {
            Candidate::Repository(top, _) => top,
            Candidate::Unreadable(dir, _) => dir,
        }
    }

    fn read(&self, roots: &[PathBuf]) -> Repo {
        match self {
            Candidate::Repository(top, id) => probe(top, id, roots),
            Candidate::Unreadable(dir, refusal) => unreadable_row(dir, refusal, roots),
        }
    }
}

/// The row for a repository Git would not open.
///
/// It is the same `unreadable (…)` skip a repository that breaks between discovery and its
/// status read already gets, so every surface that knows how to draw one draws this too. What
/// changed is that identity failing now produces a row at all: dubious ownership — Git's
/// refusal to touch a checkout owned by another user, which is what a folder copied from
/// another machine looks like — used to remove the repository from the listing with nothing
/// said anywhere, and no count admitting it existed.
fn unreadable_row(dir: &Path, refusal: &Refusal, roots: &[PathBuf]) -> Repo {
    Repo {
        // The candidate's own spelling, which on Windows means the root's backslashes rather
        // than the forward slashes `--show-toplevel` prints. Respelling it to look like git's
        // answer would be inventing an answer git declined to give, and nothing needs it to:
        // every comparison that puts this path beside a git-spelled one already normalises
        // separators, and the paths it is compared with by value — the scan's own rows, the
        // remembered path list it is probed back through — are this same spelling.
        path: dir.display().to_string(),
        rel: rel_of(dir, roots),
        skip: Repo::skip_unreadable(&refusal.reason),
        skip_kind: RepoSkipKind::Unreadable,
        // Only set when trusting the directory is the remedy, so the interface can offer that
        // one exit on exactly the rows it works for.
        safe_directory_path: refusal.safe_directory.clone().unwrap_or_default(),
        // Nothing was read, so nothing was truncated. The interface draws a rename-detection
        // warning off this flag, and a row with no changes at all has none to warn about.
        rename_detection_complete: true,
        ..Default::default()
    }
}

/// Scan every root.
///
/// Roots are allowed to overlap and to nest — a repository found under two of them is one
/// repository, and `resolve` already collapses candidates by their toplevel, so nothing extra
/// is needed to make that come out right.
pub fn scan(roots: &[PathBuf], max_depth: usize, jobs: usize) -> Scanned {
    let mut candidates = Vec::new();
    let mut deeper = 0usize;
    let mut unreadable_dirs = Vec::new();
    for root in roots {
        let found = discover(root, max_depth);
        candidates.extend(found.repos);
        deeper += found.deeper;
        unreadable_dirs.extend(found.unreadable);
    }
    let resolved = resolve(&candidates, jobs);
    Scanned {
        repos: pool::map(&resolved, jobs, |candidate| candidate.read(roots)),
        deeper,
        unreadable_dirs,
    }
}

/// Probe only the given repositories instead of scanning the whole tree.
///
/// This is a **deliberate difference** from the bash version: the old one scanned all of
/// ~/Code and then looked the answer up in the results, even when --repo was given. The
/// GUI paid that cost on every press of Pull, when all it wanted was one repository. Here
/// the given path is rev-parsed directly, a matter of milliseconds. The price is different
/// wording when the path is no longer a repository (it used to be "Not in the scan
/// results").
pub(crate) fn probe_paths_mapped(
    paths: &[String],
    roots: &[PathBuf],
    jobs: usize,
) -> Vec<ProbedPath> {
    // Do the cheap identify first so results can be deduplicated by repository root:
    // --repo A --repo A/sub resolve to the same toplevel, and probing twice is merely
    // wasteful, but downstream it would run **the same write operation concurrently on the
    // same repository** — two threads pulling at once collide on git's index.lock and
    // produce baffling failures. With --auto-stash on it is worse still: under interleaved
    // timing the before/after stash checks both claim the same stash entry, and the second
    // pop restores something other than what it pushed.
    let identified = pool::map(paths, jobs, |p| {
        let dir = Path::new(p.trim_end_matches('/'));
        match identity::identify(dir) {
            Ok((top, id)) => Some(Candidate::Repository(top, id)),
            // A `.git` still sitting there is the same thing the tree walk goes on, so a
            // refusal here is the same present-but-unreadable repository, reached through an
            // explicit path instead. Kept as a row rather than dropped because the app
            // re-probes by path after every scan: an unreadable repository that the scan
            // reported and the next refresh silently removed would be worse than never seeing
            // it. Without a `.git` there is genuinely nothing to keep — deleted, moved away,
            // or never a repository — and that stays the caller's `missing`.
            //
            // `symlink_metadata` rather than `exists`, matching `discover`: a `.git` symlink
            // whose target is gone is still a repository somebody has to be told about.
            Err(refusal) if dir.join(".git").symlink_metadata().is_ok() => {
                Some(Candidate::Unreadable(dir.to_path_buf(), refusal))
            }
            Err(_) => None,
        }
    });

    let mut slots: Vec<Result<usize, String>> = Vec::new();
    let mut unique: Vec<Candidate> = Vec::new();
    let mut indices: HashMap<PathBuf, usize> = HashMap::new();
    for (requested, found) in paths.iter().zip(identified) {
        let Some(candidate) = found else {
            slots.push(Err(requested.clone()));
            continue;
        };
        let index = match indices.get(candidate.key()) {
            Some(&index) => index,
            None => {
                let index = unique.len();
                indices.insert(candidate.key().to_path_buf(), index);
                unique.push(candidate);
                index
            }
        };
        slots.push(Ok(index));
    }

    let probed = pool::map(&unique, jobs, |candidate| candidate.read(roots));
    paths
        .iter()
        .zip(slots)
        .map(|(requested, slot)| ProbedPath {
            requested: requested.clone(),
            repo: slot.ok().map(|index| probed[index].clone()),
        })
        .collect()
}

/// First pass: resolve candidate directories into real repository roots, note whether each
/// is a submodule, and deduplicate.
///
/// Two passes is deliberate — dedup has to wait for the toplevel, and the toplevel costs
/// only one very cheap rev-parse. Dedup cheaply first, then do the expensive state
/// gathering on unique repositories, and duplicate candidates (a worktree pointing back at
/// the main repository, say) never pay for a full probe they do not need.
///
/// A candidate Git refused keeps its place in the result rather than being filtered out. It
/// deduplicates on its own spelling, which is all there is when no toplevel came back; roots
/// that overlap can nominate one such directory twice.
fn resolve(candidates: &[PathBuf], jobs: usize) -> Vec<Candidate> {
    let resolved = pool::map(candidates, jobs, |dir| identity::identify(dir));

    let mut seen = HashSet::new();
    candidates
        .iter()
        .zip(resolved)
        .filter_map(|(dir, outcome)| {
            let candidate = match outcome {
                Ok((top, id)) => Candidate::Repository(top, id),
                Err(refusal) => Candidate::Unreadable(dir.clone(), refusal),
            };
            seen.insert(candidate.key().to_path_buf())
                .then_some(candidate)
        })
        .collect()
}

pub fn probe(toplevel: &Path, id: &Identity, roots: &[PathBuf]) -> Repo {
    let kin = identity::family(id);
    let mut r = Repo {
        path: toplevel.display().to_string(),
        rel: rel_of(toplevel, roots),
        worktree: id.worktree,
        agent_checkout: toplevel.ancestors().any(super::discover::agent_checkouts),
        main_path: kin.main_path,
        // This is an internal identity, not UI path copy: canonicalization makes a probe
        // reached through a symlink agree with one reached through its filesystem spelling.
        // If the directory vanished during the scan, the anchored spelling still fails safe
        // for the common case and the operation's own probe will report the disappearance.
        family_id: id
            .common_dir
            .canonicalize()
            .unwrap_or_else(|_| id.common_dir.clone())
            .display()
            .to_string(),
        worktrees: kin.count,
        busy_branches: kin.busy_branches,
        last_fetch: kin.last_fetch,
        rename_detection_complete: true,
        ..Default::default()
    };

    if id.submodule {
        // A submodule belongs to its parent repository; pulling it on its own only messes
        // up the parent's pointer
        r.skip = Repo::SKIP_SUBMODULE.into();
        r.skip_kind = RepoSkipKind::Submodule;
        return r;
    }

    let state = match status::read(toplevel, &mut r) {
        Ok(state) => state,
        Err(reason) => {
            r.skip = reason;
            r.skip_kind = RepoSkipKind::Unreadable;
            return r;
        }
    };

    // After the status read, and deliberately not in the initializer above: the operation
    // and its conflicted files are one observation, and publishing half of it is what made
    // a submodule row claim a stopped merge with nothing conflicted — which the banner
    // reads as "resolved, press Continue". A row nobody read the working tree of reports
    // no sequencer at all, and the interface already draws nothing for that.
    //
    // Read straight off disk from the work tree's own git directory, which identity
    // already resolved: a stopped merge or rebase costs this scan no extra process.
    r.sequencer = git::sequencer::from_git_dir(&id.git_dir)
        .map(|operation| operation.as_str().to_string())
        .unwrap_or_default();

    // The empty-repository check has to come first: such a repo also has no upstream, and
    // falling into a later arm would misreport the reason as "no remote"
    if state.initial {
        r.skip = Repo::SKIP_EMPTY_REPOSITORY.into();
        r.skip_kind = RepoSkipKind::EmptyRepository;
    } else if r.branch == "HEAD" {
        r.skip = "detached HEAD".into();
        r.skip_kind = RepoSkipKind::DetachedHead;
    } else if r.upstream.is_empty() {
        (r.skip, r.skip_kind) = if state.remotes_empty {
            ("no remote".into(), RepoSkipKind::NoRemote)
        } else {
            (
                format!("{} has no upstream", r.branch),
                RepoSkipKind::NoUpstream,
            )
        };
    }
    r.publish_eligibility = r.classify_publish_eligibility();

    r
}

/// The repository's path as the row title shows it, relative to whichever root holds it.
///
/// With more than one root the **longest** match wins, for the same reason the watcher takes
/// the longest prefix: given roots `/Code` and `/Code/Work`, a repository under the second
/// should read `thing`, not `Work/thing`. Nesting roots is allowed, so this has to be decided
/// rather than left to whichever root happens to come first.
///
/// When the root is itself a repository the strip yields an empty string, and the GUI would
/// show a row with a blank title. Fall back to the absolute path there, as for a path under
/// no root at all (the bash version's ${X#$ROOT/} meant the same thing).
/// Canonical comparison also reconciles platform aliases such as macOS `/var` and
/// `/private/var`; the original path spelling is retained for the absolute fallback.
fn rel_of(p: &Path, roots: &[PathBuf]) -> String {
    let comparable_path = p
        .canonicalize()
        .map(crate::support::path::simplify)
        .unwrap_or_else(|_| p.to_path_buf());
    let best = roots
        .iter()
        .filter_map(|root| {
            let comparable_root = root
                .canonicalize()
                .map(crate::support::path::simplify)
                .unwrap_or_else(|_| root.clone());
            comparable_path
                .strip_prefix(&comparable_root)
                .ok()
                .map(|relative| (comparable_root.as_os_str().len(), relative))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, s)| s.display().to_string())
        .unwrap_or_default();
    if best.is_empty() {
        p.display().to_string()
    } else {
        best
    }
}
#[cfg(test)]
mod fixture {
    use super::{identity, probe, Repo};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    /// Written straight into `.git/config` in one go rather than through six `git config`
    /// spawns — it is a third of the fixture cost, and easier to read as a block.
    ///
    /// Every line defends against a real global or system setting. `core.autocrlf` in
    /// particular ships enabled at system level on Windows: an LF fixture file would then
    /// disagree with its own CRLF index entry, report as modified, and poison every unstaged
    /// count anywhere in this probe suite.
    const LOCAL_CONFIG: &str = "\
[user]
\tname = GitDash Test
\temail = test@gitdash.invalid
[core]
\tautocrlf = false
\teol = lf
\thooksPath = /gitdash-tests-want-no-hooks
[commit]
\tgpgsign = false
[tag]
\tgpgsign = false
[gc]
\tauto = 0
";

    /// `std::fs::remove_dir_all` is not enough: git writes loose objects read-only, which on
    /// Windows becomes FILE_ATTRIBUTE_READONLY and makes deletion fail outright. Without
    /// clearing it first the wipe-on-entry silently does nothing and TEMP fills up with
    /// orphaned repositories.
    pub(super) fn wipe(p: &Path) {
        if let Ok(entries) = std::fs::read_dir(p) {
            for e in entries.flatten() {
                let path = e.path();
                match e.file_type() {
                    Ok(ft) if ft.is_dir() => wipe(&path),
                    _ => {
                        if let Ok(md) = std::fs::metadata(&path) {
                            let mut perms = md.permissions();
                            #[allow(clippy::permissions_set_readonly_false)]
                            perms.set_readonly(false);
                            let _ = std::fs::set_permissions(&path, perms);
                        }
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
        let _ = std::fs::remove_dir(p);
    }

    pub(super) struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        /// `tag` must be the calling test's own name — one test binary runs everything as
        /// threads of a single process, so the pid separates concurrent `cargo test` runs and
        /// the tag separates tests within one.
        pub(super) fn new(tag: &str) -> Fixture {
            let root =
                std::env::temp_dir().join(format!("gitdash-probe-{tag}-{}", std::process::id()));
            wipe(&root);
            std::fs::create_dir_all(&root).unwrap();
            Fixture { root }
        }

        pub(super) fn root(&self) -> &Path {
            &self.root
        }

        /// The one primitive; everything else wraps it.
        ///
        /// Deliberately **not** `git::command::run`. That is code under test — build fixtures with it
        /// and a bug in `command()` (a dropped `-c`, a mangled `-C`) makes the fixture and
        /// the probe agree on the same wrong thing, and the test passes.
        pub(super) fn git(&self, dir: &Path, args: &[&str]) -> String {
            let out = Command::new("git")
                .arg("-C")
                .arg(dir)
                // Local-path submodules have been refused since git 2.38.1 (CVE-2022-39253).
                .args(["-c", "protocol.file.allow=always"])
                // A repack in the background can fail the next `add`; see `git::command::command`.
                .args(["-c", "maintenance.auto=false"])
                .args(args)
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .output()
                .unwrap_or_else(|e| panic!("could not run git {args:?}: {e}"));
            assert!(
                out.status.success(),
                "fixture setup must never fail — git {args:?} in {}: {}",
                dir.display(),
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        }

        /// Append the local config. Takes the git dir because a clone, a bare repo and a
        /// worktree each keep it somewhere different.
        pub(super) fn configure(&self, git_dir: &Path) {
            let p = git_dir.join("config");
            let mut s = std::fs::read_to_string(&p).unwrap_or_default();
            s.push_str(LOCAL_CONFIG);
            std::fs::write(&p, s).unwrap();
        }

        /// An initialised repository with no commits yet.
        pub(super) fn init_only(&self, name: &str) -> PathBuf {
            let d = self.root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            // `-b` needs git >= 2.28; without it the branch name is whatever the machine's
            // init.defaultBranch says, and these tests would read differently per machine.
            self.git(&d, &["init", "-b", "main"]);
            self.configure(&d.join(".git"));
            d
        }

        /// A repository with exactly one commit on `main`.
        pub(super) fn repo(&self, name: &str) -> PathBuf {
            let d = self.init_only(name);
            self.commit(&d, "README.md", "seed\n");
            d
        }

        pub(super) fn commit(&self, repo: &Path, file: &str, body: &str) {
            std::fs::write(repo.join(file), body).unwrap();
            self.git(repo, &["add", "--", file]);
            self.git(repo, &["commit", "-m", &format!("add {file}")]);
        }

        pub(super) fn untracked(&self, repo: &Path, file: &str) {
            std::fs::write(repo.join(file), "loose\n").unwrap();
        }

        pub(super) fn staged(&self, repo: &Path, file: &str, body: &str) {
            std::fs::write(repo.join(file), body).unwrap();
            self.git(repo, &["add", "--", file]);
        }

        pub(super) fn remote(&self, repo: &Path, name: &str, url: &str) {
            self.git(repo, &["remote", "add", name, url]);
        }

        pub(super) fn detach(&self, repo: &Path) {
            self.git(repo, &["checkout", "--detach"]);
        }

        /// A clone of a local repository: origin and an upstream, with no network involved.
        pub(super) fn clone_from(&self, src: &Path, name: &str) -> PathBuf {
            self.git(&self.root, &["clone", &src.display().to_string(), name]);
            let dst = self.root.join(name);
            // A clone inherits nothing repo-local from its source.
            self.configure(&dst.join(".git"));
            dst
        }

        pub(super) fn worktree_of(&self, repo: &Path, name: &str) -> PathBuf {
            let wt = self.root.join(name);
            self.git(
                repo,
                &["worktree", "add", "-b", name, &wt.display().to_string()],
            );
            wt
        }

        /// Each stash gets distinct content so its summary and commit identity both prove
        /// which newest-first entry the probe read.
        pub(super) fn stash(&self, repo: &Path, body: &str) {
            std::fs::write(repo.join("README.md"), body).unwrap();
            self.git(repo, &["stash", "push", "-m", body.trim()]);
        }

        /// Fabricate many refs in **one** spawn. The fifty-branch cap costs 2 processes this
        /// way instead of 121.
        pub(super) fn refs(&self, repo: &Path, full_names: &[String]) {
            let sha = self.git(repo, &["rev-parse", "HEAD"]);
            let script: String = full_names
                .iter()
                .map(|n| format!("create {n} {sha}\n"))
                .collect();
            let mut child = Command::new("git")
                .arg("-C")
                .arg(repo)
                .args(["update-ref", "--stdin"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            use std::io::Write;
            child
                .stdin
                .take()
                .unwrap()
                .write_all(script.as_bytes())
                .unwrap();
            assert!(
                child.wait().unwrap().success(),
                "update-ref --stdin must succeed"
            );
        }

        /// Looks like a repository to `discover`, and is a hard error to git.
        pub(super) fn broken(&self, name: &str) -> PathBuf {
            let d = self.root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(".git"), "gitdir: /gitdash-no-such-git-dir\n").unwrap();
            d
        }
    }

    /// Probe a directory the way `scan` does — through `identify` first, so the submodule
    /// and worktree flags are the ones git actually reports rather than defaults.
    pub(super) fn probe_at(fx: &Fixture, dir: &Path) -> Repo {
        let (top, id) = identity::identify(dir).unwrap_or_else(|refusal| {
            panic!(
                "git does not recognise {} as a repository: {}",
                dir.display(),
                refusal.reason
            )
        });
        probe(&top, &id, &[fx.root().to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{probe_at, wipe, Fixture};
    use super::{probe, probe_paths_mapped, rel_of, Identity};
    use crate::domain::repository::{PublishEligibility, RepoSkipKind};
    use std::path::Path;

    #[test]
    fn relative_names_use_the_innermost_root_and_fall_back_to_absolute_paths() {
        let outer = std::env::temp_dir().join("gitdash-relof-outer");
        let inner = outer.join("work");
        let repo = inner.join("thing");
        let outside = std::env::temp_dir().join("gitdash-relof-elsewhere");
        assert_eq!(rel_of(&repo, &[outer.clone(), inner.clone()]), "thing");
        assert_eq!(rel_of(&repo, &[inner, outer.clone()]), "thing");
        assert_eq!(
            rel_of(&outer.join("a").join("b"), std::slice::from_ref(&outer)),
            Path::new("a").join("b").display().to_string()
        );
        assert_eq!(
            rel_of(&outer, std::slice::from_ref(&outer)),
            outer.display().to_string()
        );
        assert_eq!(rel_of(&outside, &[outer]), outside.display().to_string());
    }

    #[cfg(unix)]
    #[test]
    fn relative_names_reconcile_a_symlinked_root_with_its_canonical_repository_path() {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!("gitdash-relof-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("actual/root/repository")).unwrap();
        symlink(base.join("actual/root"), base.join("alias")).unwrap();

        assert_eq!(
            rel_of(&base.join("actual/root/repository"), &[base.join("alias")]),
            "repository"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    // The explanatory skip text remains a CLI/UI copy contract. Operational decisions are
    // separately pinned to `skip_kind`, so rewording a message cannot change behavior.

    #[test]
    fn a_submodule_is_skipped_with_exactly_the_word_submodule() {
        let fx = Fixture::new("skip-submodule");
        let d = fx.repo("child");
        let id = Identity {
            submodule: true,
            ..Identity::default()
        };
        let r = probe(&d, &id, &[fx.root().to_path_buf()]);

        assert_eq!(
            r.skip, "submodule",
            "the row keeps its concise human-facing explanation"
        );
        assert_eq!(r.skip_kind, RepoSkipKind::Submodule);
        assert_eq!(
            (r.branch.as_str(), r.stash, r.last_commit),
            ("", 0, 0),
            "the submodule arm returns before any git call, so every other field stays at its \
             default. That is the point — a submodule costs nothing to skip."
        );
        wipe(fx.root());
    }

    #[test]
    fn a_directory_git_cannot_read_is_skipped_as_unreadable_with_a_reason() {
        let fx = Fixture::new("skip-unreadable");
        let d = fx.broken("wrecked");
        // Not through probe_at: `identify` rejects this directory outright, which is the
        // scan path. `probe` is public and takes the toplevel as a parameter — it never
        // re-verifies — so this is the arm that catches a repository that broke between
        // being discovered and being read.
        let r = probe(&d, &Identity::default(), &[fx.root().to_path_buf()]);

        assert!(
            r.skip.starts_with("unreadable (") && r.skip.ends_with(')'),
            "expected `unreadable (<reason>)`, got {:?}. The reason is carried so the row can \
             say what went wrong instead of just going blank.",
            r.skip
        );
        assert_eq!(r.skip_kind, RepoSkipKind::Unreadable);
        assert!(
            r.skip.len() > "unreadable ()".len(),
            "the parenthesis must not be empty: {:?}",
            r.skip
        );
        // Deliberately not asserting git's exact wording — it travels through extract_error
        // and changes between git versions.
        wipe(fx.root());
    }

    #[test]
    fn an_empty_repository_is_skipped_but_still_reports_its_work() {
        let fx = Fixture::new("empty-counts");
        let d = fx.init_only("fresh");
        fx.staged(&d, "a.txt", "a\n");
        fx.untracked(&d, "b.txt");
        let r = probe_at(&fx, &d);

        assert_eq!(r.skip, "empty repository", "it is still not updatable");
        assert_eq!(r.skip_kind, RepoSkipKind::EmptyRepository);
        assert_eq!(
            (
                r.staged,
                r.untracked,
                r.changed_files,
                r.new_files,
                r.added_files,
                r.modified_files,
                r.deleted_files,
                r.insertions,
                r.deletions,
                r.diff_stats_known,
            ),
            (1, 1, 2, 1, 1, 0, 0, 2, 0, true),
            "reading stops early for a submodule but not for an empty repository, and this is \
             why: its working tree can hold real work. Bail out here and --report calls a \
             repository with content plainly waiting to be committed \"perfectly clean\". \
             Both the staged and untracked one-line files contribute additions."
        );
        wipe(fx.root());
    }

    #[test]
    fn a_detached_head_is_skipped_and_its_branch_reads_the_word_head() {
        let fx = Fixture::new("skip-detached");
        let d = fx.repo("loose");
        fx.detach(&d);
        let r = probe_at(&fx, &d);

        assert_eq!(r.skip, "detached HEAD");
        assert_eq!(r.skip_kind, RepoSkipKind::DetachedHead);
        assert_eq!(
            r.branch, "HEAD",
            "porcelain says `(detached)` and the GUI expects `HEAD`. The rewrite exists only \
             to feed this row, so the two facts are pinned together."
        );
        wipe(fx.root());
    }

    #[test]
    fn a_repository_with_no_remote_at_all_is_skipped_as_no_remote() {
        let fx = Fixture::new("skip-no-remote");
        let d = fx.repo("local-only");
        let repo = probe_at(&fx, &d);
        assert_eq!(repo.skip, "no remote");
        assert_eq!(repo.skip_kind, RepoSkipKind::NoRemote);
        assert_eq!(repo.publish_eligibility, PublishEligibility::Project);
        wipe(fx.root());
    }

    #[test]
    fn a_remote_without_an_upstream_names_the_branch_in_the_skip() {
        let fx = Fixture::new("skip-no-upstream");
        let d = fx.repo("unlinked");
        fx.remote(&d, "origin", "https://example.invalid/o/r.git");
        let repo = probe_at(&fx, &d);
        assert_eq!(
            repo.skip, "main has no upstream",
            "the display explanation names the branch whose upstream is missing"
        );
        assert_eq!(repo.skip_kind, RepoSkipKind::NoUpstream);
        assert_eq!(repo.publish_eligibility, PublishEligibility::Branch);
        wipe(fx.root());
    }

    #[test]
    fn a_repository_that_can_be_updated_has_an_empty_skip() {
        let fx = Fixture::new("skip-none");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        let r = probe_at(&fx, &down);

        assert_eq!(
            r.skip, "",
            "the sixth value, and the only one that means \"go ahead\""
        );
        assert!(
            r.can_update(),
            "the structured none category is exactly what can_update() reads"
        );
        assert_eq!(r.upstream, "origin/main", "a fresh clone tracks its origin");
        assert_eq!(r.upstream_local_ref, "refs/remotes/origin/main");
        assert_eq!(r.upstream_remote, "origin");
        assert_eq!(r.upstream_remote_ref, "refs/heads/main");
        assert_eq!(r.head_oid, fx.git(&down, &["rev-parse", "HEAD"]));
        assert_eq!(
            r.upstream_oid,
            fx.git(&down, &["rev-parse", "origin/main"]),
            "the current branch's exact upstream object rides out of the existing ref listing"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_remote_name_with_a_slash_keeps_its_exact_identity() {
        let fx = Fixture::new("slash-remote-name");
        let up = fx.repo("up");
        let wrong = fx.repo("wrong");
        let down = fx.clone_from(&up, "down");
        fx.remote(&down, "team", &wrong.display().to_string());
        // Written as config because Git 2.54's `remote add` refuses a name nested under an
        // existing remote's; older Git and hand-written config still produce this state.
        fx.git(
            &down,
            &[
                "config",
                "remote.team/origin.url",
                &up.display().to_string(),
            ],
        );
        fx.git(
            &down,
            &[
                "config",
                "remote.team/origin.fetch",
                "+refs/heads/*:refs/remotes/team/origin/*",
            ],
        );
        fx.git(&down, &["config", "branch.main.remote", "team/origin"]);
        fx.git(&down, &["config", "branch.main.merge", "refs/heads/main"]);
        fx.git(&down, &["fetch", "team/origin"]);

        let r = probe_at(&fx, &down);

        assert_eq!(
            r.upstream, "team/origin/main",
            "the display form is inherently ambiguous"
        );
        assert_eq!(r.upstream_local_ref, "refs/remotes/team/origin/main");
        assert_eq!(r.upstream_remote, "team/origin");
        assert_eq!(r.upstream_remote_ref, "refs/heads/main");
        assert_eq!(r.remote_url, up.display().to_string());
        wipe(fx.root());
    }

    /// The bug this file was changed for: a checkout copied from another machine trips git's
    /// `detected dubious ownership` guard, which is a plain exit 128 — the same code as "this
    /// is not a repository". `identify` answered `Option`, `resolve` flattened the `None`
    /// away, and the repository left the listing with no row, no count and no message, while
    /// VS Code beside it offered to trust the same folder. The fixture here fails identity for
    /// a portable reason instead of an ownership one; what is pinned is that a directory the
    /// walk nominated cannot leave the scan without saying why.
    #[test]
    fn a_repository_git_refuses_to_open_becomes_a_row_rather_than_leaving_the_scan() {
        let fx = Fixture::new("scan-refused");
        fx.repo("fine");
        fx.broken("refused");

        let found = super::scan(&[fx.root().to_path_buf()], 3, 2);

        let titles: Vec<&str> = found.repos.iter().map(|r| r.rel.as_str()).collect();
        assert_eq!(
            titles,
            vec!["fine", "refused"],
            "both are in the listing, and the refused one keeps its place in walk order"
        );
        let refused = &found.repos[1];
        assert!(
            refused.skip.starts_with("unreadable (") && refused.skip.ends_with(')'),
            "expected `unreadable (<git's reason>)`, got {:?} — the same skip a repository \
             that breaks between discovery and its status read already gets, so every surface \
             that can draw one draws this too",
            refused.skip
        );
        assert!(
            refused.skip.len() > "unreadable ()".len(),
            "and git's own words are inside it: {:?}. The reason is the whole point — \
             `dubious ownership` and `permission denied` send you to different places.",
            refused.skip
        );
        assert!(
            !refused.path.is_empty() && !refused.can_update(),
            "it is a real row with a real path, and no batch may act on it"
        );
        assert!(
            !refused.supports_branch_cleanup(),
            "nothing about it was read, so counting its merged branches would spend two more \
             git calls per scan to learn the same refusal"
        );
        assert_eq!(
            found.repos[0].skip, "no remote",
            "the readable one is untouched"
        );
        wipe(fx.root());
    }

    #[test]
    fn an_explicit_path_git_refuses_keeps_its_row_while_a_vanished_one_does_not() {
        let fx = Fixture::new("mapped-refused");
        let refused = fx.broken("refused");
        let gone = fx.root().join("never-existed");
        let paths = vec![refused.display().to_string(), gone.display().to_string()];

        let mapped = probe_paths_mapped(&paths, &[fx.root().to_path_buf()], 1);

        let kept = mapped[0].repo.as_ref().unwrap_or_else(|| {
            panic!(
                "the app re-probes by path after every scan, so this is what decides whether \
                 the row the scan just produced survives its first refresh. Drop it here and \
                 the repository appears once and is silently gone a second later — which is \
                 harder to make sense of than never having seen it."
            )
        });
        assert!(kept.skip.starts_with("unreadable ("), "{:?}", kept.skip);
        assert!(
            mapped[1].repo.is_none(),
            "a path with no .git on it is the other answer entirely: deleted, moved away, or \
             never a repository. Reporting that as unreadable would turn every stale --repo \
             into a permissions scare."
        );
        wipe(fx.root());
    }

    #[test]
    fn mapped_probes_retain_each_alias_while_sharing_the_resolved_repo() {
        let fx = Fixture::new("mapped-aliases");
        let repo = fx.repo("once");
        let subdir = repo.join("sub");
        std::fs::create_dir_all(&subdir).unwrap();
        let paths = vec![repo.display().to_string(), subdir.display().to_string()];

        let mapped = probe_paths_mapped(&paths, &[fx.root().to_path_buf()], 1);

        assert_eq!(mapped.len(), 2);
        assert_eq!(mapped[0].requested, paths[0]);
        assert_eq!(mapped[1].requested, paths[1]);
        assert_eq!(
            mapped[0].repo.as_ref().unwrap().path,
            mapped[1].repo.as_ref().unwrap().path
        );
        wipe(fx.root());
    }
}
