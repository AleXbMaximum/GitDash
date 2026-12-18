use super::{guard, HistoryOpts, Op};
use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

pub(super) struct PreparedIntegration {
    pub(super) pinned: String,
    pub(super) branch: Option<String>,
}

pub(super) fn prepare_integration(
    repo: &Repo,
    op: &Op,
    target: &str,
    opts: &HistoryOpts,
    replayed_commits: bool,
) -> Result<PreparedIntegration, OpResult> {
    let dir = Path::new(&repo.path);
    let operation = if replayed_commits { "rebase" } else { "merge" };
    guard_clean_index(repo, dir, operation)?;
    let before = guard::checkout_identity(dir).map_err(|reason| {
        res(
            repo,
            Status::Failed,
            format!("couldn't prepare the history operation: {reason}"),
        )
    })?;
    let pinned = git::rev::resolve_commit(dir, opts.expected_target.as_deref().unwrap_or(target))
        .map_err(|reason| {
        res(
            repo,
            Status::Failed,
            format!("couldn't resolve {target} before the history operation: {reason}"),
        )
    })?;
    let collisions =
        local_overwrite_paths(dir, &before.head, &pinned, replayed_commits).map_err(|reason| {
            res(
                repo,
                Status::Failed,
                format!("couldn't safely plan the history operation: {reason}"),
            )
        })?;
    if !collisions.is_empty() {
        return Err(res(
            repo,
            Status::Manual,
            format!(
                "Stopped before {operation}: {} local {} would be overwritten by {target}: {}. Move {} first, then refresh and confirm again",
                if replayed_commits { "New" } else { "ignored" },
                if collisions.len() == 1 { "path" } else { "paths" },
                path_preview(&collisions),
                if collisions.len() == 1 { "it" } else { "them" },
            ),
        ));
    }

    if let Some(result) = guard::guard_identity(repo, op, opts) {
        return Err(result);
    }
    let after = guard::checkout_identity(dir).map_err(|reason| {
        res(
            repo,
            Status::Failed,
            format!("couldn't make the final checkout safety check: {reason}"),
        )
    })?;
    if before.branch != after.branch || before.head != after.head {
        return Err(res(
            repo,
            Status::Manual,
            "Stopped: the checked-out branch or HEAD changed while the history operation was being prepared; refresh and confirm again",
        ));
    }
    // Planning performs several Git reads. Repeat the index check so work staged by
    // another client during that window cannot be folded into the confirmed operation.
    guard_clean_index(repo, dir, operation)?;
    Ok(PreparedIntegration {
        pinned,
        branch: after.branch,
    })
}

fn guard_clean_index(repo: &Repo, dir: &Path, operation: &str) -> Result<(), OpResult> {
    let out = git::command::run(
        dir,
        &[
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--diff-filter=ACDMRTUXB",
            "--",
        ],
    );
    if !out.ok() {
        return Err(res(
            repo,
            Status::Failed,
            format!(
                "couldn't inspect the staged changes before {operation}: {}",
                out.err_reason()
            ),
        ));
    }
    let staged = nul_paths(&out.stdout);
    if staged.is_empty() {
        return Ok(());
    }
    Err(res(
        repo,
        Status::Manual,
        format!(
            "Stopped before {operation}: the index has staged {}: {}. Commit, unstage or stash {} first, then refresh and confirm again",
            if staged.len() == 1 { "change" } else { "changes" },
            path_preview(&staged),
            if staged.len() == 1 { "it" } else { "them" },
        ),
    ))
}

fn local_overwrite_paths(
    dir: &Path,
    head: &str,
    target: &str,
    replayed_commits: bool,
) -> Result<Vec<String>, String> {
    let ignored = git::command::run(
        dir,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "-z",
            "--",
        ],
    );
    if !ignored.ok() {
        return Err(ignored.err_reason());
    }
    let mut local = nul_paths(&ignored.stdout);
    if replayed_commits {
        let untracked = git::command::run(
            dir,
            &["ls-files", "--others", "--exclude-standard", "-z", "--"],
        );
        if !untracked.ok() {
            return Err(untracked.err_reason());
        }
        local.extend(nul_paths(&untracked.stdout));
    }
    local.sort_unstable();
    local.dedup();
    if local.is_empty() {
        return Ok(Vec::new());
    }
    let ignore_case = repository_ignores_case(dir)?;

    if replayed_commits {
        rebase_overwrite_paths(dir, head, target, &local, ignore_case)
    } else {
        let tree = merge_tree(dir, head, target, None)?;
        collisions_with_tree_change(dir, head, &tree, &local, ignore_case)
    }
}

fn repository_ignores_case(dir: &Path) -> Result<bool, String> {
    let out = git::command::run(dir, &["config", "--type=bool", "--get", "core.ignoreCase"]);
    match (out.code, out.text()) {
        (0, "true") => Ok(true),
        (0, "false") => Ok(false),
        (1, "") if out.stderr.trim().is_empty() => Ok(false),
        (0, _) => Err("git returned an invalid core.ignoreCase value".to_string()),
        _ => {
            let reason = out.err_reason();
            Err(if reason.is_empty() {
                "couldn't read core.ignoreCase".to_string()
            } else {
                reason
            })
        }
    }
}

fn rebase_overwrite_paths(
    dir: &Path,
    head: &str,
    target: &str,
    local: &[String],
    ignore_case: bool,
) -> Result<Vec<String>, String> {
    let ancestor = git::command::run(dir, &["merge-base", "--is-ancestor", target, head]);
    match ancestor.code {
        0 => return Ok(Vec::new()),
        1 => {}
        _ => return Err(ancestor.err_reason()),
    }

    let mut collisions = collisions_with_tree_change(dir, head, target, local, ignore_case)?;
    if !collisions.is_empty() {
        return Ok(collisions);
    }

    // This is the same default todo the forced merge-backend rebase below executes: merge
    // commits are flattened and patch-equivalent commits already upstream are omitted.
    let range = format!("{target}...{head}");
    let todo = git::command::run(
        dir,
        &[
            "rev-list",
            "--reverse",
            "--topo-order",
            "--no-merges",
            "--right-only",
            "--cherry-pick",
            "--parents",
            &range,
        ],
    );
    if !todo.ok() {
        return Err(todo.err_reason());
    }

    let mut virtual_head = target.to_string();
    for line in todo.lines() {
        let mut fields = line.split_whitespace();
        let commit = fields
            .next()
            .ok_or_else(|| "git returned a malformed rebase plan".to_string())?;
        let parent = match fields.next() {
            Some(parent) => parent.to_string(),
            // A root commit has no parent to replay against, so the merge base is the empty
            // tree — carried as a commit, because `--merge-base` will not take a tree either.
            None => commit_for_tree(dir, &empty_tree(dir)?)?,
        };
        if fields.next().is_some() {
            return Err("git returned a merge commit in a no-merges rebase plan".to_string());
        }
        let next_tree = merge_tree(dir, &virtual_head, commit, Some(&parent))?;
        collisions.extend(collisions_with_tree_change(
            dir,
            &virtual_head,
            &next_tree,
            local,
            ignore_case,
        )?);
        if !collisions.is_empty() {
            break;
        }
        virtual_head = commit_for_tree(dir, &next_tree)?;
    }
    collisions.sort_unstable();
    collisions.dedup();
    Ok(collisions)
}

fn merge_tree(dir: &Path, left: &str, right: &str, base: Option<&str>) -> Result<String, String> {
    let base_arg = base.map(|value| format!("--merge-base={value}"));
    let mut args = vec!["merge-tree", "--write-tree", "--no-messages"];
    if let Some(value) = base_arg.as_deref() {
        args.push(value);
    }
    args.extend([left, right]);
    let out = git::command::run(dir, &args);
    if out.code != 0 && out.code != 1 {
        return Err(out.err_reason());
    }
    let tree = out.stdout.lines().next().unwrap_or_default().trim();
    if !matches!(tree.len(), 40 | 64) || !tree.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        // A conflicted merge and a refused one both exit 1, and only the conflict writes a
        // tree. Without git's own diagnostic here, a refusal reads as "no result tree" and
        // says nothing about why.
        let reason = out.err_reason();
        return Err(if reason.trim().is_empty() {
            "git merge-tree did not return a result tree".to_string()
        } else {
            reason
        });
    }
    Ok(tree.to_string())
}

fn empty_tree(dir: &Path) -> Result<String, String> {
    let out = git::command::run(dir, &["mktree"]);
    if out.ok() && !out.text().is_empty() {
        Ok(out.text().to_string())
    } else {
        Err(out.err_reason())
    }
}

/// Wraps a planning tree so `git merge-tree` will take it.
///
/// `git merge-tree` merges commits, not trees: it dereferences both sides and the
/// `--merge-base` it is given, and refuses anything that is not a commit. Two places in the
/// plan hold a tree — the result of the previous step, and the empty tree standing in as the
/// merge base for a root commit — so both have to be carried as commits. The wrapper is never
/// referenced and its ancestry never read, because every merge passes an explicit
/// `--merge-base`; it therefore needs no parent. The identity is fixed rather than inherited so
/// planning still works in a repository that has none configured.
fn commit_for_tree(dir: &Path, tree: &str) -> Result<String, String> {
    let out = git::command::run_with_config(
        dir,
        &[("user.name", "GitDash"), ("user.email", "gitdash@invalid")],
        &["commit-tree", tree, "-m", "gitdash rebase plan"],
    );
    if out.ok() && !out.text().is_empty() {
        Ok(out.text().to_string())
    } else {
        Err(out.err_reason())
    }
}

fn collisions_with_tree_change(
    dir: &Path,
    before: &str,
    after: &str,
    local: &[String],
    ignore_case: bool,
) -> Result<Vec<String>, String> {
    let out = git::command::run(
        dir,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--diff-filter=ACMRTUXB",
            before,
            after,
            "--",
        ],
    );
    if !out.ok() {
        return Err(out.err_reason());
    }
    let changed = nul_paths(&out.stdout);

    let mut collisions: Vec<String> = local
        .iter()
        .filter(|local| {
            changed
                .iter()
                .any(|incoming| path_overlaps(local, incoming, ignore_case))
        })
        .cloned()
        .collect();
    collisions.sort_unstable();
    collisions.dedup();
    Ok(collisions)
}

fn nul_paths(output: &str) -> Vec<String> {
    output
        .split('\0')
        .map(|path| path.trim_end_matches('/'))
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect()
}

fn path_overlaps(left: &str, right: &str, ignore_case: bool) -> bool {
    paths_equal(left, right, ignore_case)
        || path_is_below(left, right, ignore_case)
        || path_is_below(right, left, ignore_case)
}

fn path_is_below(path: &str, directory: &str, ignore_case: bool) -> bool {
    path.as_bytes().get(directory.len()) == Some(&b'/')
        && path
            .get(..directory.len())
            .is_some_and(|prefix| paths_equal(prefix, directory, ignore_case))
}

fn paths_equal(left: &str, right: &str, ignore_case: bool) -> bool {
    if ignore_case {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

fn path_preview(paths: &[String]) -> String {
    let mut shown: Vec<String> = paths
        .iter()
        .take(3)
        .map(|path| format!("{path:?}"))
        .collect();
    if paths.len() > shown.len() {
        shown.push(format!("and {} more", paths.len() - shown.len()));
    }
    shown.join(", ")
}

#[cfg(test)]
mod tests {
    use super::super::actions::{in_progress, rebase_in_progress};
    use super::super::fixture::{init, opts, repo_at, scratch, sh, text};
    use super::super::{run, Op};
    use super::*;
    use crate::domain::operation::Status;

    #[test]
    fn path_overlap_obeys_case_rules_for_exact_and_ancestor_matches() {
        assert!(path_overlaps("Foo", "foo", true));
        assert!(path_overlaps("Cache/local.txt", "cache", true));
        assert!(path_overlaps("Cache", "cache/incoming.txt", true));
        assert!(!path_overlaps("Foo", "foo", false));
        assert!(!path_overlaps("Cache/local.txt", "cache", false));
        assert!(!path_overlaps("Cache", "cache/incoming.txt", false));
        assert!(!path_overlaps("cache-a", "cache", true));
    }

    #[test]
    fn a_malformed_ignore_case_setting_is_a_planning_error() {
        let root = scratch("malformed-ignore-case");
        init(&root);
        sh(&root, &["config", "core.ignoreCase", "not-a-boolean"]);

        let error = repository_ignores_case(&root).unwrap_err();

        assert!(error.contains("bad boolean config value"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_stops_before_an_incoming_path_overwrites_an_ignored_file() {
        let root = scratch("merge-ignored");
        init(&root);
        std::fs::write(root.join(".git/info/exclude"), "blocked.txt\n").unwrap();
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("blocked.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "-f", "blocked.txt"]);
        sh(&root, &["commit", "-qm", "incoming file"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("blocked.txt"), "local ignored\n").unwrap();
        let head = text(&root, &["rev-parse", "HEAD"]);

        let result = run(&repo_at(&root), &Op::Merge("incoming".to_string()), &opts());

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("ignored local path"));
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read_to_string(root.join("blocked.txt")).unwrap(),
            "local ignored\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_stops_before_unrelated_staged_work_can_enter_the_result() {
        let root = scratch("merge-staged");
        init(&root);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("incoming.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "incoming.txt"]);
        sh(&root, &["commit", "-qm", "incoming change"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("local.txt"), "local\n").unwrap();
        sh(&root, &["add", "local.txt"]);
        sh(&root, &["commit", "-qm", "local change"]);
        std::fs::write(root.join("staged.txt"), "staged\n").unwrap();
        sh(&root, &["add", "staged.txt"]);
        let head = text(&root, &["rev-parse", "HEAD"]);

        let result = run(&repo_at(&root), &Op::Merge("incoming".to_string()), &opts());

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("staged.txt"));
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            text(&root, &["diff", "--cached", "--name-only"]),
            "staged.txt"
        );
        assert!(!in_progress(&root, "MERGE_HEAD"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_matches_an_ignored_path_using_the_repository_case_rules() {
        let root = scratch("merge-ignore-case");
        init(&root);
        sh(&root, &["config", "core.ignoreCase", "true"]);
        std::fs::write(root.join(".git/info/exclude"), "Foo\n").unwrap();
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("foo"), "incoming\n").unwrap();
        sh(&root, &["add", "-f", "foo"]);
        sh(&root, &["commit", "-qm", "incoming case variant"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("local.txt"), "local commit\n").unwrap();
        sh(&root, &["add", "local.txt"]);
        sh(&root, &["commit", "-qm", "diverge locally"]);
        std::fs::write(root.join("Foo"), "local ignored\n").unwrap();
        let head = text(&root, &["rev-parse", "HEAD"]);

        let result = run(&repo_at(&root), &Op::Merge("incoming".to_string()), &opts());

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("Foo"));
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read_to_string(root.join("Foo")).unwrap(),
            "local ignored\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_does_not_block_an_ignored_path_unchanged_on_the_other_side() {
        let root = scratch("merge-unrelated-ignored");
        init(&root);
        std::fs::write(root.join("kept.txt"), "base\n").unwrap();
        sh(&root, &["add", "kept.txt"]);
        sh(&root, &["commit", "-qm", "tracked file"]);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("incoming.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "incoming.txt"]);
        sh(&root, &["commit", "-qm", "incoming change"]);
        sh(&root, &["switch", "-q", "main"]);
        sh(&root, &["rm", "-q", "kept.txt"]);
        sh(&root, &["commit", "-qm", "remove tracked file"]);
        std::fs::write(root.join(".git/info/exclude"), "kept.txt\n").unwrap();
        std::fs::write(root.join("kept.txt"), "local ignored\n").unwrap();

        let result = run(&repo_at(&root), &Op::Merge("incoming".to_string()), &opts());

        assert_eq!(result.status, Status::Merged);
        assert_eq!(
            std::fs::read_to_string(root.join("kept.txt")).unwrap(),
            "local ignored\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_stops_before_a_replayed_commit_overwrites_an_ignored_file() {
        let root = scratch("rebase-transient-ignored");
        init(&root);
        std::fs::write(root.join(".git/info/exclude"), "transient.txt\n").unwrap();
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("incoming.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "incoming.txt"]);
        sh(&root, &["commit", "-qm", "incoming change"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("transient.txt"), "committed\n").unwrap();
        sh(&root, &["add", "-f", "transient.txt"]);
        sh(&root, &["commit", "-qm", "add transient file"]);
        sh(&root, &["rm", "-q", "transient.txt"]);
        sh(&root, &["commit", "-qm", "remove transient file"]);
        std::fs::write(root.join("transient.txt"), "local ignored\n").unwrap();
        let head = text(&root, &["rev-parse", "HEAD"]);

        let result = run(
            &repo_at(&root),
            &Op::Rebase("incoming".to_string()),
            &opts(),
        );

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("New local path"));
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read_to_string(root.join("transient.txt")).unwrap(),
            "local ignored\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_matches_case_folded_ancestor_paths_without_touching_the_worktree() {
        let root = scratch("rebase-ignore-case-directory");
        init(&root);
        sh(&root, &["config", "core.ignoreCase", "true"]);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("cache"), "incoming file\n").unwrap();
        sh(&root, &["add", "cache"]);
        sh(&root, &["commit", "-qm", "incoming file"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("local.txt"), "local commit\n").unwrap();
        sh(&root, &["add", "local.txt"]);
        sh(&root, &["commit", "-qm", "diverge locally"]);
        std::fs::write(root.join(".git/info/exclude"), "Cache/\n").unwrap();
        std::fs::create_dir(root.join("Cache")).unwrap();
        std::fs::write(root.join("Cache/local.txt"), "local ignored\n").unwrap();
        let head = text(&root, &["rev-parse", "HEAD"]);

        let result = run(
            &repo_at(&root),
            &Op::Rebase("incoming".to_string()),
            &opts(),
        );

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("Cache/local.txt"));
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read_to_string(root.join("Cache/local.txt")).unwrap(),
            "local ignored\n"
        );
        assert!(!rebase_in_progress(&root));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_protects_an_untracked_file_that_a_replayed_commit_will_ignore() {
        let root = scratch("rebase-changing-ignore");
        init(&root);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("incoming.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "incoming.txt"]);
        sh(&root, &["commit", "-qm", "incoming change"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join(".gitignore"), "blocked.txt\n").unwrap();
        sh(&root, &["add", ".gitignore"]);
        sh(&root, &["commit", "-qm", "ignore transient path"]);
        std::fs::write(root.join("blocked.txt"), "committed\n").unwrap();
        sh(&root, &["add", "-f", "blocked.txt"]);
        sh(&root, &["commit", "-qm", "track ignored path"]);
        sh(&root, &["rm", "-q", "blocked.txt", ".gitignore"]);
        sh(&root, &["commit", "-qm", "remove transient path"]);
        std::fs::write(root.join("blocked.txt"), "local untracked\n").unwrap();
        let head = text(&root, &["rev-parse", "HEAD"]);

        let result = run(
            &repo_at(&root),
            &Op::Rebase("incoming".to_string()),
            &opts(),
        );

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("New local path"));
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read_to_string(root.join("blocked.txt")).unwrap(),
            "local untracked\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_predicts_an_incoming_path_through_a_directory_rename() {
        let root = scratch("merge-directory-rename");
        init(&root);
        std::fs::create_dir(root.join("dir1")).unwrap();
        std::fs::write(root.join("dir1/existing.txt"), "base\n").unwrap();
        sh(&root, &["add", "dir1/existing.txt"]);
        sh(&root, &["commit", "-qm", "base directory"]);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("dir1/new.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "dir1/new.txt"]);
        sh(&root, &["commit", "-qm", "incoming file"]);
        sh(&root, &["switch", "-q", "main"]);
        sh(&root, &["mv", "dir1", "dir2"]);
        sh(&root, &["commit", "-qm", "rename directory"]);
        std::fs::write(root.join(".git/info/exclude"), "dir2/new.txt\n").unwrap();
        std::fs::write(root.join("dir2/new.txt"), "local ignored\n").unwrap();

        let result = run(&repo_at(&root), &Op::Merge("incoming".to_string()), &opts());

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("dir2/new.txt"));
        assert_eq!(
            std::fs::read_to_string(root.join("dir2/new.txt")).unwrap(),
            "local ignored\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_predicts_a_replayed_path_through_a_directory_rename() {
        let root = scratch("rebase-directory-rename");
        init(&root);
        std::fs::create_dir(root.join("dir1")).unwrap();
        std::fs::write(root.join("dir1/existing.txt"), "base\n").unwrap();
        sh(&root, &["add", "dir1/existing.txt"]);
        sh(&root, &["commit", "-qm", "base directory"]);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        sh(&root, &["mv", "dir1", "dir2"]);
        sh(&root, &["commit", "-qm", "rename directory"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("dir1/new.txt"), "replayed\n").unwrap();
        sh(&root, &["add", "dir1/new.txt"]);
        sh(&root, &["commit", "-qm", "replayed file"]);
        std::fs::write(root.join(".git/info/exclude"), "dir2/new.txt\n").unwrap();
        std::fs::create_dir_all(root.join("dir2")).unwrap();
        std::fs::write(root.join("dir2/new.txt"), "local ignored\n").unwrap();

        let result = run(
            &repo_at(&root),
            &Op::Rebase("incoming".to_string()),
            &opts(),
        );

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("dir2/new.txt"));
        assert_eq!(
            std::fs::read_to_string(root.join("dir2/new.txt")).unwrap(),
            "local ignored\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_protects_files_inside_an_ignored_embedded_repository() {
        let root = scratch("merge-embedded-repository");
        init(&root);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::create_dir(root.join("embedded")).unwrap();
        std::fs::write(root.join("embedded/file.txt"), "incoming\n").unwrap();
        sh(&root, &["add", "embedded/file.txt"]);
        sh(&root, &["commit", "-qm", "incoming embedded path"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join(".git/info/exclude"), "embedded/\n").unwrap();
        std::fs::create_dir(root.join("embedded")).unwrap();
        sh(&root.join("embedded"), &["init", "-q"]);
        std::fs::write(root.join("embedded/file.txt"), "nested uncommitted\n").unwrap();

        let result = run(&repo_at(&root), &Op::Merge("incoming".to_string()), &opts());

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("embedded"));
        assert_eq!(
            std::fs::read_to_string(root.join("embedded/file.txt")).unwrap(),
            "nested uncommitted\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_does_not_block_paths_touched_only_by_patch_equivalent_commits() {
        let root = scratch("rebase-patch-equivalent");
        init(&root);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("transient.txt"), "same patch\n").unwrap();
        sh(&root, &["add", "transient.txt"]);
        sh(&root, &["commit", "-qm", "target adds transient"]);
        sh(&root, &["rm", "-q", "transient.txt"]);
        sh(&root, &["commit", "-qm", "target removes transient"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("transient.txt"), "same patch\n").unwrap();
        sh(&root, &["add", "transient.txt"]);
        sh(&root, &["commit", "-qm", "local adds transient"]);
        sh(&root, &["rm", "-q", "transient.txt"]);
        sh(&root, &["commit", "-qm", "local removes transient"]);
        std::fs::write(root.join("unique.txt"), "unique\n").unwrap();
        sh(&root, &["add", "unique.txt"]);
        sh(&root, &["commit", "-qm", "unique local change"]);
        std::fs::write(root.join("transient.txt"), "local untracked\n").unwrap();

        let result = run(
            &repo_at(&root),
            &Op::Rebase("incoming".to_string()),
            &opts(),
        );

        assert_eq!(result.status, Status::Rebased);
        assert_eq!(result.head_oid, text(&root, &["rev-parse", "HEAD"]));
        assert_eq!(
            std::fs::read_to_string(root.join("transient.txt")).unwrap(),
            "local untracked\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_plans_past_an_early_conflict_to_protect_a_later_local_path() {
        let root = scratch("rebase-after-conflict");
        init(&root);
        std::fs::write(root.join("conflict.txt"), "base\n").unwrap();
        sh(&root, &["add", "conflict.txt"]);
        sh(&root, &["commit", "-qm", "conflict base"]);
        sh(&root, &["switch", "-q", "-c", "incoming"]);
        std::fs::write(root.join("conflict.txt"), "incoming\n").unwrap();
        sh(&root, &["commit", "-qam", "incoming conflict"]);
        sh(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("conflict.txt"), "local\n").unwrap();
        sh(&root, &["commit", "-qam", "local conflict"]);
        std::fs::write(root.join(".git/info/exclude"), "blocked.txt\n").unwrap();
        std::fs::write(root.join("blocked.txt"), "committed\n").unwrap();
        sh(&root, &["add", "-f", "blocked.txt"]);
        sh(&root, &["commit", "-qm", "add blocked path"]);
        sh(&root, &["rm", "-q", "blocked.txt"]);
        sh(&root, &["commit", "-qm", "remove blocked path"]);
        std::fs::write(root.join("blocked.txt"), "local ignored\n").unwrap();
        let head = text(&root, &["rev-parse", "HEAD"]);

        let result = run(
            &repo_at(&root),
            &Op::Rebase("incoming".to_string()),
            &opts(),
        );

        assert_eq!(result.status, Status::Manual);
        assert!(result.message.contains("blocked.txt"));
        assert_eq!(text(&root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read_to_string(root.join("blocked.txt")).unwrap(),
            "local ignored\n"
        );
        assert!(!rebase_in_progress(&root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
