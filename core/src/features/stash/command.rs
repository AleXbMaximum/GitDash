//! Stash management.
//!
//! There used to be nothing but a count of "how many", which you could see but not act on.
//! The sibling query now unfolds the stack; this side allows apply /
//! pop / drop.
//!
//! drop is the one operation in this tool that genuinely loses data (stashed changes live
//! on no branch, and once deleted they are gone), so it demands an explicit --stash-index
//! and does not accept "drop the top of the stack by default".

use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    List,
    Push,
    Apply,
    Pop,
    Drop,
    /// git stash clear: every entry at once. The one spelling that can lose more than one
    /// stash, so its dry-run and result always carry the exact count.
    Clear,
}

impl Action {
    pub fn parse(s: &str) -> Option<Action> {
        match s {
            "list" => Some(Action::List),
            "push" | "save" => Some(Action::Push),
            "apply" => Some(Action::Apply),
            "pop" => Some(Action::Pop),
            "drop" => Some(Action::Drop),
            "clear" => Some(Action::Clear),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opts {
    pub action: Action,
    /// Which entry. None means unspecified — apply/pop default to the top of the stack,
    /// while drop refuses to run
    pub index: Option<usize>,
    /// The target entry's commit sha (as given by --stash list). Indices drift — between
    /// listing and actually acting, one round of --auto-stash pull can push an entry onto
    /// the top and shift every index down. Given a sha, the entry is relocated by it and
    /// its identity is pinned.
    pub sha: Option<String>,
    pub message: Option<String>,
    pub include_untracked: bool,
    /// git stash push --staged: put away only what the index holds, leaving unstaged and
    /// untracked work in place. Mutually exclusive with include_untracked — the parser
    /// refuses the pair before it gets here.
    pub staged: bool,
    /// For clear: the full commit ids the caller showed, top of the stack first. Clear is
    /// the one action no sha pins, so a list reviewed in one repository could otherwise
    /// confirm wiping another's. `None` keeps the unguarded `git stash clear`.
    pub expected: Option<Vec<String>>,
}

/// `--expected-stashes`: comma-separated full commit ids, top of the stack first. An empty
/// value is an empty stack, which is what a UI that listed nothing would send. Full ids only,
/// because a prefix that matched today could match a different entry tomorrow.
pub fn parse_expected(list: &str) -> Result<Vec<String>, String> {
    if list.trim().is_empty() {
        return Ok(Vec::new());
    }
    list.split(',')
        .map(|sha| {
            let sha = sha.trim().to_lowercase();
            if matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                Ok(sha)
            } else {
                Err(format!(
                    "--expected-stashes takes full commit ids from --stash list, separated by commas: {sha:?} is not one"
                ))
            }
        })
        .collect()
}

/// Which entry this apply / pop / drop will land on, or why it cannot land at all.
///
/// **The dry run and the real run must share this one function.** Writing one of each has
/// already gone wrong once: the `-n` dry run honoured only --stash-index and said "this
/// will be refused", while the real run located the entry by --stash-sha and deleted that
/// stash permanently — landing squarely on the intersection of two promises, that a dry
/// run may not lie and that a sha pins identity.
pub fn resolve(dir: &Path, opts: &Opts) -> Result<String, String> {
    if opts.action == Action::Drop && opts.index.is_none() && opts.sha.is_none() {
        return Err(
            "--stash drop needs an explicit --stash-index (add --stash-sha from --stash list to pin the exact entry)"
                .into(),
        );
    }
    // Given a sha, relocate the entry to its index *now*. Not found = that entry is gone
    // (popped, or the stack was disturbed), and refusing beats deleting the wrong thing by
    // a stale index — dropped changes live on no branch, and there is no second chance.
    let Some(want) = &opts.sha else {
        return Ok(format!("stash@{{{}}}", opts.index.unwrap_or(0)));
    };
    let want = want.trim().to_lowercase();
    if want.len() < 6 {
        return Err("--stash-sha needs at least 6 hex characters".into());
    }
    git::command::run(dir, &["stash", "list", "--format=%gd%x09%H"])
        .lines()
        .find_map(|l| {
            let (gd, sha) = l.split_once('\t')?;
            sha.to_lowercase()
                .starts_with(&want)
                .then(|| gd.to_string())
        })
        .ok_or_else(|| {
            format!("No stash matching {want} — the stash stack has changed since you listed it")
        })
}

/// Whether the entry we located is still the one that was named in the first place.
///
/// resolve turned the sha into an index, but an index is a **position**, not an identity:
/// between lookup and execution, another process's auto-stash cleanup can shift the whole
/// stack up by one. Checking the sha once more before acting closes that window.
fn still_the_one(dir: &Path, name: &str, opts: &Opts) -> Result<(), String> {
    let Some(want) = &opts.sha else { return Ok(()) };
    let want = want.trim().to_lowercase();
    let now = git::command::run(dir, &["rev-parse", "--verify", "-q", name])
        .text()
        .to_lowercase();
    if now.starts_with(&want) {
        Ok(())
    } else {
        Err(format!(
            "{name} is no longer the entry you asked for — the stash stack changed mid-operation, nothing was touched"
        ))
    }
}

/// What the real path would do, in the words the dry run shows.
///
/// Beside `mutate` and going through the same `resolve`, which is the point: when the preview
/// had its own copy of the wording it once said "this will be refused" while the real run
/// deleted the stash. Not pure — `resolve` shells out to name the entry — which is exactly why
/// it must be the same call.
///
/// `List` cannot reach the dry-run block (the use case returns before it), but the arm is
/// explicit rather than falling into `drop`, which is the one action that loses data.
pub fn describe(dir: &Path, opts: &Opts) -> Result<String, String> {
    if opts.action == Action::Push {
        return Ok(if opts.staged {
            "stash the staged changes only".to_string()
        } else if opts.include_untracked {
            "stash the working tree, New files included".to_string()
        } else {
            "stash the working tree".to_string()
        });
    }
    if opts.action == Action::List {
        return Err("--stash list doesn't change anything; it prints JSON".to_string());
    }
    if opts.action == Action::Clear {
        expected_stack(dir, opts)?;
        let n = stash_count(dir);
        return Ok(format!(
            "drop all {n} stash entr{} (this discards them permanently)",
            if n == 1 { "y" } else { "ies" }
        ));
    }
    let name = resolve(dir, opts)?;
    Ok(match opts.action {
        Action::Apply => format!("apply {name}"),
        Action::Pop => format!("pop {name}"),
        _ => format!("drop {name} (this discards it permanently)"),
    })
}

pub fn mutate(repo: &Repo, opts: &Opts) -> OpResult {
    let dir = Path::new(&repo.path);
    let fail = |m: String| OpResult::new(&repo.path, &repo.rel, Status::Failed, m);

    match opts.action {
        Action::List => fail("--stash list doesn't change anything; it prints JSON".into()),

        Action::Push => {
            let mut args: Vec<String> = vec!["stash".into(), "push".into()];
            if opts.include_untracked {
                args.push("--include-untracked".into());
            }
            if opts.staged {
                args.push("--staged".into());
            }
            if let Some(m) = &opts.message {
                args.push("-m".into());
                args.push(m.clone());
            }
            let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            let before = stash_count(dir);
            let out = git::command::run(dir, &refs);
            if !out.ok() {
                return fail(format!("stash push failed: {}", out.err_reason()));
            }
            // git exits successfully on "No local changes to save", so the entry count is
            // what has to decide
            if stash_count(dir) == before {
                let nothing = if opts.staged {
                    "Nothing staged to stash"
                } else {
                    "Nothing to stash"
                };
                return OpResult::new(&repo.path, &repo.rel, Status::Nothing, nothing);
            }
            let stashed = if opts.staged {
                "Stashed the staged changes"
            } else {
                "Stashed the working tree"
            };
            OpResult::new(&repo.path, &repo.rel, Status::Stashed, stashed).count(1)
        }

        Action::Clear => {
            let top = match expected_stack(dir, opts) {
                Ok(top) => top,
                Err(e) => return fail(e),
            };
            let n = stash_count(dir);
            if n == 0 {
                return OpResult::new(&repo.path, &repo.rel, Status::Nothing, "No stashes");
            }
            // `git stash clear` is `update-ref -d refs/stash` against whatever it reads
            // itself. Naming the reviewed top as the old value closes the gap after the
            // comparison: a push or pop landing in between moves the ref and git refuses.
            let out = match &top {
                Some(top) => git::command::run(dir, &["update-ref", "-d", "refs/stash", top]),
                None => git::command::run(dir, &["stash", "clear"]),
            };
            if !out.ok() {
                return fail(format!("stash clear failed: {}", out.err_reason()));
            }
            OpResult::new(
                &repo.path,
                &repo.rel,
                Status::Stashed,
                format!(
                    "Dropped all {n} stash entr{}",
                    if n == 1 { "y" } else { "ies" }
                ),
            )
            .count(n)
        }

        Action::Apply | Action::Pop | Action::Drop => {
            let name = match resolve(dir, opts) {
                Ok(n) => n,
                Err(e) => return fail(e),
            };

            if !git::command::run(dir, &["rev-parse", "--verify", "-q", &name]).ok() {
                return fail(format!("No {name}"));
            }
            if let Err(e) = still_the_one(dir, &name, opts) {
                return fail(e);
            }

            let verb = match opts.action {
                Action::Apply => "apply",
                Action::Pop => "pop",
                _ => "drop",
            };
            let out = git::command::run(dir, &["stash", verb, &name]);
            if !out.ok() {
                // On an apply/pop conflict git keeps the stash entry — say so clearly, or
                // the user will assume the changes are lost
                let hint = if opts.action == Action::Drop {
                    String::new()
                } else {
                    format!(" — {name} is still there")
                };
                return fail(format!("stash {verb} failed: {}{hint}", out.err_reason()));
            }

            let msg = match opts.action {
                Action::Apply => format!("Applied {name} (still in the stash)"),
                Action::Pop => format!("Popped {name}"),
                _ => format!("Dropped {name}"),
            };
            OpResult::new(&repo.path, &repo.rel, Status::Stashed, msg).count(1)
        }
    }
}

/// Compare the stack as it stands with the one the caller reviewed before clearing it.
///
/// `Ok(None)` means there is no expectation; `Ok(Some(top))` means the stacks match and
/// carries the top entry for the compare-and-delete. An empty expectation matching an empty
/// stack is `Ok(None)` too, so it falls through to the ordinary "No stashes".
fn expected_stack(dir: &Path, opts: &Opts) -> Result<Option<String>, String> {
    let Some(expected) = &opts.expected else {
        return Ok(None);
    };
    let now: Vec<String> = git::command::run(dir, &["stash", "list", "--format=%H"])
        .lines()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect();
    if &now != expected {
        let entries = |n: usize| format!("{n} entr{}", if n == 1 { "y" } else { "ies" });
        // Equal counts still differ: another repository's list, or a push and a drop between.
        let counts = if now.len() == expected.len() {
            String::new()
        } else {
            format!(
                " ({} then, {} now)",
                entries(expected.len()),
                entries(now.len())
            )
        };
        return Err(format!(
            "The stash list changed since it was shown{counts}; nothing was dropped"
        ));
    }
    Ok(now.into_iter().next())
}

fn stash_count(dir: &Path) -> i64 {
    git::command::run(
        dir,
        &["rev-list", "--walk-reflogs", "--count", "refs/stash"],
    )
    .num()
}

#[cfg(test)]
mod tests {
    use super::{describe, mutate, Action, Opts};
    use crate::domain::operation::Status;
    use crate::domain::repository::Repo;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ROOT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "gitdash-stash-{label}-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn text(root: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn init(root: &Path) {
        text(root, &["init", "-q", "-b", "main"]);
        let path = root.join(".git/config");
        let mut config = std::fs::read_to_string(&path).unwrap();
        config.push_str("\n[user]\n\tname = GitDash Test\n\temail = test@gitdash.invalid\n");
        std::fs::write(path, config).unwrap();
        std::fs::write(root.join("base.txt"), "base\n").unwrap();
        text(root, &["add", "--", "base.txt"]);
        text(root, &["commit", "-qm", "seed"]);
    }

    fn repo_at(root: &Path) -> Repo {
        Repo {
            path: root.display().to_string(),
            rel: "stash-test".to_string(),
            branch: "main".to_string(),
            ..Repo::default()
        }
    }

    fn opts(action: Action) -> Opts {
        Opts {
            action,
            index: None,
            sha: None,
            message: None,
            include_untracked: false,
            staged: false,
            expected: None,
        }
    }

    #[test]
    fn stash_preview_names_new_files_in_user_copy() {
        let description = describe(
            Path::new("."),
            &Opts {
                include_untracked: true,
                ..opts(Action::Push)
            },
        )
        .unwrap();

        assert_eq!(description, "stash the working tree, New files included");
    }

    #[test]
    fn the_list_names_the_new_files_an_entry_holds() {
        let root = scratch("new-files");
        init(&root);
        std::fs::write(root.join("base.txt"), "changed\n").unwrap();
        std::fs::create_dir_all(root.join("new dir")).unwrap();
        std::fs::write(root.join("new dir/one.txt"), "one\n").unwrap();
        text(&root, &["stash", "push", "-q"]);
        text(&root, &["stash", "push", "-q", "--include-untracked"]);

        let stashes = super::super::query::list(&repo_at(&root)).stashes;
        let held: Vec<_> = stashes.iter().map(|s| (&s.files, &s.new_files)).collect();
        let (new, tracked) = (vec!["new dir/one.txt".into()], vec!["base.txt".into()]);
        assert_eq!(held, [(&new, &new), (&tracked, &vec![])]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_staged_stash_takes_the_index_and_leaves_the_rest() {
        let root = scratch("staged");
        init(&root);
        let repo = repo_at(&root);

        // One staged edit, one unstaged edit to a different file
        std::fs::write(root.join("staged.txt"), "staged\n").unwrap();
        text(&root, &["add", "--", "staged.txt"]);
        std::fs::write(root.join("base.txt"), "edited but unstaged\n").unwrap();

        let res = mutate(
            &repo,
            &Opts {
                staged: true,
                ..opts(Action::Push)
            },
        );
        assert_eq!(res.status, Status::Stashed, "{}", res.message);
        assert!(res.message.contains("staged"), "{}", res.message);

        // The unstaged edit is still in the working tree; the staged file went away
        assert_eq!(
            std::fs::read_to_string(root.join("base.txt")).unwrap(),
            "edited but unstaged\n"
        );
        assert!(!root.join("staged.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_drops_every_entry_and_names_the_count() {
        let root = scratch("clear");
        init(&root);
        let repo = repo_at(&root);

        for name in ["one.txt", "two.txt"] {
            std::fs::write(root.join(name), "x\n").unwrap();
            text(&root, &["add", "--", name]);
            text(&root, &["stash", "push", "-q"]);
        }
        assert_eq!(
            describe(&root, &opts(Action::Clear)).unwrap(),
            "drop all 2 stash entries (this discards them permanently)"
        );

        let res = mutate(&repo, &opts(Action::Clear));
        assert_eq!(res.status, Status::Stashed, "{}", res.message);
        assert!(res.message.contains("all 2"), "{}", res.message);
        assert_eq!(text(&root, &["stash", "list"]), "");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_with_an_empty_stack_is_nothing_to_do() {
        let root = scratch("clear-empty");
        init(&root);
        let res = mutate(&repo_at(&root), &opts(Action::Clear));
        assert_eq!(res.status, Status::Nothing, "{}", res.message);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn stash_entries(root: &Path, names: &[&str]) -> Vec<String> {
        for name in names {
            std::fs::write(root.join(name), "x\n").unwrap();
            text(root, &["add", "--", name]);
            text(root, &["stash", "push", "-q"]);
        }
        text(root, &["stash", "list", "--format=%H"])
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn clear_expecting(stack: Vec<String>) -> Opts {
        Opts {
            expected: Some(stack),
            ..opts(Action::Clear)
        }
    }

    #[test]
    fn clear_runs_when_the_stack_is_the_one_that_was_shown() {
        let root = scratch("clear-match");
        init(&root);
        let shown = stash_entries(&root, &["one.txt", "two.txt"]);

        let res = mutate(&repo_at(&root), &clear_expecting(shown));
        assert_eq!(res.status, Status::Stashed, "{}", res.message);
        assert!(res.message.contains("all 2"), "{}", res.message);
        assert_eq!(text(&root, &["stash", "list"]), "");
        assert!(
            !root.join(".git/logs/refs/stash").exists(),
            "the compare-and-delete must remove the reflog with the ref, as stash clear does"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_refuses_a_stack_other_than_the_one_that_was_shown() {
        let root = scratch("clear-mismatch");
        init(&root);
        let shown = stash_entries(&root, &["one.txt"]);
        // Another repository's list, or this one after a push landed on top
        let now = stash_entries(&root, &["two.txt"]);

        for stale in [shown.clone(), vec![now[0].clone()], Vec::new()] {
            let preview = describe(&root, &clear_expecting(stale.clone()));
            assert!(preview.is_err(), "the dry run must refuse too: {preview:?}");
            let res = mutate(&repo_at(&root), &clear_expecting(stale));
            assert_eq!(res.status, Status::Failed, "{}", res.message);
            assert!(
                res.message.contains("changed since it was shown")
                    && res.message.contains("nothing was dropped"),
                "{}",
                res.message
            );
            assert_eq!(
                text(&root, &["stash", "list", "--format=%H"])
                    .lines()
                    .collect::<Vec<_>>(),
                now,
                "every entry is still there"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_empty_expectation_against_an_empty_stack_is_nothing_to_do() {
        let root = scratch("clear-empty-expected");
        init(&root);
        let res = mutate(&repo_at(&root), &clear_expecting(Vec::new()));
        assert_eq!(res.status, Status::Nothing, "{}", res.message);
        let _ = std::fs::remove_dir_all(&root);
    }
}
