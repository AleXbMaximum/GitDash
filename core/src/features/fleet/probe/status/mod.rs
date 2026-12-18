//! Parse and gather branch, remote, stash, and working-tree state.

mod porcelain;

use self::porcelain::{parse_status, parse_status_entries};
use super::diff_stats;
use crate::domain::push_access::PushAccess;
use crate::domain::repository::{RemoteBranchTip, Repo, UnpushedBranch};
use crate::git;
use std::collections::HashSet;
use std::path::Path;

const STATUS_ARGS: &[&str] = &[
    "status",
    "--porcelain=v2",
    "-z",
    "--branch",
    "--untracked-files=all",
    "--ignored=no",
    "--renames",
    "--ignore-submodules=none",
];

fn status_output(toplevel: &Path) -> crate::git::output::RawOut {
    git::command::run_raw_with_config(toplevel, git::rename_detection::CONFIG, STATUS_ARGS)
}

pub(super) struct ReadState {
    pub(super) initial: bool,
    pub(super) remotes_empty: bool,
}

/// How many branch names one repository contributes, local and remote counted separately.
///
/// The odd repository has hundreds of remote branches, and a menu could not hold them anyway.
/// The refs are sorted by commit date, so the cap keeps the most recently touched ones.
const BRANCH_LIST_CAP: usize = 50;

/// Read every row-level state field after repository identity is known.
pub(super) fn read(toplevel: &Path, r: &mut Repo) -> Result<ReadState, String> {
    let st = status_output(toplevel);
    if !st.ok() {
        return Err(Repo::skip_unreadable(&st.err_reason()));
    }

    // The raw bytes, not a lossy string: NUL-delimited porcelain paths can contain newlines,
    // tabs and arbitrary non-UTF-8 bytes on Unix.
    let f = parse_status(&st.stdout).map_err(|error| Repo::skip_unreadable(&error.to_string()))?;
    let is_initial = f.initial;
    r.head_oid = f.oid;
    r.upstream = f.upstream;
    r.ahead = f.ahead;
    r.behind = f.behind;
    r.staged = f.staged;
    r.unstaged = f.unstaged;
    r.untracked = f.untracked;
    r.changed_files = f.changed_files;
    r.new_files = f.new_files;
    r.added_files = f.added_files;
    r.modified_files = f.modified_files;
    r.renamed_files = f.renamed_files;
    r.deleted_files = f.deleted_files;
    r.working_tree_changes = f.working_tree_changes;
    // Lossy only here, and deliberately: these are shown in a banner and passed back as
    // pathspecs, both of which need a string. A path that is not UTF-8 still appears and
    // still counts; the byte-exact spellings stay with the diff and staging paths that
    // need them.
    r.conflicts = f
        .conflicts
        .iter()
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect();

    diff_stats::read_into(r, toplevel, &f.untracked_paths);

    // When detached, rev-parse --abbrev-ref HEAD returns the literal "HEAD"; the GUI relies
    // on that value for display, so stay consistent with it
    r.branch = if f.head == "(detached)" {
        "HEAD".into()
    } else {
        f.head
    };

    // All three come out of one `git config` call. The exact branch remote/ref matter even
    // though status already supplied the display-form upstream: remote names and branch
    // names may both contain `/`, so that display string cannot be split without ambiguity.
    // Keeping them in this existing query costs no seventh baseline process.
    let pattern = format!(
        r"^(remote\..*\.(url|{})|branch\..*\.(remote|merge)|{})$",
        PushAccess::REMOTE_VARIABLE,
        PushAccess::LEGACY_CONFIG_KEY.replace('.', r"\.")
    );
    let cfg = git::command::run(toplevel, &["config", "--get-regexp", &pattern]);
    let mut remotes: Vec<(String, String)> = Vec::new();
    // Push-access records are kept until the upstream remote is final, after for-each-ref.
    let mut access_records: Vec<(String, String)> = Vec::new();
    let mut legacy_access: Option<String> = None;
    for line in cfg.lines() {
        // With an empty value git prints the key alone, and such a line is nothing to us
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        let value = value.trim();
        if key == PushAccess::LEGACY_CONFIG_KEY {
            legacy_access = Some(value.to_string());
            continue;
        }
        if let Some(name) = key
            .strip_prefix("remote.")
            .and_then(|k| k.strip_suffix(PushAccess::REMOTE_VARIABLE))
            .and_then(|k| k.strip_suffix('.'))
        {
            access_records.push((name.to_string(), value.to_string()));
            continue;
        }
        if let Some(branch) = key
            .strip_prefix("branch.")
            .and_then(|k| k.strip_suffix(".remote"))
        {
            if branch == r.branch {
                r.upstream_remote = value.to_string();
            }
            continue;
        }
        if let Some(branch) = key
            .strip_prefix("branch.")
            .and_then(|k| k.strip_suffix(".merge"))
        {
            if branch == r.branch {
                r.upstream_remote_ref = value.to_string();
            }
            continue;
        }
        // A remote name may contain dots itself (remote.my.remote.url), so strip the ends
        // rather than splitting
        let Some(name) = key
            .strip_prefix("remote.")
            .and_then(|k| k.strip_suffix(".url"))
        else {
            continue;
        };
        remotes.push((name.to_string(), value.to_string()));
    }

    // Every configured remote's name, sorted so a picker's order is stable across scans.
    // Sourced from the config keys, never from splitting the display string: a remote name
    // may itself contain a slash, which is the same ambiguity that makes `team/origin/main`
    // unsplittable.
    r.remotes = {
        let mut names: Vec<String> = remotes.iter().map(|(n, _)| n.clone()).collect();
        names.sort();
        names.dedup();
        names
    };

    let picked = remotes
        .iter()
        .find(|(n, _)| *n == r.upstream_remote)
        .or_else(|| remotes.iter().find(|(n, _)| n == "origin"));
    if let Some((name, raw)) = picked {
        // get-url yields the **effective** URL — it applies url.*.insteadOf rewrites, and
        // it is what the bash version used. The raw config value is only the fallback for
        // when the call fails. This extra call happens only on repositories that have a
        // remote.
        let out = git::command::run(toplevel, &["remote", "get-url", name]);
        let effective = if out.ok() && !out.text().is_empty() {
            out.text().to_string()
        } else {
            raw.clone()
        };
        // Display and grouping see through an ssh host alias — one account, one group —
        // while the URL itself keeps it, because the alias is what makes ssh pick this
        // repository's key.
        let (display, alias) = git::url::resolve_ssh_host(&effective, git::ssh_config::resolve);
        r.remote = git::url::normalize_remote(&display);
        r.ssh_alias = alias;
        r.remote_url = effective;
    }

    // %(upstream:track) also counts branches whose upstream has been deleted on the remote,
    // and says how far every other branch is ahead of its own, at no extra process.
    // %(ahead-behind:HEAD) is the one containment test this read can afford: a single base,
    // walked inside the same process. Git aborts the whole listing when that base does not
    // resolve, so it is asked only once HEAD has a commit.
    let mut format = String::from(
        "--format=%(refname)%09%(objectname)%09%(upstream)%09%(upstream:remotename)%09%(upstream:remoteref)%09%(upstream:track)%09%(upstream:short)",
    );
    if !is_initial {
        format.push_str("%09%(ahead-behind:HEAD)");
    }
    let refs = git::command::run(
        toplevel,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            &format,
            "refs/heads",
            "refs/remotes",
        ],
    );
    let current_ref = format!("refs/heads/{}", r.branch);
    let mut upstream_ref = String::new();
    let mut ref_oids = Vec::new();
    let mut remote_tips = HashSet::new();
    let mut others = Vec::new();
    for line in refs.lines() {
        let mut fields = line.splitn(8, '\t');
        let refname = fields.next().unwrap_or_default();
        let oid = fields.next().unwrap_or_default();
        let upstream = fields.next().unwrap_or_default();
        let upstream_remote = fields.next().unwrap_or_default();
        let upstream_remote_ref = fields.next().unwrap_or_default();
        let track = fields.next().unwrap_or_default();
        let upstream_short = fields.next().unwrap_or_default();
        let versus_head = fields.next().unwrap_or_default();
        if refname == current_ref {
            upstream_ref = upstream.to_string();
            r.upstream_local_ref = upstream.to_string();
            // These atoms are the authoritative interpretation of branch.* config. Keeping
            // the config read above still lets the remote URL be selected before this loop.
            r.upstream_remote = upstream_remote.to_string();
            r.upstream_remote_ref = upstream_remote_ref.to_string();
        }
        if !refname.is_empty() && !oid.is_empty() {
            ref_oids.push((refname.to_string(), oid.to_string()));
        }
        if let Some(b) = refname.strip_prefix("refs/heads/") {
            if track.contains("gone") {
                r.gone_branches += 1;
            }
            if r.branches.len() < BRANCH_LIST_CAP {
                r.branches.push(b.to_string());
            }
            if refname != current_ref && !r.busy_branches.iter().any(|busy| busy == b) {
                others.push(OtherBranch {
                    name: b.to_string(),
                    oid: oid.to_string(),
                    upstream: (!upstream.is_empty() && upstream_remote != ".")
                        .then(|| upstream_short.to_string()),
                    track: track.to_string(),
                    ahead_of_head: versus_head
                        .split_once(' ')
                        .and_then(|(ahead, _)| ahead.parse().ok()),
                });
            }
        } else if let Some(b) = refname.strip_prefix("refs/remotes/") {
            remote_tips.insert(oid.to_string());
            if !b.ends_with("/HEAD") && r.remote_branches.len() < BRANCH_LIST_CAP {
                r.remote_branches.push(b.to_string());
                r.remote_branch_tips.push(RemoteBranchTip {
                    name: b.to_string(),
                    oid: oid.to_string(),
                });
            }
        }
    }
    r.push_access = PushAccess::recorded(
        access_records
            .iter()
            .find(|(name, _)| *name == r.upstream_remote)
            .map(|(_, value)| value.as_str()),
        legacy_access.as_deref(),
        r.remotes.len(),
    );
    if PushAccess::recordable(&r.upstream_remote) {
        r.push_access_remote = r.upstream_remote.clone();
    }
    r.unpushed_branches = others
        .into_iter()
        .filter_map(|branch| branch.unpushed(!remotes.is_empty(), &remote_tips))
        .collect();
    if !upstream_ref.is_empty() {
        r.upstream_oid = ref_oids
            .iter()
            .find_map(|(name, oid)| (name == &upstream_ref).then(|| oid.clone()))
            .unwrap_or_default();
    }
    if r.upstream_remote != "." && !r.upstream_remote.contains('/') {
        debug_assert_eq!(
            git::url::split_upstream(&r.upstream).0,
            r.upstream_remote,
            "the legacy display split is valid only when the exact remote name has no slash"
        );
    }

    // This replaces the old count-only query rather than adding another process. The full
    // stash reader still owns dates and changed paths; a row hover only needs the reflog
    // selector and subject Git already formats here.
    r.stash_summaries = git::command::run(toplevel, &["stash", "list", "--format=%gd: %gs"])
        .lines()
        .map(str::to_string)
        .collect();
    r.stash = r.stash_summaries.len() as i64;
    r.last_commit = git::command::run(toplevel, &["log", "-1", "--format=%ct"]).num();

    Ok(ReadState {
        initial: is_initial,
        remotes_empty: remotes.is_empty(),
    })
}

/// A local branch this work tree does not have checked out, as the ref listing described it.
struct OtherBranch {
    name: String,
    oid: String,
    /// `%(upstream:short)` when the upstream is a remote-tracking ref. A branch tracking
    /// another local branch (remote `.`) has published nothing by being ahead of it.
    upstream: Option<String>,
    track: String,
    /// `None` when HEAD is unborn or the tip is not a commit, so containment is unknown.
    ahead_of_head: Option<i64>,
}

impl OtherBranch {
    fn unpushed(self, has_remote: bool, remote_tips: &HashSet<String>) -> Option<UnpushedBranch> {
        if self.track.contains("gone") {
            return None;
        }
        if let Some(upstream) = self.upstream {
            let ahead = ahead_in_track(&self.track);
            return (ahead > 0).then_some(UnpushedBranch {
                name: self.name,
                upstream: Some(upstream),
                ahead: Some(ahead),
            });
        }
        // Contained in HEAD is not the same as published, but the row's own `ahead` and skip
        // already answer for those commits; listing the branch too would report them twice.
        let accounted_for = remote_tips.contains(&self.oid) || self.ahead_of_head == Some(0);
        (has_remote && !accounted_for).then_some(UnpushedBranch {
            name: self.name,
            upstream: None,
            ahead: None,
        })
    }
}

/// The ahead count in `%(upstream:track)`: `[ahead 2]`, `[ahead 2, behind 1]`, `[behind 1]`,
/// or empty when level.
fn ahead_in_track(track: &str) -> i64 {
    track
        .trim_matches(|c| c == '[' || c == ']')
        .split(", ")
        .find_map(|part| part.strip_prefix("ahead ")?.parse().ok())
        .unwrap_or(0)
}

pub(super) fn working_tree_status_entries(
    toplevel: &Path,
) -> Result<Vec<crate::domain::repository::WorkingTreeStatusEntry>, String> {
    let st = status_output(toplevel);
    if !st.ok() {
        return Err(format!(
            "couldn't read working-tree status: {}",
            st.err_reason()
        ));
    }
    parse_status_entries(&st.stdout).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{probe_at, wipe, Fixture};
    use super::porcelain::WORKING_TREE_CHANGE_CAP_PER_CATEGORY;
    use super::{PushAccess, RemoteBranchTip, UnpushedBranch};
    use crate::domain::repository::{WorkingTreeChange, WorkingTreeChangeCategory as Category};

    #[test]
    fn a_staged_deletion_recreated_at_the_same_path_is_one_modified_file() {
        let fx = Fixture::new("delete-recreate");
        let d = fx.repo("work");
        fx.git(&d, &["rm", "--cached", "README.md"]);
        std::fs::write(d.join("README.md"), "replacement\n").unwrap();

        let r = probe_at(&fx, &d);
        assert_eq!(
            (
                r.staged,
                r.untracked,
                r.changed_files,
                r.new_files,
                r.added_files,
                r.modified_files,
                r.deleted_files,
            ),
            (1, 1, 1, 0, 0, 1, 0),
            "git emits one tracked deletion record and one untracked record for this single \
             pathname. The overview merges those records instead of claiming two files"
        );
        assert_eq!(
            r.working_tree_changes,
            [WorkingTreeChange {
                category: Category::Modified,
                file: "README.md".into(),
                from: String::new(),
                staged: true,
                unstaged: false,
                untracked: true,
                conflicted: false,
            }]
        );
        wipe(fx.root());
    }

    #[test]
    fn a_staged_rename_deleted_in_the_worktree_remains_one_rename() {
        let fx = Fixture::new("rename-delete");
        let d = fx.repo("work");
        fx.git(&d, &["mv", "README.md", "renamed.txt"]);
        std::fs::remove_file(d.join("renamed.txt")).unwrap();

        let r = probe_at(&fx, &d);
        assert_eq!(
            (
                r.staged,
                r.unstaged,
                r.changed_files,
                r.added_files,
                r.modified_files,
                r.renamed_files,
                r.deleted_files,
            ),
            (1, 1, 1, 0, 0, 1, 0)
        );
        assert_eq!(
            r.working_tree_changes,
            [WorkingTreeChange {
                category: Category::Renamed,
                file: "renamed.txt".into(),
                from: "README.md".into(),
                staged: true,
                unstaged: true,
                untracked: false,
                conflicted: false,
            }]
        );
        wipe(fx.root());
    }

    #[test]
    fn many_exact_renames_stay_separate_from_real_adds_edits_and_deletes() {
        const RENAMES: i64 = 1_001;
        let fx = Fixture::new("many-renames");
        let d = fx.repo("work");
        let old = d.join("old");
        let new = d.join("new");
        std::fs::create_dir_all(&old).unwrap();
        for index in 0..RENAMES {
            std::fs::write(
                old.join(format!("file-{index:03}.txt")),
                format!("tracked {index}\n"),
            )
            .unwrap();
        }
        std::fs::write(d.join("obsolete-a.txt"), "old a\n").unwrap();
        std::fs::write(d.join("obsolete-b.txt"), "old b\n").unwrap();
        fx.git(&d, &["add", "--all"]);
        fx.git(&d, &["commit", "-m", "seed rename batch"]);

        std::fs::create_dir_all(&new).unwrap();
        for index in 0..RENAMES {
            std::fs::rename(
                old.join(format!("file-{index:03}.txt")),
                new.join(format!("file-{index:03}.txt")),
            )
            .unwrap();
        }
        std::fs::remove_file(d.join("obsolete-a.txt")).unwrap();
        std::fs::remove_file(d.join("obsolete-b.txt")).unwrap();
        fx.git(&d, &["add", "--all"]);

        std::fs::write(new.join("file-000.txt"), "edited after rename\n").unwrap();
        std::fs::write(d.join("README.md"), "ordinary edit\n").unwrap();
        for index in 0..3 {
            std::fs::write(d.join(format!("untracked-{index}.txt")), "new\n").unwrap();
        }

        let r = probe_at(&fx, &d);
        assert_eq!(
            (
                r.staged,
                r.unstaged,
                r.untracked,
                r.changed_files,
                r.new_files,
                r.added_files,
                r.modified_files,
                r.renamed_files,
                r.deleted_files,
            ),
            (RENAMES + 2, 2, 3, RENAMES + 6, 3, 0, 1, RENAMES, 2),
            "a large exact move batch must remain visible as renames; the three New files and \
             two independent tracked deletions remain separate from those moves"
        );
        assert_eq!(r.working_tree_changes.len(), 56);
        assert_eq!(
            r.working_tree_changes
                .iter()
                .filter(|change| change.category == Category::Renamed)
                .count(),
            WORKING_TREE_CHANGE_CAP_PER_CATEGORY,
            "the row payload is bounded while the rename counter remains complete"
        );
        assert!(
            r.working_tree_changes
                .windows(2)
                .all(|pair| pair[0].file < pair[1].file),
            "the public list must have a deterministic target-path order"
        );
        let renamed = r
            .working_tree_changes
            .iter()
            .find(|change| change.file == "new/file-000.txt")
            .unwrap();
        assert_eq!(
            renamed,
            &WorkingTreeChange {
                category: Category::Renamed,
                file: "new/file-000.txt".into(),
                from: "old/file-000.txt".into(),
                staged: true,
                unstaged: true,
                untracked: false,
                conflicted: false,
            },
            "a destination edited after staging retains both rename identity and side flags"
        );
        let untracked = r
            .working_tree_changes
            .iter()
            .find(|change| change.file == "untracked-0.txt")
            .unwrap();
        assert_eq!(untracked.category, Category::New);
        assert!(untracked.untracked);
        assert!(untracked.from.is_empty());
        assert!(r.diff_stats_known);
        assert!(r.rename_detection_complete);
        assert!(r.rename_detection_error.is_empty());
        wipe(fx.root());
    }

    #[test]
    fn detail_status_entries_are_not_limited_by_the_row_preview_cap() {
        let fx = Fixture::new("complete-changes");
        let d = fx.repo("work");
        for index in 0..(WORKING_TREE_CHANGE_CAP_PER_CATEGORY + 5) {
            std::fs::write(d.join(format!("new-{index:03}.txt")), "new\n").unwrap();
        }

        let row = probe_at(&fx, &d);
        assert_eq!(
            row.working_tree_changes.len(),
            WORKING_TREE_CHANGE_CAP_PER_CATEGORY
        );
        let complete = super::working_tree_status_entries(&d).unwrap();
        assert_eq!(complete.len(), WORKING_TREE_CHANGE_CAP_PER_CATEGORY + 5);
        assert!(complete.iter().all(|entry| {
            entry.index_status == crate::domain::repository::WorkingTreeSideStatus::None
                && entry.worktree_status == crate::domain::repository::WorkingTreeSideStatus::New
        }));
        wipe(fx.root());
    }

    #[test]
    fn push_access_config_is_read_safely_and_gates_batch_pushes() {
        let fx = Fixture::new("push-access");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");

        assert_eq!(probe_at(&fx, &down).push_access, PushAccess::Unknown);
        fx.git(
            &down,
            &[
                "config",
                "--local",
                PushAccess::LEGACY_CONFIG_KEY,
                "writable",
            ],
        );
        let writable = probe_at(&fx, &down);
        assert_eq!(writable.push_access, PushAccess::Writable);
        assert!(!writable.remote_url.is_empty());

        fx.git(
            &down,
            &[
                "config",
                "--local",
                PushAccess::LEGACY_CONFIG_KEY,
                "read0nly",
            ],
        );
        assert_eq!(probe_at(&fx, &down).push_access, PushAccess::Unknown);

        fx.commit(&down, "local.txt", "only here\n");
        fx.git(
            &down,
            &[
                "config",
                "--local",
                PushAccess::LEGACY_CONFIG_KEY,
                "readonly",
            ],
        );
        let readonly = probe_at(&fx, &down);
        assert_eq!(readonly.push_access, PushAccess::Readonly);
        assert_eq!(readonly.ahead, 1);
        assert!(readonly.has_commits_to_push());
        assert!(!readonly.can_push());
        wipe(fx.root());
    }

    /// The row reports the verdict of the remote its batch push targets, read in the same
    /// `git config` call as before, and never a verdict learned from another remote.
    #[test]
    fn push_access_is_the_upstream_remotes_own_record() {
        let fx = Fixture::new("push-access-per-remote");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        fx.remote(&down, "team/ro", &up.display().to_string());
        fx.git(&down, &["fetch", "team/ro"]);
        fx.git(
            &down,
            &["config", &PushAccess::config_key("team/ro"), "readonly"],
        );
        fx.git(
            &down,
            &["config", PushAccess::LEGACY_CONFIG_KEY, "readonly"],
        );

        assert_eq!(
            probe_at(&fx, &down).push_access,
            PushAccess::Unknown,
            "origin has no record; neither another remote's nor an ambiguous legacy one counts"
        );

        fx.git(&down, &["branch", "--set-upstream-to=team/ro/main", "main"]);
        assert_eq!(probe_at(&fx, &down).push_access, PushAccess::Readonly);

        fx.git(&down, &["branch", "--set-upstream-to=origin/main", "main"]);
        fx.git(
            &down,
            &["config", &PushAccess::config_key("origin"), "writable"],
        );
        assert_eq!(probe_at(&fx, &down).push_access, PushAccess::Writable);
        wipe(fx.root());
    }

    /// The row names the remote its verdict is about, and names none when the checked-out
    /// branch has no remote branch to push to: `--push-access` would refuse it there.
    #[test]
    fn the_push_access_remote_is_the_tracked_remote_or_nothing() {
        let fx = Fixture::new("push-access-remote");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        assert_eq!(probe_at(&fx, &down).push_access_remote, "origin");

        fx.git(&down, &["switch", "-c", "local-only"]);
        assert_eq!(probe_at(&fx, &down).push_access_remote, "");

        fx.git(&down, &["branch", "--set-upstream-to=main", "local-only"]);
        assert_eq!(
            probe_at(&fx, &down).push_access_remote,
            "",
            "a local upstream is this repository itself"
        );
        wipe(fx.root());
    }

    #[test]
    fn behind_moves_only_after_fetch() {
        let fx = Fixture::new("behind-after-fetch");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        fx.commit(&down, "mine.txt", "mine\n");
        fx.commit(&up, "theirs.txt", "theirs\n");

        let before = probe_at(&fx, &down);
        assert_eq!(
            (before.ahead, before.behind),
            (1, 0),
            "probing must remain local"
        );
        fx.git(&down, &["fetch", "origin"]);

        let after = probe_at(&fx, &down);
        assert_eq!((after.ahead, after.behind), (1, 1));
        assert!(!after.can_push());
        wipe(fx.root());
    }

    #[test]
    fn the_upstreams_own_remote_wins_over_one_merely_named_origin() {
        let fx = Fixture::new("remote-upstream");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        fx.remote(&down, "fork", "https://example.invalid/fork/r.git");

        // The tracking ref is fabricated rather than fetched: nothing in this suite is
        // allowed to touch the network, and `example.invalid` exists precisely so that it
        // cannot resolve.
        fx.refs(&down, &["refs/remotes/fork/main".to_string()]);
        fx.git(&down, &["branch", "--set-upstream-to=fork/main", "main"]);

        let r = probe_at(&fx, &down);
        assert_eq!(
            r.remote, "example.invalid/fork/r",
            "the branch's own upstream decides which address the row shows. Fall back to \
             origin while an upstream exists and the row names a repository the branch does \
             not actually track."
        );
        wipe(fx.root());
    }

    #[test]
    fn an_ssh_alias_resolves_for_display_and_stays_in_the_url() {
        let fx = Fixture::new("ssh-alias");
        // The resolver reads one configuration per process, cached on first touch. This
        // is the only test in the suite that reaches it — every other fixture remote is
        // a local path or https — so installing the override here is race-free. A second
        // such test must share this one's file.
        let config = fx.root().join("ssh_config");
        std::fs::write(&config, "Host gh-second\n  HostName github.com\n").unwrap();
        *crate::git::ssh_config::TEST_CONFIG_PATH.lock().unwrap() = Some(config.clone());

        let d = fx.repo("aliased");
        fx.remote(&d, "origin", "git@gh-second:AleXbMaximum/AMaxOffer.git");
        let r = probe_at(&fx, &d);
        assert_eq!(
            r.remote, "github.com/AleXbMaximum/AMaxOffer",
            "grouping and labels see the account, not the alias"
        );
        assert_eq!(r.ssh_alias, "gh-second");
        assert_eq!(
            r.remote_url, "git@gh-second:AleXbMaximum/AMaxOffer.git",
            "the clone identity keeps the alias — it is what selects the key"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_remote_that_is_neither_the_upstream_nor_origin_is_not_reported() {
        let fx = Fixture::new("remote-neither");
        let d = fx.repo("odd");
        fx.remote(&d, "fork", "https://example.invalid/fork/r.git");

        let r = probe_at(&fx, &d);
        assert_eq!(
            (r.remote.as_str(), r.remote_url.as_str()),
            ("", ""),
            "with no upstream and no remote called origin there is nothing to single out, so \
             the row shows no address rather than guessing at one"
        );
        assert_eq!(
            r.skip, "main has no upstream",
            "and the skip still says `has no upstream`, not `no remote` — proving that check \
             reads the config list and not whichever remote was picked for display"
        );
        wipe(fx.root());
    }

    #[test]
    fn local_and_remote_branch_listings_both_stop_at_fifty() {
        let fx = Fixture::new("branch-cap");
        let d = fx.repo("many");
        let mut names: Vec<String> = (0..60).map(|i| format!("refs/heads/b{i:02}")).collect();
        names.extend((0..60).map(|i| format!("refs/remotes/origin/r{i:02}")));
        fx.refs(&d, &names);

        let r = probe_at(&fx, &d);
        // The count only, never which fifty: the survivors depend on git's committerdate
        // tie-break across refs that share a commit, which is not a contract of ours.
        assert_eq!(
            r.branches.len(),
            50,
            "the odd repository has hundreds of branches and a menu could not hold them. The \
             cap is what stops one such repository from bloating every scan's JSON."
        );
        assert_eq!(
            r.remote_branches.len(),
            50,
            "the same cap applies to remote branches"
        );
        assert_eq!(
            r.remote_branch_tips.len(),
            r.remote_branches.len(),
            "every displayed remote branch carries one exact local tracking OID"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_remotes_head_pointer_is_not_listed_as_a_branch() {
        let fx = Fixture::new("remote-head");
        let d = fx.repo("pointed");
        fx.refs(
            &d,
            &[
                "refs/remotes/origin/HEAD".to_string(),
                "refs/remotes/origin/main".to_string(),
            ],
        );

        let r = probe_at(&fx, &d);
        assert!(
            !r.remote_branches.iter().any(|b| b.ends_with("/HEAD")),
            "origin/HEAD is a pointer at the default branch, not a branch you can check out. \
             Listing it puts a second entry for the same commit in the switch menu: {:?}",
            r.remote_branches
        );
        assert!(
            r.remote_branches.contains(&"origin/main".to_string()),
            "the real branch beside it still has to be listed: {:?}",
            r.remote_branches
        );
        assert_eq!(
            r.remote_branch_tips,
            [RemoteBranchTip {
                name: "origin/main".into(),
                oid: fx.git(&d, &["rev-parse", "HEAD"]),
            }],
            "the symbolic remote HEAD is excluded while the real branch retains its identity"
        );
        wipe(fx.root());
    }

    #[test]
    fn stash_entries_are_counted_and_summarised() {
        let fx = Fixture::new("stash");
        let d = fx.repo("stashed");
        fx.stash(&d, "first\n");
        fx.stash(&d, "second\n");
        let r = probe_at(&fx, &d);
        assert_eq!(
            r.stash, 2,
            "each reflog entry is one stash, including two entries whose commits happen to \
             share history"
        );
        assert_eq!(
            r.stash_summaries,
            ["stash@{0}: On main: second", "stash@{1}: On main: first"],
            "the overview needs the moving selector and human subject in newest-first order \
             without paying for the full per-entry file inspection"
        );
        wipe(fx.root());
    }

    fn listed(name: &str, upstream: Option<&str>, ahead: Option<i64>) -> UnpushedBranch {
        UnpushedBranch {
            name: name.into(),
            upstream: upstream.map(str::to_string),
            ahead,
        }
    }

    fn names(branches: &[UnpushedBranch]) -> Vec<&str> {
        let mut names: Vec<&str> = branches.iter().map(|b| b.name.as_str()).collect();
        names.sort();
        names
    }

    #[test]
    fn work_on_other_branches_that_their_remote_lacks_is_listed() {
        let fx = Fixture::new("unpushed-branches");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");

        fx.git(&down, &["switch", "-c", "ahead"]);
        fx.commit(&down, "a1.txt", "a1\n");
        fx.git(&down, &["push", "-u", "origin", "ahead"]);
        fx.commit(&down, "a2.txt", "a2\n");

        fx.git(&down, &["switch", "-c", "diverged", "main"]);
        fx.commit(&down, "d1.txt", "d1\n");
        fx.git(&down, &["push", "-u", "origin", "diverged"]);
        fx.git(&down, &["reset", "--hard", "main"]);
        fx.commit(&down, "d2.txt", "d2\n");

        fx.git(&down, &["switch", "-c", "behind-only", "main"]);
        fx.git(&down, &["branch", "-u", "origin/ahead"]);

        fx.git(&down, &["switch", "-c", "gone", "main"]);
        fx.commit(&down, "g.txt", "g\n");
        fx.git(&down, &["push", "-u", "origin", "gone"]);
        fx.git(&down, &["push", "origin", "--delete", "gone"]);

        fx.git(&down, &["switch", "-c", "never-pushed", "main"]);
        fx.commit(&down, "n.txt", "n\n");

        fx.git(&down, &["switch", "-c", "tracks-local", "main"]);
        fx.git(&down, &["branch", "-u", "main"]);
        fx.commit(&down, "l.txt", "l\n");

        fx.git(
            &down,
            &["switch", "-c", "fresh", "origin/main", "--no-track"],
        );

        fx.git(&down, &["switch", "main"]);
        fx.commit(&down, "here.txt", "here\n");

        let r = probe_at(&fx, &down);
        let mut got = r.unpushed_branches.clone();
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(
            got,
            [
                listed("ahead", Some("origin/ahead"), Some(1)),
                listed("diverged", Some("origin/diverged"), Some(1)),
                listed("never-pushed", None, None),
                listed("tracks-local", None, None),
            ],
            "ahead of a live upstream counts whatever it is behind; no remote upstream at all \
             is never published with an unknown count, and being ahead of a local branch \
             publishes nothing. Level or behind-only branches, a gone upstream, a branch whose \
             tip is a remote tip, and the checked-out branch (ahead {}) are all left out",
            r.ahead
        );
        assert_eq!(r.ahead, 1);
        wipe(fx.root());
    }

    #[test]
    fn a_branch_created_from_the_remote_stays_unlisted_after_the_remote_moves_on() {
        let fx = Fixture::new("unpushed-fresh");
        let up = fx.repo("up");
        fx.git(&up, &["switch", "-c", "release"]);
        fx.commit(&up, "rc.txt", "rc\n");
        fx.git(&up, &["switch", "main"]);
        let down = fx.clone_from(&up, "down");
        fx.git(&down, &["branch", "--no-track", "fresh", "origin/main"]);
        fx.git(
            &down,
            &["branch", "--no-track", "from-release", "origin/release"],
        );
        assert!(probe_at(&fx, &down).unpushed_branches.is_empty());

        fx.commit(&up, "more.txt", "more\n");
        fx.git(&up, &["switch", "release"]);
        fx.commit(&up, "fix.txt", "fix\n");
        fx.git(&down, &["pull", "--ff-only"]);
        fx.git(&down, &["fetch", "origin"]);

        let r = probe_at(&fx, &down);
        assert_eq!(
            names(&r.unpushed_branches),
            ["from-release"],
            "`fresh` is no remote tip any more, but HEAD contains it. Containment in other \
             remote refs is not tested at zero extra processes, so `from-release` is the \
             known false positive; changing that is a deliberate cost decision"
        );
        wipe(fx.root());
    }

    #[test]
    fn without_a_remote_no_branch_is_unpublished() {
        let fx = Fixture::new("unpushed-no-remote");
        let d = fx.repo("local");
        fx.git(&d, &["switch", "-c", "idea"]);
        fx.commit(&d, "idea.txt", "idea\n");
        fx.git(&d, &["switch", "main"]);
        assert!(
            probe_at(&fx, &d).unpushed_branches.is_empty(),
            "there is nowhere to publish to, and the row already says `no remote`"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_detached_or_unborn_head_still_lists_the_branches_holding_work() {
        let fx = Fixture::new("unpushed-detached");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        fx.commit(&down, "mine.txt", "mine\n");
        fx.git(&down, &["switch", "-c", "never-pushed"]);
        fx.commit(&down, "n.txt", "n\n");
        fx.git(&down, &["branch", "--no-track", "fresh", "origin/main"]);
        fx.git(&down, &["switch", "--detach", "origin/main"]);

        let detached = probe_at(&fx, &down);
        let mut got = detached.unpushed_branches.clone();
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(
            got,
            [
                listed("main", Some("origin/main"), Some(1)),
                listed("never-pushed", None, None),
            ],
            "nothing is checked out here, so main is one of the other branches"
        );

        fx.git(&down, &["switch", "--orphan", "blank"]);
        let unborn = probe_at(&fx, &down);
        assert_eq!(
            names(&unborn.unpushed_branches),
            ["main", "never-pushed"],
            "HEAD has no commit to test containment against, which leaves the tip test: \
             `fresh` is origin/main's tip and stays out"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_branch_another_work_tree_has_checked_out_is_left_to_that_row() {
        let fx = Fixture::new("unpushed-busy");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        let wt = fx.worktree_of(&down, "side");
        fx.commit(&wt, "side.txt", "side\n");
        fx.git(&down, &["branch", "idle"]);
        fx.git(&wt, &["switch", "--detach"]);
        fx.git(&down, &["switch", "idle"]);
        fx.commit(&down, "idle.txt", "idle\n");
        fx.git(&down, &["switch", "main"]);
        fx.git(&wt, &["switch", "side"]);

        let main = probe_at(&fx, &down);
        let side = probe_at(&fx, &wt);
        assert_eq!(names(&main.unpushed_branches), ["idle"]);
        assert_eq!(
            names(&side.unpushed_branches),
            ["idle"],
            "both rows of the family report the branch nobody has checked out; neither \
             reports the other's checkout"
        );
        wipe(fx.root());
    }

    #[test]
    fn unpushed_branches_reach_the_json_with_null_for_an_unknown_count() {
        let fx = Fixture::new("unpushed-json");
        let up = fx.repo("up");
        let down = fx.clone_from(&up, "down");
        fx.git(&down, &["switch", "-c", "never-pushed"]);
        fx.commit(&down, "n.txt", "n\n");
        fx.git(&down, &["switch", "main"]);

        assert!(probe_at(&fx, &down).to_json().contains(
            r#""unpushedBranches":[{"name":"never-pushed","upstream":null,"ahead":null}]"#
        ));
        wipe(fx.root());
    }
}
