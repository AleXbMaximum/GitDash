//! Cross-feature plain-text report composition for AI agents.
//!
//! The purpose is very specific: after a scan, lay out in text which repositories have
//! uncommitted changes, what changed, and what this repository's commit messages usually
//! look like, then hand it to an agent to write the commit message and take that back via
//! `gitdash --commit`.
//!
//! Two writing principles:
//!   · State facts, give no instructions. No "you should…" appears in the report — that
//!     belongs in the caller's prompt, not in the output of a git tool.
//!   · Times are always UTC and labelled as such, with a relative time alongside. Reading
//!     the same report from another time zone will not mislead.

use crate::application::{request::Invocation, targeting};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::{Repo, WorkingTreeChange, WorkingTreeChangeCategory};
use crate::features::changes::query::diff;
use crate::features::history::query::recent;
use crate::support::time;
use std::fmt::Write as _;
use std::path::Path;

pub struct Opts {
    /// List repositories even when they have no changes
    pub all: bool,
    /// Include the body of the diff
    pub with_diff: bool,
    pub root: String,
    /// Paths given to --repo that are no longer git repositories. These must appear in the
    /// report — swallowed silently, a mistyped path would yield "everything is clean" plus
    /// exit code 0, and an agent making decisions from that report would be led astray.
    pub missing: Vec<String>,
}

pub(crate) fn run(opts: &Invocation, all: bool, with_diff: bool, out: Option<&Path>) -> i32 {
    let (repos, missing) = targeting::selected(opts);
    let any_missing = !missing.is_empty();
    let text = render(
        &repos,
        &Opts {
            all,
            with_diff,
            root: opts.roots_display(),
            missing,
        },
    );

    match out {
        Some(path) => match std::fs::write(path, &text) {
            Ok(_) => {
                eprintln!("Wrote {} ({} bytes)", path.display(), text.len());
                i32::from(any_missing)
            }
            Err(error) => {
                eprintln!("Couldn't write {}: {error}", path.display());
                1
            }
        },
        None => {
            print!("{text}");
            i32::from(any_missing)
        }
    }
}

pub fn render(repos: &[Repo], opts: &Opts) -> String {
    let interesting: Vec<&Repo> = repos
        .iter()
        .filter(|r| opts.all || r.dirty() || r.ahead > 0 || r.behind > 0)
        .collect();

    let dirty_count = repos.iter().filter(|r| r.dirty()).count();
    let ahead_count = repos.iter().filter(|r| r.ahead > 0).count();
    let behind_count = repos.iter().filter(|r| r.behind > 0).count();

    let mut s = String::new();
    let _ = writeln!(s, "GitDash report — {}", time::format(time::now()));
    let _ = writeln!(s, "root: {}", opts.root);
    let _ = writeln!(
        s,
        "{} repositories scanned · {} with uncommitted changes · {} ahead of remote · {} behind",
        repos.len(),
        dirty_count,
        ahead_count,
        behind_count
    );
    let _ = writeln!(s);

    for m in &opts.missing {
        let _ = writeln!(s, "## {m}");
        let _ = writeln!(
            s,
            "  NOT A GIT REPOSITORY (moved or deleted?) — nothing below covers it"
        );
        let _ = writeln!(s);
    }

    if interesting.is_empty() {
        if opts.missing.is_empty() {
            let _ = writeln!(
                s,
                "Nothing to report: every repository is clean and in sync."
            );
        } else {
            let _ = writeln!(s, "Every resolvable repository is clean and in sync.");
        }
        return s;
    }

    for r in &interesting {
        render_repo(&mut s, r, opts);
    }

    let _ = writeln!(
        s,
        "───────────────────────────────────────────────────────────"
    );
    let _ = writeln!(
        s,
        "Commands (run from anywhere; <path> is the `path:` line above)"
    );
    let _ = writeln!(s);
    let _ = writeln!(s, "  stage everything and commit:");
    let _ = writeln!(
        s,
        "    gitdash --repo <path> --stage-all --commit \"<message>\""
    );
    let _ = writeln!(s, "  commit only certain files:");
    let _ = writeln!(
        s,
        "    gitdash --repo <path> --stage <file> --stage <file> --commit \"<message>\""
    );
    let _ = writeln!(s, "  see the full diff of one repository:");
    let _ = writeln!(s, "    gitdash --diff <path>");
    let _ = writeln!(s, "  push what was committed:");
    let _ = writeln!(s, "    gitdash --json --repo <path> --push");
    s
}

fn render_repo(s: &mut String, r: &Repo, opts: &Opts) {
    let dir = Path::new(&r.path);

    let _ = writeln!(
        s,
        "## {}",
        if r.rel.is_empty() {
            r.path.as_str()
        } else {
            r.rel.as_str()
        }
    );
    let _ = writeln!(s, "  path:    {}", r.path);

    if r.can_update() {
        let tracking = if r.upstream.is_empty() {
            "(no upstream)".to_string()
        } else {
            format!("→ {}", r.upstream)
        };
        // An agent reading "ahead 1" and nothing else would reasonably plan to push it
        let access = match r.push_access {
            PushAccess::Readonly => "  — read-only, the remote refuses pushes from this account",
            _ => "",
        };
        let _ = writeln!(
            s,
            "  branch:  {} {}  (ahead {}, behind {}){}",
            r.branch, tracking, r.ahead, r.behind, access
        );
    } else {
        let _ = writeln!(
            s,
            "  branch:  {} — not auto-updatable: {}",
            r.branch, r.skip
        );
    }

    if !r.remote.is_empty() {
        let _ = writeln!(s, "  remote:  {}", r.remote);
    }
    let _ = writeln!(s, "  state:   {}", format_state(r));
    let _ = writeln!(
        s,
        "  last:    {} ({})",
        time::format(r.last_commit),
        time::relative_age(r.last_commit)
    );

    // What this repository's commit messages usually look like. An agent has to write one
    // that blends in, and this beats any style convention — which language, whether there
    // is a conventional-commits prefix, how long they run: five of them make it clear.
    let commits = recent::list(dir, 5);
    if !commits.is_empty() {
        let _ = writeln!(s);
        let _ = writeln!(s, "  recent commits (message style in this repository):");
        for commit in &commits {
            let _ = writeln!(s, "    {}  {}", commit.sha, commit.subject);
        }
    }

    if !r.working_tree_changes.is_empty() {
        let _ = writeln!(s);
        let _ = writeln!(s, "  uncommitted changes ({}):", r.changed_files);
        for change in r.working_tree_changes.iter().take(200) {
            let _ = writeln!(s, "    {}", format_change(change));
        }
        let shown = r.working_tree_changes.len().min(200) as i64;
        if r.changed_files > shown {
            let _ = writeln!(s, "    … and {} more", r.changed_files - shown);
        }
    }

    if opts.with_diff && r.dirty() {
        for (label, staged) in [("staged", true), ("unstaged", false)] {
            let files = match diff::collect(
                dir,
                &diff::Opts {
                    staged,
                    ..Default::default()
                },
            ) {
                Ok(files) => files,
                Err(error) => {
                    let _ = writeln!(s);
                    let _ = writeln!(s, "  {label} diff unavailable: {error}");
                    continue;
                }
            };
            if files.is_empty() {
                continue;
            }
            let _ = writeln!(s);
            let _ = writeln!(s, "  {label} diff:");
            for f in files {
                let _ = writeln!(
                    s,
                    "    --- {} ({} +{} -{})",
                    f.file,
                    f.status.as_str(),
                    f.insertions,
                    f.deletions
                );
                if f.binary {
                    let _ = writeln!(s, "      (binary)");
                    continue;
                }
                for line in f.body.lines() {
                    let _ = writeln!(s, "      {line}");
                }
                if f.truncated {
                    let _ = writeln!(s, "      … (diff truncated)");
                }
            }
        }
    }

    let _ = writeln!(s);
}

fn format_change(change: &WorkingTreeChange) -> String {
    let status = if change.conflicted {
        "U"
    } else {
        match change.category {
            WorkingTreeChangeCategory::New => "N",
            WorkingTreeChangeCategory::Added => "A",
            WorkingTreeChangeCategory::Modified => "M",
            WorkingTreeChangeCategory::Renamed => "R",
            WorkingTreeChangeCategory::Deleted => "D",
        }
    };
    if change.category == WorkingTreeChangeCategory::Renamed {
        format!("{status} {} -> {}", change.from, change.file)
    } else {
        format!("{status} {}", change.file)
    }
}

fn format_state(repo: &Repo) -> String {
    format!(
        "{} staged · {} unstaged · {} New · {} stash",
        repo.staged, repo.unstaged, repo.untracked, repo.stash
    )
}

#[cfg(test)]
mod tests {
    use super::{format_change, format_state};
    use crate::domain::repository::{
        Repo, WorkingTreeChange, WorkingTreeChangeCategory as Category,
    };

    #[test]
    fn report_statuses_use_product_tokens_instead_of_git_porcelain_codes() {
        let new = WorkingTreeChange {
            category: Category::New,
            file: "new.txt".into(),
            untracked: true,
            ..WorkingTreeChange::default()
        };
        let renamed = WorkingTreeChange {
            category: Category::Renamed,
            file: "new-name.txt".into(),
            from: "old-name.txt".into(),
            staged: true,
            ..WorkingTreeChange::default()
        };

        assert_eq!(format_change(&new), "N new.txt");
        assert_eq!(format_change(&renamed), "R old-name.txt -> new-name.txt");

        let state = format_state(&Repo {
            untracked: 1,
            ..Repo::default()
        });
        assert!(state.contains("1 New"));
        assert!(!state.contains("untracked"));
    }
}
