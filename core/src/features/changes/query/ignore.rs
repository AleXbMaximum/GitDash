//! What each repository itself says to leave alone (--ignore-paths).
//!
//! The file watcher has to know which paths are not worth reacting to, and until now it
//! carried a hand-written list of directory names — `node_modules`, `target`, `dist`,
//! `vendor` and so on. That list was wrong, and wrong in the dangerous direction: it ignored
//! by **name**, unconditionally, in every repository. Five repositories in one ordinary tree
//! track files under `dist/` or `vendor/`, and editing one of those changes what `git status`
//! says while the watcher silently threw the event away. The row simply never updated, with
//! nothing anywhere to suggest why.
//!
//! So the question is put to the only thing that can answer it correctly, which is each
//! repository's own ignore rules. `.gitignore` is the source of truth for "this does not
//! count as a change", it is per repository, it already exists, and the user maintains it
//! for exactly this purpose. Where the hand-written list said `dist` everywhere, git says
//! `dist` in one clone and not in another — and is right both times.
//!
//! `git status --porcelain=v2 --ignored` is what answers it, in one call per repository, and
//! it collapses whole ignored trees to a single directory entry rather than listing every
//! file inside. It is not cheap — walking into ignored directories to find their boundaries
//! costs roughly ten times a plain status on a large repository — which is why this is its
//! own command rather than a flag on the probe: the answer is needed when a watch is built,
//! and a watch is built only when the repository list changes.
//!
//! Read-only, and it holds to that in its failure direction as well. When git cannot answer,
//! the list comes back **empty** with the reason in `message`, which means the watcher
//! reacts to everything in that repository. Noisier, and correct. The opposite default —
//! falling back to a guess about what is probably build output — is the bug this module
//! exists to remove.

use crate::domain::repository::Repo;
use crate::git;
use crate::support::json::{self, Obj};
use crate::support::pool;
use std::path::Path;

/// One repository's ignore rules, as git applies them.
///
/// Also the wire shape: the JSON is written from these fields and ts-rs exports
/// `app/src/client/generated/engine/IgnoreList.ts` from the same declaration.
#[derive(Default)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct IgnoreList {
    pub path: String,
    pub rel: String,
    /// Repository-relative paths git ignores, spelled as git spells them — a directory keeps
    /// its trailing `/`, and a whole ignored tree appears once as that directory rather than
    /// as every file beneath it.
    pub ignored: Vec<String>,
    /// Why there is no answer; empty when the list means what it says.
    ///
    /// An empty `ignored` is ambiguous on its own — a repository that ignores nothing and a
    /// repository git could not be asked about look identical — so the reason travels with
    /// it. Whoever reads this can tell "nothing is ignored" from "nothing is known".
    pub message: String,
}

impl IgnoreList {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .arr("ignored", &self.ignored)
            .s("message", &self.message)
            .done()
    }
}

/// Ask each of these repositories what it ignores.
pub fn list(repos: &[Repo], jobs: usize) -> Vec<IgnoreList> {
    pool::map(repos, jobs, one)
}

fn one(repo: &Repo) -> IgnoreList {
    let mut out = IgnoreList {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
        ..Default::default()
    };

    // `matching` rather than the `traditional` that a bare `--ignored` selects, and the
    // difference is worth more than it looks. traditional collapses a directory whose
    // contents are *entirely* ignored into one entry, and deciding that means walking into
    // every candidate: 356ms on a large repository against 29ms here, twelve times the cost
    // for a shorter answer. matching simply reports what the ignore patterns match, which is
    // exactly the question being asked.
    //
    // The obvious cheaper option is a trap. `ls-files --others --ignored --directory` runs in
    // a fifth of the time and is **wrong**: `--directory` collapses any directory whose whole
    // content is listed, so a directory holding one ignored subdirectory and some ordinary
    // untracked files comes back as ignored in full. Treating that as the ignore list would
    // silently drop real changes — the precise bug this module exists to remove. Verified
    // against `git check-ignore`, which is the authority on the question.
    // `--untracked-files=normal` is not a preference, it is what stops somebody's own config
    // from breaking this. With `status.showUntrackedFiles=no` set, asking for ignored entries
    // is refused outright — `fatal: Unsupported combination of ignored and untracked-files
    // arguments` — and the repository would come back with no rules at all. Stating it on the
    // command line overrides the config, and costs nothing measurable (29.0ms against 29.4ms
    // on the largest repository to hand).
    let st = git::command::run(
        Path::new(&repo.path),
        &[
            "status",
            "--porcelain=v2",
            "--ignored=matching",
            "--untracked-files=normal",
        ],
    );
    if !st.ok() {
        let why = st.err_reason();
        out.message = if why.trim().is_empty() {
            "git could not report what this repository ignores".to_string()
        } else {
            why
        };
        return out;
    }

    // porcelain v2 marks an ignored entry with `! ` and nothing else does, so no other line
    // kind can be confused for one.
    out.ignored = st
        .lines()
        .filter_map(|l| l.strip_prefix("! "))
        .map(str::to_string)
        .collect();
    out
}

/// Render a list of these as the JSON array the interface reads.
pub fn to_json_array(lists: &[IgnoreList]) -> String {
    let items: Vec<String> = lists.iter().map(IgnoreList::to_json).collect();
    json::raw_array(&items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// Fixture git, deliberately **not** `git::command::run` — that is code under test, and a bug in
    /// it would make the fixture and the answer agree on the same wrong thing.
    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .unwrap_or_else(|e| panic!("could not run git {args:?}: {e}"));
        assert!(
            out.status.success(),
            "fixture setup must never fail: git {args:?}"
        );
    }

    fn fixture(tag: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("gitdash-ignore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main", "."]);
        git(&root, &["config", "user.email", "t@t"]);
        git(&root, &["config", "user.name", "t"]);
        root
    }

    fn probe(root: &Path) -> Vec<String> {
        let repo = Repo {
            path: root.display().to_string(),
            ..Default::default()
        };
        let out = one(&repo);
        assert_eq!(out.message, "", "the fixture must be answerable");
        out.ignored
    }

    /// A directory holding nothing but ignored content is **not itself ignored**, and saying
    /// it is would silently drop every change made in it afterwards.
    ///
    /// This is the exact shape that made `--ignored` (its default, `traditional`) unusable
    /// here. traditional collapses `a/b/c` into one entry the moment everything beneath `a`
    /// is ignored, and a real repository hit it: `.gitignore` held `logs/`, the tree held
    /// `tmp/rt/logs/`, and the answer came back `tmp/`. Create `tmp/notes.txt` after that and
    /// git reports it while the watcher, told `tmp/` was ignored, would not. `matching`
    /// reports what the patterns match and nothing else.
    #[test]
    fn a_directory_is_not_ignored_merely_because_all_of_its_contents_are() {
        let root = fixture("collapse");
        std::fs::write(root.join(".gitignore"), "logs/\n").unwrap();
        std::fs::create_dir_all(root.join("tmp/rt/logs")).unwrap();
        std::fs::write(root.join("tmp/rt/logs/run.txt"), "x").unwrap();
        git(&root, &["add", "--", ".gitignore"]);
        git(&root, &["commit", "-qm", "init"]);

        let ignored = probe(&root);
        assert!(
            ignored.iter().any(|p| p.contains("logs")),
            "the directory the pattern actually matches has to be reported: {ignored:?}"
        );
        assert!(
            !ignored.iter().any(|p| p == "tmp/" || p == "tmp"),
            "tmp/ matches no pattern and must not be reported as ignored: {ignored:?}"
        );
    }

    /// A repository that tracks a file under a name another repository would ignore. The
    /// answer has to come from *this* repository, which is the whole reason the list is not
    /// hardcoded.
    #[test]
    fn a_tracked_directory_is_never_reported_even_when_its_name_looks_like_build_output() {
        let root = fixture("tracked");
        std::fs::write(root.join(".gitignore"), "node_modules/\n").unwrap();
        for d in ["dist", "vendor", "node_modules"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
            std::fs::write(root.join(d).join("f.js"), "x").unwrap();
        }
        git(
            &root,
            &["add", "--", ".gitignore", "dist/f.js", "vendor/f.js"],
        );
        git(&root, &["commit", "-qm", "init"]);

        let ignored = probe(&root);
        assert!(
            ignored.iter().any(|p| p.starts_with("node_modules")),
            "what this repository does ignore must be reported: {ignored:?}"
        );
        for tracked in ["dist", "vendor"] {
            assert!(
                !ignored.iter().any(|p| p.trim_end_matches('/') == tracked),
                "{tracked} is tracked here, so changes to it change git status: {ignored:?}"
            );
        }
    }

    /// The watcher treats a reported `dist/` as covering everything beneath it, and that
    /// shortcut is only sound while git refuses to re-include a file under an excluded
    /// parent. It does refuse — `build/` followed by `!build/keep.txt` leaves `keep.txt`
    /// ignored — so one directory entry really does stand for its whole subtree.
    ///
    /// Pinned here rather than left as folklore: if this ever changed, the watcher would
    /// start dropping changes to the re-included file with nothing to say why, and the
    /// reasoning behind `owner()` in `shared/adapters/src/watcher/path_match.rs` would be
    /// silently wrong.
    #[test]
    fn rules_cannot_reinclude_a_file_under_an_excluded_directory() {
        let root = fixture("reinclude");
        std::fs::write(root.join(".gitignore"), "build/\n!build/keep.txt\n").unwrap();
        std::fs::create_dir_all(root.join("build")).unwrap();
        std::fs::write(root.join("build/keep.txt"), "x").unwrap();
        std::fs::write(root.join("build/other.txt"), "y").unwrap();
        git(&root, &["add", "--", ".gitignore"]);
        git(&root, &["commit", "-qm", "init"]);

        let ignored = probe(&root);
        assert!(
            ignored.iter().any(|p| p.trim_end_matches('/') == "build"),
            "the whole directory is the answer, which is what makes a prefix test enough: {ignored:?}"
        );
        // git itself is the authority on the re-inclusion, so ask it rather than inferring
        let out = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["check-ignore", "-q", "--", "build/keep.txt"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git re-included a file under an excluded parent; the watcher's prefix test would \
             now drop a real change to build/keep.txt"
        );
    }

    /// Somebody's own `status.showUntrackedFiles=no` must not be able to switch this off.
    /// Without the explicit `--untracked-files=normal`, git refuses the combination and the
    /// repository comes back with no rules at all — reported rather than silent, but every
    /// ignored directory in it would start waking the watcher.
    #[test]
    fn a_users_own_status_config_cannot_take_the_rules_away() {
        let root = fixture("cfg");
        std::fs::write(root.join(".gitignore"), "build/\n").unwrap();
        std::fs::create_dir_all(root.join("build")).unwrap();
        std::fs::write(root.join("build/out.js"), "x").unwrap();
        git(&root, &["add", "--", ".gitignore"]);
        git(&root, &["commit", "-qm", "init"]);
        git(&root, &["config", "status.showUntrackedFiles", "no"]);

        let ignored = probe(&root);
        assert!(
            ignored.iter().any(|p| p.starts_with("build")),
            "the rules must survive a hostile status config: {ignored:?}"
        );
    }

    /// Rules do not only live in `.gitignore`. Parsing that file alone would miss these, and
    /// the difference is invisible until somebody's excluded directory starts reporting.
    #[test]
    fn rules_from_info_exclude_are_honoured_as_well() {
        let root = fixture("exclude");
        std::fs::write(root.join(".gitignore"), "").unwrap();
        std::fs::write(root.join(".git/info/exclude"), "secret/\n").unwrap();
        std::fs::create_dir_all(root.join("secret")).unwrap();
        std::fs::write(root.join("secret/k.txt"), "x").unwrap();
        git(&root, &["add", "--", ".gitignore"]);
        git(&root, &["commit", "-qm", "init"]);

        let ignored = probe(&root);
        assert!(
            ignored.iter().any(|p| p.starts_with("secret")),
            "an .git/info/exclude rule is as binding as a .gitignore one: {ignored:?}"
        );
    }
}
