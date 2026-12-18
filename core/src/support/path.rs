//! Home directory and path expansion. Each of the three platforms follows its own
//! convention — don't force a ~/Library onto Windows.

use std::path::PathBuf;

pub fn home() -> PathBuf {
    #[cfg(windows)]
    let key = "USERPROFILE";
    #[cfg(not(windows))]
    let key = "HOME";
    std::env::var_os(key)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Expand a leading ~ into the home directory
pub fn expand_tilde(p: &str) -> PathBuf {
    if p == "~" {
        return home();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        return home().join(rest);
    }
    // Windows users type backslashes: ~\Code has to be recognised too
    #[cfg(windows)]
    if let Some(rest) = p.strip_prefix("~\\") {
        return home().join(rest);
    }
    PathBuf::from(p)
}

/// Strip the verbatim prefix that canonicalize brings back on Windows.
///
/// `C:\Users\x\Code`.canonicalize() returns `\\?\C:\Users\x\Code`, while the toplevel
/// git prints is `C:/Users/x/Code` — the two spellings are **not equal** at the Path
/// component level, so every strip_prefix misses, each repo's `rel` degrades into an
/// absolute path, and the GUI's grouping, search and display names all go wrong with
/// it. canonicalize on macOS/Linux adds no prefix and is returned as-is.
pub fn simplify(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.display().to_string();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p
}

/// Resolve `.` and `..` lexically, without touching the filesystem.
///
/// A path containing neither is returned **byte-for-byte as it came in** — that fast path is
/// load-bearing, not an optimisation. Rebuilding a path re-joins its components with the
/// platform separator, and on Windows that respells git's `D:/Code/foo` as `D:\Code\foo`;
/// the two compare equal as `Path`s (component-wise) but not as the strings the interface
/// matches by. Only a path that actually needs resolving pays that price, and such a path
/// was assembled by us out of mixed origins in the first place.
///
/// Lexical on purpose: `a/b/../c` is read as `a/c` without asking whether `b` is a symlink.
/// The inputs are rev-parse's own directory answers, which git prints relative to the
/// directory it ran in — resolving them any other way would need the filesystem, and
/// `canonicalize` changes spellings this crate is required to preserve (see `simplify`).
pub fn normalize(p: PathBuf) -> PathBuf {
    use std::path::Component;
    if !p
        .components()
        .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return p;
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                // A normal component above: `..` cancels it.
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                // At the root, `..` stays put — `/..` is `/`.
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                // Nothing above, or already a kept `..`: a relative path's leading parents
                // cannot be resolved away, only carried (`../../x` must not collapse to `x`).
                _ => out.push(".."),
            },
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Log directory
pub fn log_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("GITDASH_LOG_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Logs/GitDash")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(home)
            .join("GitDash\\logs")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/state"))
            .join("gitdash")
    }
}

#[cfg(test)]
mod tests {
    use super::normalize;
    use std::path::PathBuf;

    /// The subdirectory shape that motivated the function: rev-parse run below the toplevel
    /// answers `--git-common-dir` with a relative path, and joining it produces exactly this.
    #[test]
    fn parent_components_cancel_the_directories_above_them() {
        assert_eq!(
            normalize(PathBuf::from("/top/deep/sub/../../.git")),
            PathBuf::from("/top/.git"),
            "left unresolved, this compares unequal to the absolute /top/.git git printed \
             for --git-dir — PathBuf equality never resolves `..` — and identify() then \
             calls the main checkout a linked worktree of itself"
        );
        assert_eq!(normalize(PathBuf::from("/a/./b/.")), PathBuf::from("/a/b"));
    }

    /// The fast path is a contract, not an optimisation: rebuilding re-joins components with
    /// the platform separator, and on Windows that would respell git's `D:/Code/foo` as
    /// `D:\Code\foo` — equal as Paths, unequal as the strings the interface pairs rows by.
    #[test]
    fn a_path_with_nothing_to_resolve_comes_back_byte_for_byte() {
        let p = PathBuf::from("D:/Code/foo/.git");
        assert_eq!(normalize(p.clone()).as_os_str(), p.as_os_str());
    }

    #[test]
    fn parents_at_the_root_stay_at_the_root() {
        assert_eq!(
            normalize(PathBuf::from("/../x")),
            PathBuf::from("/x"),
            "`/..` is `/` — popping the root off would hand back a relative path that names \
             somewhere else entirely"
        );
    }

    #[test]
    fn a_relative_path_keeps_the_parents_it_cannot_resolve() {
        assert_eq!(
            normalize(PathBuf::from("../../x")),
            PathBuf::from("../../x"),
            "leading `..` on a relative path has nothing to cancel; collapsing it to `x` \
             would point at a sibling instead of an aunt"
        );
        assert_eq!(normalize(PathBuf::from("a/../../b")), PathBuf::from("../b"));
    }
}
