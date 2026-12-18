//! Find a repository path by name — for the shell's `cd`.
//!
//! The engine knows every repository under the tree, yet had no way at all to hand one of
//! their paths to a shell. `--path foo` fills that in: print the matching paths, closest
//! match first, one per line.
//!
//! Ranking rather than filtering, because what the shell side wants is **one** answer:
//!     gd() { local d; d=$(gitdash --path "$1" | head -1) && cd "$d"; }
//! Whatever comes first has to be "this is almost certainly where you meant to go". So
//! `atlas` must yield AtlasMaps before some repository whose path merely happens to contain
//! atlas.
//!
//! No regex support. This crate's [dependencies] is empty, and hand-writing a regex engine
//! for the sake of `[M.*]` is not worth it; the two wildcards `*` and `?` cover the real
//! use case (`AutoCommit/*`).

use crate::domain::repository::Repo;

/// Lower scores rank higher
fn score(repo: &Repo, needle: &str) -> Option<u8> {
    let rel = repo.rel.to_lowercase();
    let leaf = rel.rsplit('/').next().unwrap_or(&rel).to_string();
    let remote = repo.remote.to_lowercase();
    // A remote repository name often differs from the local folder name, and both have to
    // be searchable
    let remote_leaf = remote.rsplit('/').next().unwrap_or(&remote).to_string();

    if leaf == needle || remote_leaf == needle {
        Some(0)
    } else if leaf.starts_with(needle) || remote_leaf.starts_with(needle) {
        Some(1)
    } else if leaf.contains(needle) || remote_leaf.contains(needle) {
        Some(2)
    } else if rel.contains(needle) {
        Some(3)
    } else if remote.contains(needle) {
        Some(4)
    } else {
        None
    }
}

/// `*` matches any length, `?` matches a single character.
///
/// Iteration plus backtracking, not recursion — a recursive implementation blows up
/// exponentially on patterns like `a*a*a*a*b`, and the input here is whatever a user typed
/// off the cuff, so there is no reason to assume it is gentle.
fn glob(pat: &[u8], s: &[u8]) -> bool {
    let (mut p, mut i) = (0usize, 0usize);
    // star = where the last `*` sits in the pattern, mark = how far that `*` has consumed
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while i < s.len() {
        if p < pat.len() && (pat[p] == b'?' || pat[p] == s[i]) {
            p += 1;
            i += 1;
        } else if p < pat.len() && pat[p] == b'*' {
            star = p;
            mark = i;
            p += 1;
        } else if star != usize::MAX {
            // Stuck: fall back to the last `*`, let it consume one more character and retry
            p = star + 1;
            mark += 1;
            i = mark;
        } else {
            return false;
        }
    }
    // Whatever remains at the tail of the pattern can only be `*`
    pat[p..].iter().all(|c| *c == b'*')
}

/// The matching repository paths, closest match first.
pub fn locate<'a>(repos: &'a [Repo], pattern: &str) -> Vec<&'a Repo> {
    let needle = pattern.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }

    // With wildcards the semantics are entirely different: that is an exact match on shape,
    // where "how close" means nothing, so results are not ranked and come out in scan order
    // (lexicographic)
    if needle.contains('*') || needle.contains('?') {
        let pat = needle.as_bytes();
        return repos
            .iter()
            .filter(|r| {
                let rel = r.rel.to_lowercase();
                let leaf = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                glob(pat, leaf.as_bytes()) || glob(pat, rel.as_bytes())
            })
            .collect();
    }

    let mut hits: Vec<(u8, &Repo)> = repos
        .iter()
        .filter_map(|r| score(r, &needle).map(|s| (s, r)))
        .collect();
    // Ties break on rel, so the same tree always prints in the same order
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.rel.cmp(&b.1.rel)));
    hits.into_iter().map(|(_, r)| r).collect()
}
