//! Aggregate staged, unstaged and untracked line churn without loading patch bodies.

use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

pub(super) fn read_into(repo: &mut Repo, dir: &Path, untracked_paths: &[Vec<u8>]) {
    // Match the detail pane's two-sided reading: the index against HEAD, plus the working
    // tree against the index. A file edited, staged, then edited again has two real diffs;
    // comparing HEAD straight to the working tree could cancel them and claim zero lines.
    // Untracked text is the third side: an empty baseline against the file on disk. It is
    // deliberately not folded into `git diff`, which cannot see an untracked path.
    repo.insertions = 0;
    repo.deletions = 0;
    repo.diff_stats_known = true;
    repo.diff_stats_error.clear();
    repo.rename_detection_complete = true;
    repo.rename_detection_error.clear();
    for (changed, staged) in [(repo.staged, true), (repo.unstaged, false)] {
        if changed == 0 {
            continue;
        }
        let stats = match read_diff_stats(dir, staged) {
            Ok(stats) => stats,
            Err(error) => {
                let side = if staged { "staged" } else { "unstaged" };
                let message = match error {
                    DiffStatsError::Git(reason) => {
                        format!("Couldn't read {side} diff statistics: {reason}")
                    }
                    DiffStatsError::Malformed => {
                        format!("Couldn't read {side} diff statistics: git returned malformed numstat output")
                    }
                    DiffStatsError::Overflow => "Diff line totals are too large to report".into(),
                    DiffStatsError::RenameDetectionIncomplete => {
                        let message = git::rename_detection::incomplete_message(if staged {
                            "Staged"
                        } else {
                            "Working-tree"
                        });
                        repo.rename_detection_complete = false;
                        repo.rename_detection_error = message.clone();
                        message
                    }
                };
                mark_diff_stats_unknown(repo, message);
                break;
            }
        };
        let Some(insertions) = repo.insertions.checked_add(stats.insertions) else {
            mark_diff_stats_unknown(repo, "Diff line totals are too large to report".into());
            break;
        };
        let Some(deletions) = repo.deletions.checked_add(stats.deletions) else {
            mark_diff_stats_unknown(repo, "Diff line totals are too large to report".into());
            break;
        };
        repo.insertions = insertions;
        repo.deletions = deletions;
    }
    if !repo.diff_stats_known || untracked_paths.is_empty() {
        return;
    }

    let files = match git::working_tree::untracked_text(dir, untracked_paths) {
        Ok(files) => files,
        Err(error) => {
            mark_diff_stats_unknown(repo, error);
            return;
        }
    };
    for file in files {
        let Ok(lines) = i64::try_from(file.stats.lines) else {
            mark_diff_stats_unknown(repo, "Diff line totals are too large to report".into());
            return;
        };
        let Some(insertions) = repo.insertions.checked_add(lines) else {
            mark_diff_stats_unknown(repo, "Diff line totals are too large to report".into());
            return;
        };
        repo.insertions = insertions;
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct DiffStats {
    insertions: i64,
    deletions: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DiffStatsError {
    Git(String),
    Malformed,
    Overflow,
    RenameDetectionIncomplete,
}

fn mark_diff_stats_unknown(repo: &mut Repo, reason: String) {
    repo.diff_stats_known = false;
    repo.diff_stats_error = reason;
    repo.insertions = 0;
    repo.deletions = 0;
}

/// Read one side of the working tree's line churn without bringing back a patch body.
fn read_diff_stats(dir: &Path, staged: bool) -> Result<DiffStats, DiffStatsError> {
    // Git renders a changed 160000 gitlink as a synthetic one-line deletion plus insertion.
    // It is a changed file for the status partition, but a commit-object ID is not source
    // text, so suppress submodule bodies explicitly on both sides of the working tree.
    let mut args = vec![
        "diff",
        "--numstat",
        "-z",
        "--find-renames",
        "--ignore-submodules=all",
    ];
    if staged {
        args.push("--cached");
    }
    let out = git::command::run_raw_with_config(dir, git::rename_detection::CONFIG, &args);
    if !out.ok() {
        let reason = out.err_reason();
        return Err(DiffStatsError::Git(if reason.is_empty() {
            "git exited without an error message".into()
        } else {
            reason
        }));
    }
    if git::rename_detection::exhaustive_detection_was_skipped(&out.stderr) {
        return Err(DiffStatsError::RenameDetectionIncomplete);
    }
    parse_numstat(&out.stdout)
}

/// NUL-delimited `12\t3\tpath\0`, with `-\t-\tpath\0` for a binary file.
///
/// A rename/copy has an empty third cell followed by its source and destination as two more
/// NUL-delimited fields. Any malformed row makes the aggregate unknown rather than quietly
/// turning a partial answer into zero. Paths stay as bytes because a Git pathname need not
/// be UTF-8 and can contain tabs or newlines.
fn parse_numstat(mut input: &[u8]) -> Result<DiffStats, DiffStatsError> {
    let mut total = DiffStats::default();
    while !input.is_empty() {
        let insertions = take_field(&mut input, b'\t')?;
        let deletions = take_field(&mut input, b'\t')?;
        let path = take_field(&mut input, 0)?;
        if path.is_empty() {
            // Under `--numstat -z`, only a rename/copy has an empty path cell. Consume both
            // paths even though the aggregate does not need their spelling, so truncated
            // machine output cannot be mistaken for a complete result.
            let source = take_field(&mut input, 0)?;
            let destination = take_field(&mut input, 0)?;
            if source.is_empty() || destination.is_empty() {
                return Err(DiffStatsError::Malformed);
            }
        }
        if insertions == b"-" && deletions == b"-" {
            continue;
        }
        if insertions == b"-" || deletions == b"-" {
            return Err(DiffStatsError::Malformed);
        }
        let insertions = parse_numstat_count(insertions)?;
        let deletions = parse_numstat_count(deletions)?;
        total.insertions = total
            .insertions
            .checked_add(insertions)
            .ok_or(DiffStatsError::Overflow)?;
        total.deletions = total
            .deletions
            .checked_add(deletions)
            .ok_or(DiffStatsError::Overflow)?;
    }
    Ok(total)
}

fn take_field<'a>(input: &mut &'a [u8], delimiter: u8) -> Result<&'a [u8], DiffStatsError> {
    let Some(end) = input.iter().position(|byte| *byte == delimiter) else {
        return Err(DiffStatsError::Malformed);
    };
    let (field, rest) = input.split_at(end);
    *input = &rest[1..];
    Ok(field)
}

fn parse_numstat_count(cell: &[u8]) -> Result<i64, DiffStatsError> {
    if cell.is_empty() || !cell.iter().all(u8::is_ascii_digit) {
        return Err(DiffStatsError::Malformed);
    }
    std::str::from_utf8(cell)
        .expect("an ASCII-digit cell is valid UTF-8")
        .parse()
        .map_err(|_| DiffStatsError::Overflow)
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{probe_at, wipe, Fixture};
    use super::{parse_numstat, DiffStats, DiffStatsError};
    use std::path::{Path, PathBuf};

    fn stage_inexact_renames(fx: &Fixture, repo: &Path, count: usize) {
        let source = repo.join("source");
        let destination = repo.join("destination");
        std::fs::create_dir_all(&source).unwrap();
        for index in 0..count {
            let body: String = (0..20)
                .map(|line| format!("file {index:04} original line {line:02}\n"))
                .collect();
            std::fs::write(source.join(format!("source-{index:04}.txt")), body).unwrap();
        }
        fx.git(repo, &["add", "--all"]);
        fx.git(repo, &["commit", "-m", "seed rename candidates"]);

        std::fs::create_dir_all(&destination).unwrap();
        for index in 0..count {
            let old = source.join(format!("source-{index:04}.txt"));
            let new = destination.join(format!("target-{index:04}.txt"));
            std::fs::rename(old, &new).unwrap();
            let mut body = std::fs::read_to_string(&new).unwrap();
            body.push_str("one added line\n");
            std::fs::write(new, body).unwrap();
        }
        fx.git(repo, &["add", "--all"]);
    }

    /// A parent whose checked-out submodule has advanced one commit without staging.
    ///
    /// Build this through real `git submodule` commands: a plain directory plus a fabricated
    /// 160000 index entry cannot exercise Git's dirty-submodule status and diff behavior.
    fn advanced_submodule(fx: &Fixture) -> (PathBuf, PathBuf) {
        let dependency = fx.repo("dependency");
        let parent = fx.repo("work");
        let dependency_arg = dependency.display().to_string();
        fx.git(
            &parent,
            &["submodule", "add", "--", &dependency_arg, "module"],
        );
        fx.git(&parent, &["commit", "-m", "add module"]);
        // Plant a user-level rule that would hide the change. GitDash's explicit status
        // option must override it even though the line-count query intentionally ignores
        // the gitlink body.
        fx.git(&parent, &["config", "submodule.module.ignore", "all"]);

        fx.commit(&dependency, "next.txt", "next\n");
        let next = fx.git(&dependency, &["rev-parse", "HEAD"]);
        let checkout = parent.join("module");
        fx.git(&checkout, &["fetch", "origin"]);
        fx.git(&checkout, &["checkout", "--detach", &next]);
        (parent, checkout)
    }

    #[test]
    fn numstat_sums_text_files_and_ignores_binary_rows() {
        assert_eq!(
            parse_numstat(b"12\t3\ta.txt\00\t4\tb.txt\0-\t-\timage.png\0"),
            Ok(DiffStats {
                insertions: 12,
                deletions: 7
            }),
            "binary files are still in changed_files, but git has no textual line count for \
             them; only the numeric cells contribute to churn"
        );
        assert_eq!(
            parse_numstat(b""),
            Ok(DiffStats::default()),
            "an empty diff is a known zero, not a failed query"
        );
        assert_eq!(
            parse_numstat(b"0\t0\t\0old\tname\n.bin\0new\tname\n.bin\0"),
            Ok(DiffStats::default()),
            "the -z rename shape keeps arbitrary tabs and newlines in both paths"
        );
    }

    #[test]
    fn malformed_numstat_makes_the_whole_aggregate_unknown() {
        for output in [
            b"12\t3".as_slice(),
            b"many\t3\tfile.txt\0",
            b"-\t3\tfile.txt\0",
            b"-1\t0\tfile.txt\0",
            b"1\t0\tfile.txt",
            b"1\t0\t\0old.txt\0",
            b"1\t0\t\0\0new.txt\0",
            b"1\t0\t\0old.txt\0\0",
        ] {
            assert_eq!(
                parse_numstat(output),
                Err(DiffStatsError::Malformed),
                "a partial or rounded-down line count would look authoritative in the row: {output:?}"
            );
        }
    }

    #[test]
    fn overflowing_numstat_is_distinct_from_malformed_output() {
        for output in [
            b"9223372036854775808\t0\ta.txt\0".as_slice(),
            b"9223372036854775807\t0\ta.txt\01\t0\tb.txt\0",
        ] {
            assert_eq!(
                parse_numstat(output),
                Err(DiffStatsError::Overflow),
                "valid numeric output beyond the contract's i64 range has a different reason: {output:?}"
            );
        }
    }

    #[test]
    fn gitlink_sha_and_dirty_states_are_files_with_zero_line_churn() {
        let fx = Fixture::new("gitlink-zero-churn");
        let (parent, checkout) = advanced_submodule(&fx);

        let unstaged = probe_at(&fx, &parent);
        assert_eq!(
            (
                unstaged.staged,
                unstaged.unstaged,
                unstaged.changed_files,
                unstaged.added_files,
                unstaged.modified_files,
                unstaged.deleted_files,
                unstaged.insertions,
                unstaged.deletions,
                unstaged.diff_stats_known,
            ),
            (0, 1, 1, 0, 1, 0, 0, 0, true),
            "an unstaged gitlink SHA change remains a modified file, but a commit-object ID \
             is not a one-line text deletion plus insertion"
        );

        fx.git(&parent, &["add", "--", "module"]);
        let staged = probe_at(&fx, &parent);
        assert_eq!(
            (
                staged.staged,
                staged.unstaged,
                staged.changed_files,
                staged.added_files,
                staged.modified_files,
                staged.deleted_files,
                staged.insertions,
                staged.deletions,
                staged.diff_stats_known,
            ),
            (1, 0, 1, 0, 1, 0, 0, 0, true),
            "staging the gitlink changes only its side of the file-status snapshot, not its \
             zero-churn classification"
        );

        std::fs::write(checkout.join("README.md"), "dirty\n").unwrap();
        let staged_and_dirty = probe_at(&fx, &parent);
        assert_eq!(
            (
                staged_and_dirty.staged,
                staged_and_dirty.unstaged,
                staged_and_dirty.changed_files,
                staged_and_dirty.added_files,
                staged_and_dirty.modified_files,
                staged_and_dirty.deleted_files,
                staged_and_dirty.insertions,
                staged_and_dirty.deletions,
                staged_and_dirty.diff_stats_known,
            ),
            (1, 1, 1, 0, 1, 0, 0, 0, true),
            "a dirty checked-out submodule still contributes one unique modified file and no \
             parent-repository text lines"
        );
        wipe(fx.root());
    }

    #[test]
    fn a_half_staged_file_reaches_the_row_counted_on_both_sides() {
        let fx = Fixture::new("half-staged");
        let d = fx.repo("work");
        fx.staged(&d, "a.txt", "staged\n");
        std::fs::write(d.join("a.txt"), "staged then edited again\n").unwrap();
        let r = probe_at(&fx, &d);

        assert_eq!(
            (
                r.staged,
                r.unstaged,
                r.changed_files,
                r.added_files,
                r.modified_files,
                r.deleted_files,
                r.insertions,
                r.deletions,
                r.diff_stats_known,
            ),
            (1, 1, 1, 1, 0, 0, 2, 1, true),
            "the same case parse_status pins against literal text, carried end to end through \
             a real repository. The new path stays one added file after a later edit, while \
             line churn deliberately adds the staged diff and the later unstaged diff that \
             Details shows separately"
        );
        assert!(r.dirty(), "and a repository in that state counts as dirty");
        wipe(fx.root());
    }

    #[test]
    fn a_rename_is_one_changed_file_even_when_config_disables_rename_detection() {
        let fx = Fixture::new("rename-config");
        let d = fx.repo("work");
        fx.git(&d, &["config", "status.renames", "false"]);
        fx.git(&d, &["mv", "README.md", "RENAMED.md"]);

        let r = probe_at(&fx, &d);
        assert_eq!(
            (
                r.staged,
                r.changed_files,
                r.added_files,
                r.modified_files,
                r.renamed_files,
                r.deleted_files,
                r.insertions,
                r.deletions,
                r.diff_stats_known,
            ),
            (1, 1, 0, 0, 1, 0, 0, 0, true),
            "the probe passes --renames explicitly. Otherwise this local config turns one \
             rename into an added row plus a deleted row, while the Details diff still sees \
             one rename through --find-renames."
        );
        wipe(fx.root());
    }

    #[test]
    fn product_limit_overrides_too_small_repository_limits_on_every_scan_side() {
        let fx = Fixture::new("rename-limit-override");
        let d = fx.repo("work");
        stage_inexact_renames(&fx, &d, 2);
        fx.git(&d, &["config", "status.renameLimit", "1"]);
        fx.git(&d, &["config", "diff.renameLimit", "1"]);

        let r = probe_at(&fx, &d);
        assert_eq!(
            (
                r.staged,
                r.changed_files,
                r.added_files,
                r.modified_files,
                r.renamed_files,
                r.deleted_files,
                r.insertions,
                r.deletions,
                r.diff_stats_known,
                r.rename_detection_complete,
            ),
            (2, 2, 0, 0, 2, 0, 2, 0, true, true)
        );
        assert!(r.rename_detection_error.is_empty());
        wipe(fx.root());
    }

    #[test]
    fn too_many_inexact_candidates_make_rename_and_line_stats_explicitly_incomplete() {
        let fx = Fixture::new("rename-limit-degraded");
        let d = fx.repo("work");
        stage_inexact_renames(&fx, &d, 1_001);
        // A larger repository value would hide the product bound if GitDash inherited it.
        fx.git(&d, &["config", "status.renameLimit", "5000"]);
        fx.git(&d, &["config", "diff.renameLimit", "5000"]);

        let r = probe_at(&fx, &d);
        assert!(!r.rename_detection_complete);
        assert!(!r.diff_stats_known);
        assert_eq!((r.insertions, r.deletions), (0, 0));
        assert!(r.rename_detection_error.contains("1000-file"));
        assert_eq!(r.diff_stats_error, r.rename_detection_error);
        wipe(fx.root());
    }

    #[test]
    fn nested_untracked_files_are_counted_as_files_not_as_one_directory() {
        let fx = Fixture::new("nested-untracked");
        let d = fx.repo("work");
        std::fs::create_dir_all(d.join("new/deep")).unwrap();
        fx.untracked(&d, "new/a.txt");
        fx.untracked(&d, "new/deep/b.txt");

        let r = probe_at(&fx, &d);
        assert_eq!(
            (
                r.untracked,
                r.changed_files,
                r.new_files,
                r.added_files,
                r.modified_files,
                r.deleted_files,
                r.insertions,
                r.deletions,
                r.diff_stats_known
            ),
            (2, 2, 2, 0, 0, 0, 2, 0, true),
            "the all-files status mode expands the directory summary into the two files the \
             row promises to count. Each text file uses an empty baseline, so both `loose` \
             lines are additions."
        );
        wipe(fx.root());
    }

    #[test]
    fn an_unstaged_move_is_a_balanced_add_and_delete_until_git_knows_it_is_a_rename() {
        let fx = Fixture::new("unstaged-move");
        let d = fx.repo("work");
        std::fs::create_dir_all(d.join("new")).unwrap();
        std::fs::rename(d.join("README.md"), d.join("new/README.md")).unwrap();

        let r = probe_at(&fx, &d);
        assert_eq!(
            (
                r.changed_files,
                r.new_files,
                r.added_files,
                r.modified_files,
                r.deleted_files,
                r.insertions,
                r.deletions,
                r.diff_stats_known,
            ),
            (2, 1, 0, 0, 1, 1, 1, true),
            "before staging, Git reports the old path as deleted and the new path as \
             untracked. The overview must not guess a rename, but it must count both sides' \
             text instead of showing a one-sided deletion."
        );
        wipe(fx.root());
    }
}
