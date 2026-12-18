//! Which repositories a manifest can describe, and which it must leave out.
//!
//! Pure policy: no git process, no filesystem. Everything here is a judgement about what a
//! restore on another machine could actually rebuild.

use crate::domain::manifest::{Entry, Manifest, Worktree};
use crate::domain::repository::Repo;
use std::collections::HashMap;
use std::path::{Component, Path};

/// How many repositories a manifest left out, and for which of the six reasons.
#[derive(Default, PartialEq, Eq, Debug)]
pub struct Skipped {
    pub unreadable: usize,
    pub no_remote: usize,
    pub orphan_worktree: usize,
    pub outside: usize,
    pub other_root: usize,
    /// Each by name with its reason, not only counted: the remedy is renaming that one
    /// folder, and a count alone would not say which.
    pub unwritable: Vec<(String, &'static str)>,
}

/// Why a manifest path cannot place anything under the root, or `None` when it can.
///
/// Restore puts a line at `root.join(rel)`, so a path is acceptable only as a chain of
/// ordinary names: `..` climbs out of the root, and a root or drive prefix replaces it. A
/// leading `./` is refused rather than stripped — export never writes one, and a line that
/// restores to a spelling other than its own would make the dry run name one path and the
/// result another.
pub fn placement_error(rel: &str) -> Option<&'static str> {
    if rel.is_empty() {
        return Some("the path is empty");
    }
    for part in Path::new(rel).components() {
        match part {
            Component::Normal(_) => {}
            Component::ParentDir => return Some("the path leaves the root through .."),
            Component::RootDir | Component::Prefix(_) => {
                return Some("the path is absolute, so it would leave the root")
            }
            Component::CurDir => {
                return Some("the path starts with ./; write it relative to the root without it")
            }
        }
    }
    None
}

/// Why a line holding these columns would not parse back to them, or `None` when it would.
///
/// The format cannot change — older GitDash builds read it, and `#worktree` lines exist only
/// because they read as comments to those builds — so a value the parser would trim, split
/// or take for a comment is left out of the file instead of being written wrong.
fn unwritable(rel: &str, rest: &[&str], first_column: bool) -> Option<&'static str> {
    let cell = |c: &str| c.contains(['\t', '\r', '\n']) || c.trim() != c;
    if rel.contains(['\t', '\r', '\n']) {
        return Some("its path contains a tab or line break, which would split the line");
    }
    if rel.trim() != rel {
        return Some("its path starts or ends with whitespace, which restore would trim away");
    }
    if first_column && rel.starts_with('#') {
        return Some("its path starts with #, so restore would read the line as a comment");
    }
    if let Some(reason) = placement_error(rel) {
        return Some(reason);
    }
    if rest.iter().any(|c| cell(c)) {
        return Some(
            "its remote address or branch contains a tab, line break or surrounding whitespace",
        );
    }
    None
}

/// A parsed manifest with every line that names a place outside the root taken out, each
/// returned with its reason so restore can report it as failed.
///
/// One pass right after parsing, so the dry run and the real run read the same survivors and
/// neither `clone` nor `worktree add` ever sees a path that leaves the root.
pub fn restorable(found: Manifest) -> (Manifest, Vec<(String, String)>) {
    let mut refused = Vec::new();
    let mut out = Manifest::default();
    for e in found.repos {
        match placement_error(&e.rel) {
            Some(reason) => refused.push((e.rel, reason.to_string())),
            None => out.repos.push(e),
        }
    }
    for w in found.worktrees {
        if let Some(reason) = placement_error(&w.rel) {
            refused.push((w.rel, reason.to_string()));
        } else if let Some(reason) = placement_error(&w.main_rel) {
            refused.push((w.rel, format!("its repository {}: {reason}", w.main_rel)));
        } else {
            out.worktrees.push(w);
        }
    }
    (out, refused)
}

/// What a set of repositories contributes to a manifest, and what it cannot.
///
/// Five kinds never make it in, and only the first is a defect anybody can fix:
///   · Those Git would not open. Nothing about them was ever read, so their empty `remote_url`
///     is an absence of knowledge rather than an absence of a remote — counting it as "no
///     remote" would send the reader looking for a missing address on a repository whose real
///     problem is that GitDash cannot see inside it at all.
///   · Those without a remote — no address exists that could bring them back
///   · Linked worktrees **whose main repository is not itself in this manifest**. A work tree
///     is not a clone — it carries no url of its own — so it is written as a work-tree line
///     naming the repository to add it to, and restored with `git worktree add` once that
///     repository is back. With no line for the main there is nothing to add it to, and
///     cloning it as an ordinary repository would only yield a duplicate copy.
///   · Those no folder covers, whose `rel` is therefore an absolute path. Restore places a
///     clone at `root.join(rel)`, and joining an absolute path throws the root away — so such
///     a line would rebuild the repository at that same absolute path on a machine where it
///     means something else entirely. Reachable through `--repo`, which is not confined to
///     the folders, and through a folder that is itself a repository.
///   · Those whose `rel` was measured from a root other than `primary`. A manifest describes
///     **one** tree: the header names it, `rel` is relative to it and restore rebuilds under
///     it. `rel_of` in fleet probing titles each repository against whichever root fits it
///     closest, so with several configured a `rel` can mean nothing under the first — the clone
///     would land in the wrong tree, and two repositories sharing a relative path under
///     different roots would claim one destination between them (restore leaves an existing
///     path alone, so the second would simply vanish). Giving the other root its own run
///     yields its own manifest.
///
///   · Those a line cannot hold: a value the parser would read back differently (see
///     `unwritable`), or a path restore would refuse to place (see `placement_error`).
///     These are named one by one in `Skipped::unwritable`.
///
/// The fourth test is the round trip itself rather than "is the repository under `primary`":
/// roots may nest, and one under both `~/Code` and `~/Code/Work` is under the first while its
/// `rel` comes from the second. It compares paths rather than strings because the two spellings
/// have different origins — the toplevel comes from git (`D:/Code/foo`) and the root from argv
/// (`D:\Code`), and only a component-wise comparison sees those as the same place.
///
/// It sits beside the format rather than in the export use case so all four rules can be
/// tested without a git tree, and so the one place that decides what a manifest may contain is
/// the feature that owns manifests. Each is a silent
/// omission by design — the manifest stays machine-readable and the count goes to stderr — so
/// a rule that stopped firing would be discovered on the machine it was meant to rebuild.
pub fn from_repos(repos: &[Repo], primary: &Path) -> (Manifest, Skipped) {
    let mut skipped = Skipped::default();
    let mut out = Manifest::default();

    // Where a line would place this repository, and whether that place means anything. Both
    // kinds of line need the same answer, because restore rebuilds a work tree under the root
    // exactly as it rebuilds a clone.
    let placeable = |r: &Repo, skipped: &mut Skipped| {
        if Path::new(&r.rel).is_absolute() {
            skipped.outside += 1;
            return false;
        }
        if primary.join(&r.rel) != Path::new(&r.path) {
            skipped.other_root += 1;
            return false;
        }
        true
    };
    let writable =
        |rel: &str, rest: &[&str], first_column: bool, skipped: &mut Skipped| match unwritable(
            rel,
            rest,
            first_column,
        ) {
            Some(reason) => {
                skipped.unwritable.push((rel.to_string(), reason));
                false
            }
            None => true,
        };

    // Repositories first, because the work-tree pass needs to know which of them made it in:
    // a line naming one that is not here would fail at restore rather than being read.
    let mut rel_of: HashMap<&str, &str> = HashMap::new();
    for r in repos.iter().filter(|r| !r.worktree) {
        // Ahead of the remote test, because an unreadable repository fails that one too and
        // the diagnosis it deserves is the more specific of the two.
        if r.is_unreadable() {
            skipped.unreadable += 1;
            continue;
        }
        if r.remote_url.is_empty() {
            skipped.no_remote += 1;
            continue;
        }
        if !placeable(r, &mut skipped)
            || !writable(&r.rel, &[&r.remote_url, &r.branch], true, &mut skipped)
        {
            continue;
        }
        rel_of.insert(r.path.as_str(), r.rel.as_str());
        out.repos.push(Entry {
            rel: r.rel.clone(),
            url: r.remote_url.clone(),
            branch: r.branch.clone(),
        });
    }

    for r in repos.iter().filter(|r| r.worktree) {
        if !placeable(r, &mut skipped) {
            continue;
        }
        let Some(main_rel) = rel_of.get(r.main_path.as_str()) else {
            skipped.orphan_worktree += 1;
            continue;
        };
        // A detached work tree carries the literal "HEAD" in `branch`, which is not a
        // branch to check out. Empty restores it detached, which is what it was.
        let branch = if r.branch == "HEAD" {
            ""
        } else {
            r.branch.as_str()
        };
        if !writable(&r.rel, &[main_rel, branch], false, &mut skipped) {
            continue;
        }
        out.worktrees.push(Worktree {
            rel: r.rel.clone(),
            main_rel: (*main_rel).to_string(),
            branch: branch.to_string(),
        });
    }

    out.repos.sort_by(|a, b| a.rel.cmp(&b.rel));
    out.worktrees.sort_by(|a, b| a.rel.cmp(&b.rel));
    (out, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repository::{Repo, RepoSkipKind};
    use crate::features::manifest::model::tsv as manifest_format;
    use std::path::PathBuf;

    /// An absolute directory spelled the way the platform spells one. Nothing is created:
    /// `from_repos` is a pure function and never looks at the disk.
    fn root(name: &str) -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            format!(r"C:\{name}")
        } else {
            format!("/{name}")
        })
    }

    /// A repository as a scan produces one — `path` is where it is and `rel` is how it was
    /// titled. The two are set together because a manifest line is exactly the claim that
    /// `root.join(rel)` is `path`; a fixture able to set one without the other could assert
    /// that claim held while the pair it was made of never existed.
    fn under(root: &Path, rel: &str, url: &str) -> Repo {
        Repo {
            path: root.join(rel).display().to_string(),
            rel: rel.to_string(),
            remote_url: url.to_string(),
            ..Repo::default()
        }
    }

    #[test]
    fn a_repository_with_no_remote_cannot_be_written_down() {
        let code = root("Code");
        let (found, skipped) = from_repos(
            &[under(&code, "a", ""), under(&code, "b", "git@h:o/b.git")],
            &code,
        );
        assert_eq!(found.repos.len(), 1);
        assert_eq!(
            skipped,
            Skipped {
                no_remote: 1,
                ..Skipped::default()
            },
            "a manifest line is an address to clone from, and a repository that has none \
             cannot be brought back by one. It is counted so the run can say so rather than \
             quietly writing a shorter file than the tree it was pointed at."
        );
    }

    #[test]
    fn a_repository_git_would_not_open_is_not_reported_as_one_with_no_remote() {
        let code = root("Code");
        let mut refused = under(&code, "a", "");
        refused.skip =
            Repo::skip_unreadable("detected dubious ownership in repository at 'C:/Code/a'");
        refused.skip_kind = RepoSkipKind::Unreadable;

        let (found, skipped) = from_repos(&[refused, under(&code, "b", "git@h:o/b.git")], &code);

        assert!(found.repos.iter().all(|e| e.rel == "b"));
        assert_eq!(
            skipped,
            Skipped {
                unreadable: 1,
                ..Skipped::default()
            },
            "its `remote_url` is empty because nothing about it was ever read, not because it \
             has no remote. Counted as `no_remote` the line would send somebody looking for a \
             missing address on a repository whose actual problem is that git will not open it."
        );
    }

    #[test]
    fn a_linked_worktree_is_written_as_a_work_tree_line_not_as_a_clone() {
        let code = root("Code");
        let main = under(&code, "main", "git@h:o/x.git");
        let mut wt = under(&code, "main-side", "git@h:o/x.git");
        wt.worktree = true;
        wt.main_path = main.path.clone();
        wt.branch = "side".into();

        let (found, skipped) = from_repos(&[wt, main], &code);
        assert_eq!(
            found
                .repos
                .iter()
                .map(|e| e.rel.as_str())
                .collect::<Vec<_>>(),
            vec!["main"],
            "a linked worktree shares its .git with the main checkout, so cloning it as an \
             ordinary repository would restore a second copy of the same history rather than \
             the worktree"
        );
        assert_eq!(
            found
                .worktrees
                .iter()
                .map(|w| (w.rel.as_str(), w.main_rel.as_str(), w.branch.as_str()))
                .collect::<Vec<_>>(),
            vec![("main-side", "main", "side")],
            "it is restored with `git worktree add` into the repository named here, which is \
             why the line carries that repository's rel rather than a url of its own"
        );
        assert_eq!(
            skipped,
            Skipped::default(),
            "nothing was left out: {skipped:?}"
        );
    }

    #[test]
    fn a_worktree_whose_repository_is_not_in_the_manifest_is_left_out() {
        let code = root("Code");
        // Its main has no remote, so it never reaches the file — and a work-tree line naming
        // a repository that is not there would fail at restore instead of being read.
        let main = under(&code, "main", "");
        let mut wt = under(&code, "main-side", "");
        wt.worktree = true;
        wt.main_path = main.path.clone();

        let (found, skipped) = from_repos(&[wt, main], &code);
        assert!(
            found.worktrees.is_empty(),
            "there is nothing here to add it to"
        );
        assert_eq!(
            skipped,
            Skipped {
                no_remote: 1,
                orphan_worktree: 1,
                ..Skipped::default()
            }
        );
    }

    #[test]
    fn a_detached_worktree_is_recorded_without_a_branch() {
        let code = root("Code");
        let main = under(&code, "main", "git@h:o/x.git");
        let mut wt = under(&code, "main-poke", "git@h:o/x.git");
        wt.worktree = true;
        wt.main_path = main.path.clone();
        // What probe writes for a detached HEAD, and it is not a branch to check out
        wt.branch = "HEAD".into();

        let (found, _) = from_repos(&[wt, main], &code);
        assert_eq!(
            found.worktrees[0].branch, "",
            "`HEAD` is the literal probe reports for a detached tree. Written into the line, \
             restore would ask git to check out a branch by that name"
        );
    }

    #[test]
    fn a_repository_no_folder_covers_never_reaches_the_manifest() {
        let outside = root("elsewhere").join("x");
        // rel_of falls back to the absolute path when no root covers the repository, so both
        // columns hold the same spelling here
        let stray = Repo {
            path: outside.display().to_string(),
            rel: outside.display().to_string(),
            remote_url: "git@h:o/x.git".to_string(),
            ..Repo::default()
        };
        let (found, skipped) = from_repos(&[stray], &root("Code"));
        assert!(
            found.repos.is_empty(),
            "`rel` is where restore puts the clone, as `root.join(rel)` — and joining an \
             absolute path throws the root away, so this line would rebuild the repository at \
             that same absolute path on a machine where it means something else entirely. \
             --repo is not confined to the folders, which is how one gets here."
        );
        assert_eq!(
            skipped,
            Skipped {
                outside: 1,
                ..Skipped::default()
            },
            "counted as outside rather than as another root's: the absolute test comes first \
             because it is the more specific diagnosis, and the two send the reader to \
             different remedies"
        );
    }

    #[test]
    fn a_repository_titled_against_a_second_root_is_left_out_rather_than_misplaced() {
        let code = root("Code");
        let work = root("Work");
        let (found, skipped) = from_repos(
            &[
                under(&code, "a", "git@h:o/a.git"),
                under(&work, "b", "git@h:o/b.git"),
            ],
            &code,
        );

        assert_eq!(
            found
                .repos
                .iter()
                .map(|e| e.rel.as_str())
                .collect::<Vec<_>>(),
            vec!["a"],
            "a row is titled against whichever root fits it closest, so `b` reads relative to \
             the second one. Restore builds every clone under the first root alone — write \
             that line down and the repository comes back in the wrong tree."
        );
        assert_eq!(
            skipped,
            Skipped {
                other_root: 1,
                ..Skipped::default()
            }
        );
    }

    #[test]
    fn two_roots_holding_the_same_relative_path_cannot_both_claim_one_destination() {
        let code = root("Code");
        let work = root("Work");
        let (found, skipped) = from_repos(
            &[
                under(&code, "thing", "git@h:o/code-thing.git"),
                under(&work, "thing", "git@h:o/work-thing.git"),
            ],
            &code,
        );

        assert_eq!(
            found
                .repos
                .iter()
                .map(|e| e.url.as_str())
                .collect::<Vec<_>>(),
            vec!["git@h:o/code-thing.git"],
            "both would spell their `rel` as `thing`, and restore leaves a path that already \
             exists alone — so the second line would clone nothing and say nothing, and the \
             repository would be discovered missing on the machine the manifest was for"
        );
        assert_eq!(
            skipped,
            Skipped {
                other_root: 1,
                ..Skipped::default()
            }
        );
    }

    #[test]
    fn a_nested_root_is_caught_even_though_the_repository_does_sit_under_the_first() {
        let code = root("Code");
        // roots ~/Code and ~/Code/Work, repository under both: rel_of takes the longest match
        let nested = Repo {
            path: code.join("Work").join("thing").display().to_string(),
            rel: "thing".to_string(),
            remote_url: "git@h:o/t.git".to_string(),
            ..Repo::default()
        };
        let (found, skipped) = from_repos(&[nested], &code);

        assert!(
            found.repos.is_empty(),
            "this is why the test is the round trip and not `is it under the first root`. It \
             is under it — and `Code/thing` is still not where it lives."
        );
        assert_eq!(
            skipped,
            Skipped {
                other_root: 1,
                ..Skipped::default()
            }
        );
    }

    #[test]
    fn a_toplevel_and_a_root_spelled_differently_are_still_the_same_place() {
        let code = root("Code");
        let git_spelling = Repo {
            // `git rev-parse --show-toplevel` answers D:/Code/a where argv said D:\Code. On a
            // platform with one separator the replace is a no-op and this is the plain case.
            path: code.join("a").display().to_string().replace('\\', "/"),
            rel: "a".to_string(),
            remote_url: "git@h:o/a.git".to_string(),
            ..Repo::default()
        };
        let (found, skipped) = from_repos(&[git_spelling], &code);

        assert_eq!(
            found.repos.len(),
            1,
            "compared as paths, not as strings: {skipped:?}"
        );
        assert_eq!(
            skipped,
            Skipped::default(),
            "the two spellings have different origins — the toplevel comes from git and the \
             root from argv — and a string comparison would drop every repository on the \
             machine where those disagree"
        );
    }

    #[test]
    fn the_manifest_is_sorted_however_the_repositories_arrived() {
        let code = root("Code");
        let (found, _) = from_repos(
            &[
                under(&code, "c", "git@h:o/c.git"),
                under(&code, "a", "git@h:o/a.git"),
                under(&code, "b", "git@h:o/b.git"),
            ],
            &code,
        );
        assert_eq!(
            found
                .repos
                .iter()
                .map(|e| e.rel.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"],
            "a scan arrives sorted but --repo arrives in whatever order the caller assembled \
             its argv. Without this, re-exporting the same workspace would diff as a \
             whole-file rewrite — and a manifest is a file people keep in version control."
        );
    }

    #[test]
    fn every_column_survives_a_round_trip_through_the_manifest() {
        let code = root("Code");
        let (found, _) = from_repos(
            &[Repo {
                branch: "main".to_string(),
                ..under(
                    &code,
                    "Financial/AtlasMaps",
                    "git@github.com:ExampleOrg/AtlasMaps.git",
                )
            }],
            &code,
        );
        let back = manifest_format::parse(&manifest_format::render(&found, "/Users/x/Code"));
        assert_eq!(back.repos.len(), 1);
        assert_eq!(back.repos[0].rel, "Financial/AtlasMaps");
        assert_eq!(back.repos[0].url, "git@github.com:ExampleOrg/AtlasMaps.git");
        assert_eq!(
            back.repos[0].branch, "main",
            "render and parse are the two halves of one format, and nothing else in this \
             crate reads TSV. A column that silently stopped surviving the trip would be \
             found on the machine the manifest was written for."
        );
    }

    type Lines = (Vec<(String, String, String)>, Vec<(String, String, String)>);

    fn lines(m: &Manifest) -> Lines {
        (
            m.repos
                .iter()
                .map(|e| (e.rel.clone(), e.url.clone(), e.branch.clone()))
                .collect(),
            m.worktrees
                .iter()
                .map(|w| (w.rel.clone(), w.main_rel.clone(), w.branch.clone()))
                .collect(),
        )
    }

    #[test]
    fn a_path_the_parser_would_misread_is_named_and_left_out() {
        let code = root("Code");
        let (found, skipped) = from_repos(
            &[
                under(&code, "src/#notes", "git@h:o/n.git"),
                under(&code, "#notes", "git@h:o/n.git"),
                under(&code, " lead", "git@h:o/l.git"),
                under(&code, "a\tb", "git@h:o/t.git"),
                under(&code, "line\nbreak", "git@h:o/t.git"),
                under(&code, "fine", "git@h:o/f.git"),
            ],
            &code,
        );
        assert_eq!(
            found
                .repos
                .iter()
                .map(|e| e.rel.as_str())
                .collect::<Vec<_>>(),
            vec!["fine", "src/#notes"],
            "a # inside the path is harmless; only a line that starts with one is a comment"
        );
        let named: Vec<&str> = skipped.unwritable.iter().map(|(r, _)| r.as_str()).collect();
        assert_eq!(named, vec!["#notes", " lead", "a\tb", "line\nbreak"]);
        assert!(skipped.unwritable[0].1.contains("comment"));
        assert!(skipped.unwritable[1].1.contains("whitespace"));
        assert!(skipped.unwritable[2].1.contains("tab"));
    }

    #[test]
    fn whatever_export_writes_parse_reads_back_unchanged() {
        // Deterministic pseudo-random paths over the characters the format is sensitive to.
        // No dependency for property testing exists here, so a small LCG stands in for one.
        let alphabet = ['a', 'b', '#', ' ', '\t', '\n', '\r', '/', '.', 'é'];
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as usize) % n
        };
        let code = root("Code");
        let mut written = 0;
        for _ in 0..400 {
            let mut repos = Vec::new();
            for i in 0..6 {
                let len = 1 + next(6);
                let rel: String = (0..len).map(|_| alphabet[next(alphabet.len())]).collect();
                let url = if next(4) == 0 {
                    format!(" git@h:o/{i}.git")
                } else {
                    format!("git@h:o/{i}.git")
                };
                let mut repo = under(&code, &format!("{rel}{i}"), &url);
                repo.branch = "main".into();
                if next(3) == 0 && !repos.is_empty() {
                    let main: &Repo = &repos[0];
                    repo.worktree = true;
                    repo.main_path = main.path.clone();
                }
                repos.push(repo);
            }
            let (found, _) = from_repos(&repos, &code);
            written += found.repos.len() + found.worktrees.len();
            let back = manifest_format::parse(&manifest_format::render(&found, "/Code"));
            assert_eq!(lines(&back), lines(&found));
            let (restorable_back, refused) = restorable(back);
            assert!(
                refused.is_empty(),
                "export wrote a line restore refuses: {refused:?}"
            );
            assert_eq!(lines(&restorable_back), lines(&found));
        }
        assert!(
            written > 100,
            "the generator must exercise writable lines too: {written}"
        );
    }

    #[test]
    fn a_manifest_line_outside_the_root_is_refused_and_the_rest_survive() {
        let text = "../escaped/evil\tgit@h:o/e.git\tmain\n\
                    /abs/evil\tgit@h:o/a.git\tmain\n\
                    ./dot\tgit@h:o/d.git\tmain\n\
                    a/../../b\tgit@h:o/b.git\tmain\n\
                    ok/repo\tgit@h:o/ok.git\tmain\n\
                    #worktree\t../wt\tok/repo\tside\n\
                    #worktree\tok-side\t../elsewhere\tside\n\
                    #worktree\tok-good\tok/repo\tside\n";
        let (kept, refused) = restorable(manifest_format::parse(text));
        assert_eq!(
            lines(&kept),
            (
                vec![(
                    "ok/repo".to_string(),
                    "git@h:o/ok.git".to_string(),
                    "main".to_string()
                )],
                vec![(
                    "ok-good".to_string(),
                    "ok/repo".to_string(),
                    "side".to_string()
                )],
            )
        );
        let rels: Vec<&str> = refused.iter().map(|(r, _)| r.as_str()).collect();
        assert_eq!(
            rels,
            vec![
                "../escaped/evil",
                "/abs/evil",
                "./dot",
                "a/../../b",
                "../wt",
                "ok-side"
            ]
        );
        assert!(refused[0].1.contains("leaves the root"), "{refused:?}");
        assert!(refused[1].1.contains("absolute"), "{refused:?}");
        assert!(refused[5].1.contains("../elsewhere"), "{refused:?}");
    }

    #[test]
    fn a_drive_or_share_prefix_is_absolute_where_it_means_one() {
        if cfg!(windows) {
            for rel in [
                r"C:\evil",
                r"C:evil",
                r"\\server\share\evil",
                r"a\..\..\evil",
            ] {
                assert!(placement_error(rel).is_some(), "{rel}");
            }
        }
        assert_eq!(placement_error("Financial/AtlasMaps"), None);
    }
}
