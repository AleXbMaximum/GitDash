//! Single-repository detail (--detail), the data behind the GUI popup.
//!
//! It takes the fast path: only this one repository is examined, with no walk of the
//! directory tree and no network. The struct below *is* the field list: the JSON is written
//! from it, and the frontend's TS definition is exported from it by ts-rs
//! (`app/src/client/generated/engine/RepoDetail.ts`), so the two sides never drift apart.

use crate::domain::repository::{Repo, WorkingTreeStatusEntry};
use crate::git;
use crate::support::json::{self, Obj};
use std::path::Path;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct RepoDetail {
    pub path: String,
    pub rel: String,
    pub branch: String,
    /// Empty if the index could not be verified. A guarded amend then stays unavailable.
    #[cfg_attr(feature = "wire", serde(default, rename = "indexIdentity"))]
    #[cfg_attr(feature = "ts", ts(rename = "indexIdentity"))]
    pub index_identity: String,
    pub upstream: String,
    pub remote: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ahead: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub behind: i64,
    /// The newest 40 rows of `git log --graph --oneline --decorate --all`. The GUI has
    /// moved on to `commits`; this stays because the CLI contract has carried it since
    /// the bash version, and agents read it as a ready-drawn picture.
    pub graph: Vec<String>,
    /// Complete path status with independent index and working-tree states. Raw Git status
    /// tokens are normalized before this CLI, agent, and desktop contract is serialized.
    pub changes: Vec<WorkingTreeStatusEntry>,
    /// The newest commits across all branches, structured — what the GUI draws lanes, ref
    /// badges and columns from. How many is `--graph-limit`, which defaults to 100 and takes
    /// 0 for the whole history. Private operational refs are deliberately excluded; see the
    /// constants beside `commit_args`.
    pub commits: Vec<GraphCommit>,
    /// The commit HEAD points at, always — even when it falls outside the window above.
    ///
    /// `commits` is `--all --topo-order`, which follows one line of development at a time,
    /// so an old branch checked out beside a busy one can leave the checked-out tip out of
    /// the first hundred rows entirely. Anything deciding what a commit action would
    /// rewrite has to read it from here rather than by scanning that window. Deliberately
    /// **not** spliced into `commits`: that array's topological order is what the lane
    /// drawing assumes of its input, and an out-of-order row would draw a disconnected
    /// commit. None in a repository with no commits yet.
    pub head: Option<GraphCommit>,
}

impl RepoDetail {
    pub fn to_json(&self) -> String {
        let commits: Vec<String> = self.commits.iter().map(GraphCommit::to_json).collect();
        let changes: Vec<String> = self
            .changes
            .iter()
            .map(WorkingTreeStatusEntry::to_json)
            .collect();
        Obj::new()
            .s("path", &self.path)
            .s("rel", &self.rel)
            .s("branch", &self.branch)
            .s("indexIdentity", &self.index_identity)
            .s("upstream", &self.upstream)
            .s("remote", &self.remote)
            .n("ahead", self.ahead)
            .n("behind", self.behind)
            .arr("graph", &self.graph)
            .raw("changes", &json::raw_array(&changes))
            .raw("commits", &json::raw_array(&commits))
            .raw(
                "head",
                &self
                    .head
                    .as_ref()
                    .map(GraphCommit::to_json)
                    .unwrap_or_else(|| "null".to_string()),
            )
            .done()
    }
}

/// One commit of the graph. Also the wire shape: the JSON is written from these fields and
/// ts-rs exports `app/src/client/generated/engine/GraphCommit.ts` from the same declaration.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(export, export_to = "../../app/src/client/generated/engine/")
)]
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
pub struct GraphCommit {
    pub sha: String,
    /// First parent first, as git reports them; more than one marks a merge
    pub parents: Vec<String>,
    /// Ref decorations as git spells them: local branches bare, remote branches with their
    /// remote prefix, tags as `tag: name`. `HEAD -> ` is stripped — `head` carries that.
    pub refs: Vec<String>,
    /// This is the commit HEAD points at
    pub head: bool,
    pub author: String,
    /// unix timestamp of the commit
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub time: i64,
    pub subject: String,
}

impl GraphCommit {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("sha", &self.sha)
            .arr("parents", &self.parents)
            .arr("refs", &self.refs)
            .b("head", self.head)
            .s("author", &self.author)
            .n("time", self.time)
            .s("subject", &self.subject)
            .done()
    }
}

/// `graph_limit` is how many commits the structured graph carries — 0 for the whole history.
pub fn collect(
    repo: &Repo,
    graph_limit: usize,
    changes: Vec<WorkingTreeStatusEntry>,
    index_identity: String,
) -> Result<RepoDetail, String> {
    let dir = Path::new(&repo.path);

    // Commit graph: --all brings in the remote branches, which is what makes it possible to
    // see how local and remote diverged
    let graph: Vec<String> = git::command::run(
        dir,
        &[
            "log",
            "--graph",
            "--oneline",
            "--decorate",
            EXCLUDE_STASH,
            EXCLUDE_DISCARD_RECOVERIES,
            "--all",
            "-n",
            "40",
        ],
    )
    .lines()
    .map(|s| s.to_string())
    .collect();

    Ok(RepoDetail {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
        branch: repo.branch.clone(),
        index_identity,
        upstream: repo.upstream.clone(),
        remote: repo.remote.clone(),
        ahead: repo.ahead,
        behind: repo.behind,
        graph,
        changes,
        commits: commits(dir, graph_limit),
        head: head_commit(dir),
    })
}

/// The checked-out tip, read on its own so it cannot depend on the graph window's depth.
/// One extra `log -1`, sharing the pretty format and the parser with the window itself.
fn head_commit(dir: &Path) -> Option<GraphCommit> {
    let out = git::command::run(
        dir,
        &[
            "log",
            "-1",
            "--pretty=format:%H\u{1f}%P\u{1f}%an\u{1f}%at\u{1f}%D\u{1f}%s",
            "HEAD",
        ],
    );
    if !out.ok() {
        return None;
    }
    let first = out.lines().next()?.to_string();
    parse_commit(&first)
}

/// Keep private operational commits out of user history.
///
/// `--all` means "every ref under refs/", and `refs/stash` is one — so a repository with
/// anything stashed puts **two** commits into the graph that are not history: the `WIP on
/// main` entry itself, and the `index on main` commit it carries as a second parent, which
/// has no decoration at all and so arrives as a row explaining nothing.
///
/// Left in, they are worse than clutter. `entities/history/model/graph.ts::refKind` reads a
/// slash-bearing ref as a remote branch and draws it in the remote-branch colour; every row in
/// that graph is a right-click target for reset, cherry-pick, merge and rebase. Offering to
/// reset a branch onto a stash entry is not an operation anyone means.
///
/// **The flag has to come before `--all`**: `--exclude` applies to the *next* ref-selecting
/// option, and written after it, it silently does nothing. Stashes belong to the Stash tab;
/// discard recoveries belong to their explicit inventory and Undo lifecycle.
const EXCLUDE_STASH: &str = "--exclude=refs/stash";
const EXCLUDE_DISCARD_RECOVERIES: &str = "--exclude=refs/gitdash/discard/*";

/// The arguments that read the graph, with `limit` rows at most — or the whole history when
/// it is 0.
///
/// Built rather than written out because the limit is now the caller's to choose, and because
/// the flag order carries a rule: see the private-ref exclusions above.
fn commit_args(limit: usize) -> Vec<String> {
    // %x1f (the unit separator) cannot survive into an author name or subject in practice,
    // so it cleanly splits the fields. --topo-order keeps every child above its parents,
    // which is what the frontend's lane assignment assumes of the input.
    let mut args: Vec<String> = [
        "log",
        EXCLUDE_STASH,
        EXCLUDE_DISCARD_RECOVERIES,
        "--all",
        "--topo-order",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if limit > 0 {
        args.push("-n".into());
        args.push(limit.to_string());
    }
    args.push("--pretty=format:%H\u{1f}%P\u{1f}%an\u{1f}%at\u{1f}%D\u{1f}%s".into());
    args
}

fn commits(dir: &Path, limit: usize) -> Vec<GraphCommit> {
    let owned = commit_args(limit);
    let args: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
    let out = git::command::run(dir, &args);
    out.lines().filter_map(parse_commit).collect()
}

fn parse_commit(line: &str) -> Option<GraphCommit> {
    let mut it = line.split('\u{1f}');
    let sha = it.next()?.to_string();
    if sha.is_empty() {
        return None;
    }
    let parents = it
        .next()?
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let author = it.next()?.to_string();
    let time = it.next()?.parse().unwrap_or(0);
    let (head, refs) = parse_refs(it.next()?);
    let subject = it.next().unwrap_or("").to_string();
    Some(GraphCommit {
        sha,
        parents,
        refs,
        head,
        author,
        time,
        subject,
    })
}

/// "HEAD -> main, origin/main, tag: v1" → (true, ["main", "origin/main", "tag: v1"]).
/// A detached HEAD decorates its commit as a bare "HEAD", which marks the commit without
/// contributing a ref. `show` parses its decorations through this too, so the two speak
/// one spelling.
pub(crate) fn parse_refs(decorations: &str) -> (bool, Vec<String>) {
    let mut head = false;
    let mut refs = Vec::new();
    for part in decorations.split(", ") {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(rest) = part.strip_prefix("HEAD -> ") {
            head = true;
            refs.push(rest.to_string());
        } else if part == "HEAD" {
            head = true;
        } else if part.ends_with("/HEAD") {
            // `origin/HEAD` is a symbolic alias for the remote's default branch, which is
            // already in this list under its own name. Kept out because every ref here is
            // offered as a checkout, and checking out `origin/HEAD` asks git to create a local
            // branch called HEAD, which it refuses — so the menu entry could only ever fail.
            // The probe's branch list excludes it by this same test, and the two lists
            // disagreeing is what produced that dead entry.
        } else {
            refs.push(part.to_string());
        }
    }
    (head, refs)
}

pub fn to_json(
    repo: &Repo,
    graph_limit: usize,
    changes: Vec<WorkingTreeStatusEntry>,
    index_identity: String,
) -> Result<String, String> {
    Ok(collect(repo, graph_limit, changes, index_identity)?.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_operational_refs_are_excluded_before_the_flag_that_would_bring_them_in() {
        let args = commit_args(100);
        let all = args
            .iter()
            .position(|a| a == "--all")
            .expect("--all is passed");
        for excluded in [EXCLUDE_STASH, EXCLUDE_DISCARD_RECOVERIES] {
            let exclude = args
                .iter()
                .position(|argument| argument == excluded)
                .expect("every private namespace is excluded");
            assert!(
                exclude < all,
                "--exclude applies to the ref-selecting option that follows it"
            );
        }
    }

    #[test]
    fn a_discard_recovery_commit_never_becomes_a_history_row() {
        use std::process::Command;
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "gitdash-history-private-ref-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(&root)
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
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "History Test"]);
        git(&["config", "user.email", "history@gitdash.invalid"]);
        git(&["commit", "--allow-empty", "-qm", "main history"]);
        let tree = git(&["write-tree"]);
        let recovery = git(&[
            "-c",
            "user.name=GitDash Recovery",
            "-c",
            "user.email=recovery@gitdash.invalid",
            "commit-tree",
            &tree,
            "-m",
            "gitdash-discard-recovery-v3",
        ]);
        git(&[
            "update-ref",
            "refs/gitdash/discard/recovery-test",
            &recovery,
        ]);

        let repo = Repo {
            path: root.display().to_string(),
            ..Repo::default()
        };
        let detail = collect(&repo, 0, Vec::new(), String::new()).unwrap();
        assert!(
            detail
                .commits
                .iter()
                .all(|commit| commit.sha != recovery && !commit.subject.contains("recovery")),
            "structured history must not surface internal recovery commits"
        );
        assert!(
            detail
                .graph
                .iter()
                .all(|row| !row.contains("gitdash-discard-recovery")),
            "legacy graph rows must apply the same private-ref exclusion"
        );
        assert!(
            detail
                .commits
                .iter()
                .any(|commit| commit.subject == "main history"),
            "ordinary branch history remains visible"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_limit_of_zero_asks_for_the_whole_history() {
        let args = commit_args(0);
        assert!(
            !args.iter().any(|a| a == "-n"),
            "0 is how the interface asks for every commit, and `-n 0` returns nothing at all \
             — the one spelling that would turn 'show me everything' into an empty graph"
        );
        assert!(
            args.contains(&"--topo-order".to_string()),
            "and it is still the same query"
        );
    }

    #[test]
    fn a_limit_is_passed_as_a_count() {
        let args = commit_args(2500);
        let n = args
            .iter()
            .position(|a| a == "-n")
            .expect("a limit is a -n");
        assert_eq!(args[n + 1], "2500");
    }

    #[test]
    fn a_log_line_splits_into_its_fields() {
        let c = parse_commit("abc123\u{1f}p1 p2\u{1f}dos_miao\u{1f}1753700000\u{1f}HEAD -> main, origin/main\u{1f}fix: the thing").unwrap();
        assert_eq!(c.sha, "abc123");
        assert_eq!(c.parents, vec!["p1", "p2"]);
        assert_eq!(c.author, "dos_miao");
        assert_eq!(c.time, 1_753_700_000);
        assert!(c.head);
        assert_eq!(c.refs, vec!["main", "origin/main"]);
        assert_eq!(c.subject, "fix: the thing");
    }

    #[test]
    fn a_root_commit_has_no_parents_and_an_undecorated_one_no_refs() {
        let c = parse_commit("abc\u{1f}\u{1f}a\u{1f}0\u{1f}\u{1f}init").unwrap();
        assert!(c.parents.is_empty());
        assert!(c.refs.is_empty());
        assert!(!c.head);
    }

    #[test]
    fn a_detached_head_marks_the_commit_without_inventing_a_ref() {
        let (head, refs) = parse_refs("HEAD, tag: v1");
        assert!(head);
        assert_eq!(refs, vec!["tag: v1"]);
    }

    /// Every ref here is offered as a checkout, and `origin/HEAD` would ask git to create a
    /// local branch called HEAD — which it refuses. The entry could only ever fail, so it must
    /// not be produced. The probe's branch list already excludes it by the same test.
    #[test]
    fn a_remote_head_alias_is_not_offered_as_a_ref() {
        let (head, refs) = parse_refs("HEAD -> master, origin/master, origin/HEAD");
        assert!(head);
        assert_eq!(refs, vec!["master", "origin/master"]);
        // The fully-decorated spelling is the same alias and goes the same way.
        assert_eq!(
            parse_refs("refs/remotes/origin/HEAD, refs/heads/main").1,
            vec!["refs/heads/main"]
        );
    }

    #[test]
    fn changes_are_structured_objects_with_independent_side_statuses() {
        let detail = RepoDetail {
            changes: vec![WorkingTreeStatusEntry {
                file: "new.txt".into(),
                from: String::new(),
                index_status: crate::domain::repository::WorkingTreeSideStatus::Deleted,
                worktree_status: crate::domain::repository::WorkingTreeSideStatus::New,
                conflict_kind: crate::domain::repository::WorkingTreeConflictKind::None,
            }],
            ..RepoDetail::default()
        };
        let json = detail.to_json();

        assert!(json.contains(
            r#""changes":[{"file":"new.txt","from":"","indexStatus":"deleted","worktreeStatus":"new","conflictKind":"none"}]"#
        ));
        assert!(!json.contains("??"));
    }
}
