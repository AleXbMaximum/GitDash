//! Find every git repository in a directory tree.
//!
//! The semantics line up with the `find -maxdepth N \( ...prune... \) -prune -o -name
//! .git -print0 -prune` this replaced: on matching .git, record its parent directory and
//! do not descend into it, but **do** carry on into the repository's other subdirectories
//! — that is the only way submodules and repos nested inside repos get found. Symlinks
//! are not followed, matching find's default.

use std::fs;
use std::path::{Path, PathBuf};

/// No repository you care about lives in these directories, so prune them outright and
/// avoid walking tens of thousands of files
const PRUNE: [&str; 16] = [
    "node_modules",
    ".venv",
    "venv",
    "vendor",
    "Pods",
    "DerivedData",
    ".build",
    ".next",
    "dist",
    "target",
    ".terraform",
    // macOS. These only come into play when the root is pointed at $HOME or at a volume
    // root, which is exactly what somebody does on their first run before narrowing it
    // down — and ~/Library alone holds hundreds of thousands of files with no repository
    // among them. Xcode's DerivedData is already covered above.
    "Library",
    ".Trash",
    ".Spotlight-V100",
    ".fseventsd",
    ".TemporaryItems",
];

/// Whether `dir` is a `.claude/worktrees` folder, where Claude keeps its agents' checkouts.
/// Each is a linked work tree of the repository around it, which still counts it and lists it
/// under Details ▸ Work trees, so the walk does not enter the folder and a probe marks what is
/// inside it.
pub(crate) fn agent_checkouts(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == "worktrees")
        && dir
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == ".claude")
}

/// What one walk found, and what it declined or failed to look at.
pub struct Found {
    pub repos: Vec<PathBuf>,
    /// Directories reached at the depth limit and never examined.
    ///
    /// Counted because "Looking in ~/Code" plus a list is a completeness claim, and a
    /// repository excluded by the depth limit is worse than a hidden row: no count anywhere
    /// admits it exists. One number is enough to stop the claim being silent.
    pub deeper: usize,
    /// Directories below the root that could not be listed, each with the reason.
    ///
    /// The same completeness claim and the same failure of it: a directory that cannot be
    /// read is indistinguishable from an empty one, so a repository inside it is missing from
    /// the listing and from every count. Named rather than counted, because unlike the depth
    /// limit the remedy is particular to the directory.
    ///
    /// The root itself is excluded: it is opened and judged before the walk starts, where the
    /// message can name the folder the person chose rather than one they have never heard of.
    pub unreadable: Vec<(PathBuf, String)>,
}

pub fn discover(root: &Path, max_depth: usize) -> Found {
    let mut found = Vec::new();
    let mut deeper = 0usize;
    let mut unreadable = Vec::new();
    // The flag says whether a repository was already found on the way here. A directory
    // under one is that repository's own source tree, not a place another repository might
    // be hiding — counting it would report `src`, `tests` and `docs` as folders the scan
    // declined, which on an ordinary tree is hundreds of them and warns about nothing.
    let mut stack = vec![(root.to_path_buf(), 0usize, false)];

    while let Some((dir, depth, inside_repo)) = stack.pop() {
        // The limit decides before the directory is read, not once per entry inside it.
        // Identical results — at the boundary every entry was skipped, so nothing was ever
        // pushed — and it turns the wasted read_dir into exactly one count per directory
        // reached and left unexamined.
        if depth >= max_depth {
            if !inside_repo {
                deeper += 1;
            }
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                // Depth 0 is the root, which `main` opens and reports on before any scan
                // starts; saying it twice in different words would only compete with the
                // message that can explain it. Everything below it is a directory this walk
                // was asked to look inside and could not.
                if depth > 0 {
                    unreadable.push((dir, error.to_string()));
                }
                continue;
            }
        };

        // Sort before pushing so the same tree always scans in the same order — reports
        // need to be diffable as-is
        let mut names: Vec<_> = entries.flatten().collect();
        names.sort_by_key(|e| e.file_name());

        let mut subdirs = Vec::new();
        let mut hit = false;
        for entry in names {
            let raw = entry.file_name();
            let name = raw.to_string_lossy();
            if name == ".git" {
                // .git may be a directory (an ordinary repo) or a file (worktree / submodule)
                hit = true;
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            if !ft.is_dir() || PRUNE.contains(&name.as_ref()) {
                continue;
            }
            let path = entry.path();
            if agent_checkouts(&path) {
                continue;
            }
            subdirs.push(path);
        }
        if hit {
            found.push(dir);
        }
        // Push in reverse so popping yields lexicographic order
        for s in subdirs.into_iter().rev() {
            stack.push((s, depth + 1, inside_repo || hit));
        }
    }
    // read_dir order is the filesystem's, and one walk pops directories off a stack rather
    // than in tree order — reports have to be diffable as they stand.
    unreadable.sort();
    Found {
        repos: found,
        deeper,
        unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tag` is the calling test's own name. One test binary runs every test as a thread of
    /// one process, so the pid alone separates concurrent `cargo test` runs and nothing
    /// else — the tag is what keeps two tests in the same run out of each other's tree.
    fn tmproot(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gitdash-discover-{tag}-{}", std::process::id()));
        // Wipe on the way in, not only on the way out: a test that panicked last run left
        // its tree behind, and inheriting it would be a silent false result.
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// Results as root-relative, slash-joined names, with "." for the root itself.
    ///
    /// Never compare `PathBuf`s as strings: on Windows the same directory spells itself
    /// `C:\x` here and `C:/x` there, and a test that fails on the separator teaches people
    /// to distrust the suite.
    fn rels(root: &Path, found: &[PathBuf]) -> Vec<String> {
        found
            .iter()
            .map(|p| {
                let r = p.strip_prefix(root).unwrap_or(p);
                let parts: Vec<_> = r
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                if parts.is_empty() {
                    ".".to_string()
                } else {
                    parts.join("/")
                }
            })
            .collect()
    }

    /// An ordinary repository: `.git` is a directory.
    fn repo_dir(root: &Path, rel: &str) {
        fs::create_dir_all(root.join(rel).join(".git")).unwrap();
    }

    /// The worktree / submodule shape: `.git` is a **file** holding a gitdir: pointer.
    fn repo_file(root: &Path, rel: &str) {
        let d = root.join(rel);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(".git"), "gitdir: /somewhere/else\n").unwrap();
    }

    #[test]
    fn a_repository_past_the_depth_limit_is_counted_rather_than_silently_absent() {
        let root = tmproot("depth-report");
        fs::create_dir_all(root.join("a/b/c/.git")).unwrap();

        let shallow = discover(&root, 2);
        assert!(shallow.repos.is_empty(), "too shallow to find it");
        assert_eq!(shallow.deeper, 1, "exactly the one folder it stopped at");

        let deep = discover(&root, 4);
        assert_eq!(deep.repos.len(), 1, "deep enough to find it");
        assert_eq!(deep.deeper, 0, "and nothing was left unexamined");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_repositorys_own_deep_source_tree_is_not_reported_as_unexamined() {
        // The count answers "might a repository be hiding down there". Inside a repository
        // already listed the answer is no — those are its own folders. Counting them made
        // an ordinary tree report hundreds: 371 on the author's own ~/Code, a permanent
        // warning about nothing.
        let root = tmproot("depth-inside-repo");
        fs::create_dir_all(root.join("project/.git")).unwrap();
        fs::create_dir_all(root.join("project/a/b/c/d/e")).unwrap();

        let found = discover(&root, 3);
        assert_eq!(found.repos.len(), 1, "the repository itself is found");
        assert_eq!(
            found.deeper, 0,
            "its own source tree is not a place another repository might be"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dot_git_directory_marks_its_parent_as_a_repository() {
        let root = tmproot("dotgit-dir");
        repo_dir(&root, "a");
        assert_eq!(
            rels(&root, &discover(&root, 3).repos),
            vec!["a"],
            "the ordinary case: what gets recorded is the directory *containing* .git, never \
             the .git itself"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dot_git_file_marks_its_parent_just_like_a_directory() {
        let root = tmproot("dotgit-file");
        repo_file(&root, "w");
        assert_eq!(
            rels(&root, &discover(&root, 3).repos),
            vec!["w"],
            "linked worktrees and submodules keep a .git *file*, not a directory. The name \
             check runs before file_type() for exactly this reason; move it after and every \
             worktree and submodule on the machine goes invisible at once."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_repository_at_the_root_needs_a_max_depth_of_one() {
        let root = tmproot("depth-root");
        repo_dir(&root, "");
        assert!(
            discover(&root, 0).repos.is_empty(),
            "max_depth counts the entries examined, not the directories descended: the guard \
             sits inside the entry loop and ahead of the .git check, so depth 0 looks at \
             nothing at all — not even the root's own .git"
        );
        assert_eq!(
            rels(&root, &discover(&root, 1).repos),
            vec!["."],
            "one is the smallest depth that can see anything, and what it sees first is the \
             root itself"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_repo_one_level_down_needs_a_max_depth_of_two() {
        let root = tmproot("depth-one");
        repo_dir(&root, "a");
        assert!(
            discover(&root, 1).repos.is_empty(),
            "depth 1 examines the root's entries and finds the directory `a`, but it never \
             looks *inside* a, so a's .git is never reached"
        );
        assert_eq!(
            rels(&root, &discover(&root, 2).repos),
            vec!["a"],
            "a repository d levels below the root needs max_depth >= d + 1. Get this off by \
             one and --max-depth 3 quietly stops finding the third level, which reads as \
             'those repos are gone' rather than as a bug."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_name_in_the_prune_list_is_actually_pruned() {
        let root = tmproot("prune-all");
        // Driven off PRUNE itself, so a twelfth entry is covered the day it is added.
        for name in PRUNE {
            repo_dir(&root, &format!("{name}/inner"));
        }
        let found = rels(&root, &discover(&root, 6).repos);
        assert!(
            found.is_empty(),
            "each of the {} prune entries is load-bearing — these leaked through: {found:?}. \
             Pruning is what keeps a scan from walking tens of thousands of vendored files.",
            PRUNE.len()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pruning_is_exact_name_equality_not_a_prefix() {
        let root = tmproot("prune-exact");
        repo_dir(&root, "node_modules_of_mine");
        repo_dir(&root, "my-dist");
        repo_dir(&root, "distant");
        let found = rels(&root, &discover(&root, 3).repos);
        assert_eq!(
            found,
            vec!["distant", "my-dist", "node_modules_of_mine"],
            "PRUNE is whole-name equality. Relax it to a prefix or substring match and real \
             repositories start disappearing for the crime of being called `distant`."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_directory_named_like_a_prune_entry_is_still_scanned_when_it_is_the_root() {
        let root = tmproot("prune-is-root");
        let target = root.join("target");
        fs::create_dir_all(target.join(".git")).unwrap();
        assert_eq!(
            rels(&target, &discover(&target, 1).repos),
            vec!["."],
            "prune filters *children*. The root is whatever the user pointed at, and refusing \
             to scan a checkout that happens to be named `target` would be a silent \
             no-results run with nothing to explain it."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn subdirectories_come_back_in_lexicographic_order() {
        let root = tmproot("order");
        // Created out of order on purpose — the sort, not the creation, decides the result.
        for name in ["c", "a", "b"] {
            repo_dir(&root, name);
        }
        assert_eq!(
            rels(&root, &discover(&root, 2).repos),
            vec!["a", "b", "c"],
            "entries are sorted before being pushed, and pushed in reverse so they pop \
             ascending. Reports have to be diffable as they stand; an unstable order turns \
             every rescan into a fake diff."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_repository_nested_inside_a_repository_is_also_found() {
        let root = tmproot("nested");
        repo_dir(&root, "p");
        repo_dir(&root, "p/sub");
        assert_eq!(
            rels(&root, &discover(&root, 4).repos),
            vec!["p", "p/sub"],
            "descending into a hit is the only way submodules and vendored checkouts are \
             found. Stop recursing once a repository matches and every submodule in the tree \
             vanishes from the listing."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn claude_agent_checkouts_are_skipped_and_nothing_else_under_either_name() {
        let root = tmproot("agent-checkouts");
        repo_dir(&root, "p");
        repo_file(&root, "p/.claude/worktrees/agent");
        repo_dir(&root, "p/.claude/skills/kit");
        repo_file(&root, "elsewhere/worktrees/w");
        assert_eq!(
            rels(&root, &discover(&root, 6).repos),
            vec!["elsewhere/worktrees/w", "p", "p/.claude/skills/kit"],
            "only the `.claude/worktrees` pair is an agent's; a skill cloned under .claude and a \
             folder of the user's own named worktrees are still repositories"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_root_that_is_not_a_directory_yields_nothing_rather_than_panicking() {
        let root = tmproot("bad-root");
        let file = root.join("a-file");
        fs::write(&file, "not a directory\n").unwrap();
        let as_file = discover(&file, 3);
        assert!(
            as_file.repos.is_empty(),
            "read_dir failing is a `continue`, never an error and never a panic. The whole \
             crate is panic-free and a bad --root must not be the thing that changes that."
        );
        assert!(
            as_file.unreadable.is_empty(),
            "and the root is not named among the folders that could not be read: main opens \
             every root before the walk starts and reports on it there, where the message can \
             say `Root directory does not exist` about a folder the person actually chose"
        );
        assert!(
            discover(&root.join("no-such-directory"), 3)
                .repos
                .is_empty(),
            "a root that does not exist takes the same path as one that cannot be read"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// `#[cfg(unix)]` rather than `#[ignore]`: on Windows the read-only attribute does not
    /// stop `read_dir` at all, so making this fail would take an ACL edit. An ignored test
    /// would be a lie — `--ignored` could not run it either.
    #[test]
    #[cfg(unix)]
    fn an_unreadable_subtree_is_named_rather_than_passed_over_as_an_empty_one() {
        use std::os::unix::fs::PermissionsExt;
        let root = tmproot("unreadable");
        repo_dir(&root, "locked/inner");
        repo_dir(&root, "readable");
        let locked = root.join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

        let walked = discover(&root, 4);
        let found = rels(&root, &walked.repos);

        // Restore before asserting, or a failure leaves an undeletable tree behind.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            found,
            vec!["readable"],
            "the repository under it cannot be reached"
        );
        assert_eq!(
            walked.unreadable.iter().map(|(p, _)| p).collect::<Vec<_>>(),
            vec![&locked],
            "and the folder that hid it is named. An unreadable subtree is otherwise \
             indistinguishable from an empty one: the repository inside is missing from the \
             listing and from every count, with nothing anywhere admitting it might be there."
        );
        assert!(
            !walked.unreadable[0].1.trim().is_empty(),
            "carrying the reason the filesystem gave, because that is what decides the remedy"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// `#[cfg(unix)]` because creating a symlink on Windows needs
    /// SeCreateSymbolicLinkPrivilege — Administrator or Developer Mode.
    #[test]
    #[cfg(unix)]
    fn a_symlink_to_a_directory_is_not_followed() {
        let root = tmproot("symlink-dir");
        repo_dir(&root, "real/x");
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        assert_eq!(
            rels(&root, &discover(&root, 4).repos),
            vec!["real/x"],
            "file_type() does not traverse, so a symlink to a directory fails !is_dir() and \
             is dropped — matching find's default. Follow them and one repository shows up \
             twice under two names, or the walk loops forever on a cycle."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    #[cfg(unix)]
    fn a_symlink_named_dot_git_still_marks_its_parent() {
        let root = tmproot("symlink-dotgit");
        let elsewhere = root.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        let s = root.join("s");
        fs::create_dir_all(&s).unwrap();
        std::os::unix::fs::symlink(&elsewhere, s.join(".git")).unwrap();
        assert_eq!(
            rels(&root, &discover(&root, 3).repos),
            vec!["s"],
            "the name check precedes file_type(), so a .git symlink counts as a candidate. \
             discover only nominates; probe is what decides whether git agrees it is a \
             repository."
        );
        let _ = fs::remove_dir_all(&root);
    }
}
