//! Normalize filesystem paths, assign each event to its repository, and apply that
//! repository's own ignore rules.
//!
//! Matching is deliberately kept out of the notify adapter itself: paths arrive in a different
//! spelling from the engine on Windows, nested repositories need longest-prefix ownership,
//! and an ignored file is a property of its repository rather than of its directory name.

use std::borrow::Cow;

/// The one path rule not taken from a repository's own ignore file, and the reason it can be
/// stated here safely.
///
/// `.git` is outside the work tree, so `.gitignore` has nothing to say about anything in it
/// and no amount of asking git will produce this. `objects/` is content-addressed storage:
/// an object is written once under the hash of its own contents and never modified. Nothing
/// that adds objects **only** adds objects — a commit moves `HEAD` and `refs/`, a fetch moves
/// `refs/remotes/`, a stash writes `refs/stash`, and every one of those is watched. So
/// skipping this cannot hide a state change; it can only skip the megabytes of loose objects
/// a single fetch writes on its way.
///
/// That is the whole of the hardcoded filtering, deliberately. What used to live here was a
/// list of eighteen directory *names* — `dist`, `vendor`, `target` and the like — applied
/// unconditionally to every repository, and it was silently wrong: five repositories in one
/// ordinary tree track files under `dist/` or `vendor/`, so editing a tracked file changed
/// `git status` while the event was thrown away and the row never updated. Guessing which
/// names are build output is not something this layer can do correctly, because the answer
/// differs per repository. It asks instead — see the engine's
/// `features::changes::query::ignore`.
///
/// Spelled with the platform's own separator because it is tested against the **raw** path,
/// before normalising — the point is to reject a fetch's loose objects without paying for a
/// copy of every one of their paths.
#[cfg(windows)]
const GIT_OBJECTS: &str = r"\.git\objects\";
#[cfg(not(windows))]
const GIT_OBJECTS: &str = "/.git/objects/";

/// Where the second kind of ignore rule lives. Matched against the normalised path, so it is
/// spelled with `/` on both platforms.
const GIT_INFO: &str = "/.git/info/";

/// A watched repository, prepared for matching.
pub(crate) struct Watched {
    /// Normalised repository path, for prefix matching
    pub(crate) key: String,
    /// The spelling reported back to the UI, exactly as the engine gave it
    pub(crate) original: String,
    /// This repository's ignore list, each entry normalised and made absolute so that a path
    /// straight off the watcher can be tested against it without rebuilding anything
    pub(crate) ignored: Vec<String>,
}

impl Watched {
    pub(crate) fn new(path: String, ignored: Vec<String>) -> Self {
        let key = normalize(&path).into_owned();
        // Made absolute here, once, rather than on every event: git reports its ignore
        // entries relative to the repository, and what arrives from the watcher is an
        // absolute path.
        let ignored = ignored
            .iter()
            .map(|rel| normalize(&format!("{path}/{rel}")).into_owned())
            .collect();
        Self {
            key,
            original: path,
            ignored,
        }
    }

    pub(crate) fn identity(&self) -> String {
        format!("{}\u{0}{}", self.key, self.ignored.join("\u{0}"))
    }
}

/// Normalise into a comparable form.
///
/// On Windows this is mandatory: the engine's `path` comes from `git rev-parse
/// --show-toplevel` and reads `D:/Code/foo` (forward slashes), while the watcher reports
/// `D:\Code\foo\src\lib.rs` (backslashes). Without unifying them the prefix never matches,
/// and the symptom is "watching is on, but the list never updates". Those filesystems are
/// case-insensitive too, so the spelling is folded as well.
///
/// Everywhere else it borrows rather than copying, because there is nothing to change: `/`
/// is already the only separator, and a backslash is an ordinary character in a filename —
/// rewriting it would invent a segment boundary the path does not have.
pub(crate) fn normalize(p: &str) -> Cow<'_, str> {
    #[cfg(windows)]
    {
        Cow::Owned(p.replace('\\', "/").to_lowercase())
    }
    #[cfg(not(windows))]
    {
        Cow::Borrowed(p)
    }
}

/// Whether `path` is `prefix` itself or something beneath it.
///
/// The byte after the prefix has to be the separator, or `…/foo` would claim `…/foobar`.
/// Tested in place rather than by building `{prefix}/` to compare against, which allocated
/// once per candidate for every path examined. A prefix that already ends in `/` — which is
/// how git spells a directory — matches on the first test alone.
fn under(path: &str, prefix: &str) -> bool {
    path.starts_with(prefix)
        && (path.len() == prefix.len()
            || prefix.ends_with('/')
            || path.as_bytes()[prefix.len()] == b'/')
}

/// Which repository this path belongs to, and whether that repository wants to hear about it.
///
/// The ignore test is per repository and comes from git, so the same `dist/` is skipped in a
/// clone that ignores it and reported in a clone that tracks it. `known` is sorted by length
/// descending, so the first match is the longest prefix and therefore the right owner.
///
/// **Why a prefix test is enough.** git reports an ignored directory as one entry, `dist/`,
/// and this treats that as covering everything beneath it. That is sound rather than
/// convenient: git cannot re-include a file whose parent directory is excluded, so a
/// `.gitignore` reading `build/` followed by `!build/keep.txt` still leaves `keep.txt`
/// ignored — there is no path under an excluded directory that git would report as changed.
/// The engine's `rules_cannot_reinclude_a_file_under_an_excluded_directory` test pins that
/// down, because the day it stops holding this becomes an under-report.
pub(crate) fn owner(known: &[Watched], normalized: &str) -> Option<String> {
    let repo = known.iter().find(|w| under(normalized, &w.key))?;
    if repo.ignored.iter().any(|ig| under(normalized, ig)) {
        return None;
    }
    Some(repo.original.clone())
}

/// Which repository this path sits in, whether or not that repository ignores it.
///
/// Separate from `owner` because one caller has to see past the ignore list: an edit to a
/// `.gitignore` matters precisely when the current list is about to become wrong, and a
/// `.gitignore` is quite capable of ignoring itself.
pub(crate) fn home(known: &[Watched], normalized: &str) -> Option<String> {
    known
        .iter()
        .find(|w| under(normalized, &w.key))
        .map(|w| w.original.clone())
}

pub(crate) fn is_git_object(raw: &str) -> bool {
    raw.contains(GIT_OBJECTS)
}

/// Whether this path is a file that defines ignore rules.
///
/// `.gitignore` at any depth, and `.git/info/exclude`. A global `core.excludesFile` is out of
/// reach — it lives outside the repository and outside the watch — so a change to that one is
/// only picked up by the next scan; it is also the rarest of the three by a wide margin.
pub(crate) fn defines_rules(raw: &str) -> bool {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or("");
    name == ".gitignore" || (name == "exclude" && raw.contains(GIT_INFO))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watched(path: &str, ignored: &[&str]) -> Watched {
        Watched::new(
            path.to_string(),
            ignored.iter().map(|path| (*path).to_string()).collect(),
        )
    }

    /// Sorted the way `watch_start` sorts, so the longest prefix is found first.
    fn known(mut list: Vec<Watched>) -> Vec<Watched> {
        list.sort_by_key(|item| std::cmp::Reverse(item.key.len()));
        list
    }

    #[test]
    fn a_prefix_only_matches_at_a_separator() {
        assert!(under("/a/b/c.txt", "/a/b"));
        assert!(under("/a/b", "/a/b"), "the directory itself counts");
        assert!(
            !under("/a/bcd/e.txt", "/a/b"),
            "/a/b must not claim /a/bcd — the byte after the prefix has to be the separator"
        );
    }

    /// git spells a directory with a trailing slash, and that spelling has to match the
    /// directory's contents without a second separator being demanded.
    #[test]
    fn a_git_style_directory_prefix_covers_what_is_under_it() {
        assert!(under("/r/node_modules/pkg/index.js", "/r/node_modules/"));
        assert!(!under("/r/node_modules_old/x", "/r/node_modules/"));
    }

    #[test]
    fn the_longest_matching_repository_owns_the_path() {
        let list = known(vec![
            watched("/code/outer", &[]),
            watched("/code/outer/inner", &[]),
        ]);
        assert_eq!(
            owner(&list, "/code/outer/inner/f.rs").as_deref(),
            Some("/code/outer/inner")
        );
        assert_eq!(
            owner(&list, "/code/outer/f.rs").as_deref(),
            Some("/code/outer")
        );
    }

    /// The ignore list is per repository, which is the whole point: the same `dist/` is
    /// skipped in a clone that ignores it and reported in a clone that tracks it.
    #[test]
    fn each_repository_is_judged_by_its_own_ignore_list() {
        let list = known(vec![
            watched("/code/ignores", &["dist/"]),
            watched("/code/tracks", &[]),
        ]);
        assert_eq!(owner(&list, "/code/ignores/dist/app.js"), None);
        assert_eq!(
            owner(&list, "/code/tracks/dist/app.js").as_deref(),
            Some("/code/tracks"),
            "a repository that tracks dist/ must still hear about it"
        );
    }

    #[test]
    fn a_path_belonging_to_no_watched_repository_is_nobody_s() {
        let list = known(vec![watched("/code/repo", &[])]);
        assert_eq!(owner(&list, "/code/elsewhere/f.rs"), None);
        assert_eq!(home(&list, "/code/elsewhere/f.rs"), None);
    }

    /// `home` exists precisely so a `.gitignore` that ignores itself is still noticed.
    #[test]
    fn home_sees_past_the_ignore_list_where_owner_does_not() {
        let list = known(vec![watched("/code/r", &[".gitignore"])]);
        assert_eq!(owner(&list, "/code/r/.gitignore"), None);
        assert_eq!(
            home(&list, "/code/r/.gitignore").as_deref(),
            Some("/code/r"),
            "an edit to the rules matters even when the rules exclude the file stating them"
        );
    }

    #[test]
    fn the_files_that_define_ignore_rules_are_recognised() {
        assert!(defines_rules("/code/r/.gitignore"));
        assert!(
            defines_rules("/code/r/deep/nested/.gitignore"),
            ".gitignore at any depth"
        );
        assert!(defines_rules("/code/r/.git/info/exclude"));
    }

    #[test]
    fn something_merely_named_like_them_is_not_mistaken_for_one() {
        assert!(!defines_rules("/code/r/foo.gitignore"));
        assert!(!defines_rules("/code/r/.gitignore.bak"));
        assert!(
            !defines_rules("/code/r/src/exclude"),
            "only .git/info/exclude defines rules; an ordinary file named exclude does not"
        );
        assert!(!defines_rules("/code/r/.gitattributes"));
    }
}
