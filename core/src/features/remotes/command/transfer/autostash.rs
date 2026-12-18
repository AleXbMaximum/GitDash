use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use crate::support::time;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

static NEXT_STASH: AtomicU64 = AtomicU64::new(0);

pub(super) enum StashRestore {
    Complete,
    /// The contents merged, but the old index could not be recreated on the new base.
    ContentsOnly,
    /// Contents and index were restored; only the verified backup cleanup needs attention.
    BackupKept(String),
    /// Contents and index were restored, but concurrent stash activity made cleanup's final
    /// state impossible to prove. No positional delete was attempted.
    CleanupUncertain(String),
    /// Git may have left a partial application or conflict state. The backup is intact.
    NeedsAttention(String),
}

pub(super) fn restore_stash(dir: &Path, expected: &str) -> StashRestore {
    // Apply by immutable commit id. `pop` accepts a movable stash selector and combines
    // application with deletion; separating them lets us verify both halves before the
    // only intact backup is removed.
    let indexed = git::command::run(dir, &["stash", "apply", "--index", expected]);
    if indexed.ok() {
        return match clean_verified_stash(dir, expected) {
            StashCleanup::Complete => StashRestore::Complete,
            StashCleanup::BackupKept(reason) => StashRestore::BackupKept(reason),
            StashCleanup::Uncertain(reason) => StashRestore::CleanupUncertain(reason),
        };
    }

    if index_restore_refusal(&indexed) {
        match tracked_state_clean(dir) {
            Ok(true) => {
                let plain = git::command::run(dir, &["stash", "apply", expected]);
                if plain.ok() {
                    // The exact stash stays as the record of which changes were staged.
                    return StashRestore::ContentsOnly;
                }
                return StashRestore::NeedsAttention(format!(
                    "restoring the file contents without the old index also stopped: {}",
                    plain.err_reason()
                ));
            }
            Ok(false) => {
                return StashRestore::NeedsAttention(
                    "Git could not recreate the old index and left tracked or unmerged changes in the checkout"
                        .to_string(),
                );
            }
            Err(reason) => {
                return StashRestore::NeedsAttention(format!(
                    "Git could not recreate the old index, and the checkout could not be verified before fallback: {reason}"
                ));
            }
        }
    }

    StashRestore::NeedsAttention(format!(
        "restoring the changes with their staged state stopped: {}",
        indexed.err_reason()
    ))
}

pub(super) fn successful_merge_after_restore(
    repo: &Repo,
    behind: i64,
    expected: &str,
    restored: StashRestore,
) -> OpResult {
    match restored {
        StashRestore::Complete => res(
            repo,
            Status::Updated,
            format!(
                "{}: pulled {behind} commit(s) (changes auto-stashed and restored)",
                repo.branch
            ),
        )
        .count(behind),
        StashRestore::ContentsOnly => res(
            repo,
            Status::Manual,
            format!(
                "Pulled {behind} commit(s) and restored the file contents, but Git could not reconstruct which changes were staged on the new base — exact backup {} remains in git stash; review and restage before removing it",
                short_oid(expected)
            ),
        )
        .count(behind),
        StashRestore::BackupKept(reason) => res(
            repo,
            Status::Manual,
            format!(
                "Pulled {behind} commit(s) and restored the changes and staged state, but the verified auto-stash backup {} was kept ({reason}); inspect git stash list",
                short_oid(expected)
            ),
        )
        .count(behind),
        StashRestore::CleanupUncertain(reason) => res(
            repo,
            Status::Manual,
            format!(
                "Pulled {behind} commit(s) and restored the changes and staged state, but auto-stash cleanup could not be verified ({reason}); inspect git stash list before removing anything"
            ),
        )
        .count(behind),
        StashRestore::NeedsAttention(reason) => res(
            repo,
            Status::Manual,
            format!(
                "Pulled {behind} commit(s), but automatic restoration stopped: {reason}. Exact backup {} remains in git stash; inspect git status and git stash list, and do not remove the backup until the work is verified",
                short_oid(expected)
            ),
        )
        .count(behind),
    }
}

pub(super) fn failed_merge_after_restore(
    repo: &Repo,
    behind: i64,
    safe_refusal: bool,
    merge_reason: &str,
    expected: &str,
    restored: StashRestore,
) -> OpResult {
    let status = if safe_refusal {
        Status::Manual
    } else {
        Status::Failed
    };
    let kind = if safe_refusal {
        "Fast-forward safely stopped before overwriting local work"
    } else {
        "Fast-forward failed"
    };
    let restore = match restored {
        StashRestore::Complete => "changes and staged state restored".to_string(),
        StashRestore::ContentsOnly => format!(
            "file contents restored, but staged state could not be reconstructed; exact backup {} remains in git stash",
            short_oid(expected)
        ),
        StashRestore::BackupKept(reason) => format!(
            "changes and staged state restored; verified backup {} was kept ({reason})",
            short_oid(expected)
        ),
        StashRestore::CleanupUncertain(reason) => format!(
            "changes and staged state restored, but auto-stash cleanup could not be verified ({reason}) — inspect git stash list before removing anything"
        ),
        StashRestore::NeedsAttention(reason) => format!(
            "automatic restoration stopped ({reason}); exact backup {} remains in git stash — inspect git status and git stash list before changing it",
            short_oid(expected)
        ),
    };
    res(repo, status, format!("{kind} ({restore}): {merge_reason}")).count(behind)
}

/// Read the working tree once and decide what a fast-forward may do to it.
///
/// This is the other half of restoration, which already lives here: `restore_stash` and the
/// two post-merge paths below it. Keeping the decision in `pull` made that function 196 lines
/// and four levels deep while its counterpart sat in another file.
///
/// `Ok(None)` means nothing was stashed and the pull may proceed; `Ok(Some(oid))` names the
/// exact backup to restore afterwards; `Err` is the caller's finished result.
///
/// Named `prepare_working_tree` rather than `capture` because `RemoteSnapshot::capture` is
/// invoked five lines above the call site and means something else entirely.
pub(super) fn prepare_working_tree(
    repo: &Repo,
    dir: &Path,
    ctx: &super::Ctx,
    behind: i64,
) -> Result<Option<String>, OpResult> {
    let mut stashed_at: Option<String> = None;
    // v2 because it marks submodule entries, which v1 cannot tell apart from files.
    let status = git::command::run(
        dir,
        &[
            "status",
            "--porcelain=v2",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    );
    if !status.ok() {
        return Err(res(
            repo,
            Status::Failed,
            format!("couldn't inspect the working tree: {}", status.err_reason()),
        )
        .count(behind));
    }
    let dirty = !status.text().is_empty();
    let tracked: Vec<&str> = status
        .text()
        .lines()
        .filter(|line| !line.starts_with("? "))
        .collect();
    let tracked_dirty = !tracked.is_empty();
    if dirty {
        if ctx.auto_stash {
            // `git stash push` skips every submodule change — content, new commits, even a
            // staged gitlink — then says "No local changes to save" and exits 0. When nothing
            // else is changed, stashing would make no backup, and the result must not send
            // anyone looking for one.
            let submodules: Vec<&str> = tracked
                .iter()
                .filter_map(|line| submodule_path(line))
                .collect();
            if tracked_dirty && submodules.len() == tracked.len() {
                return Err(res(
                    repo,
                    Status::Manual,
                    format!(
                        "Nothing was stashed or pulled: the only uncommitted changes are inside submodule {}, which git stash cannot set aside — commit or discard them there, then pull again",
                        submodules.join(", ")
                    ),
                )
                .count(behind));
            }
            // Stash changes to tracked files only and leave untracked files where they are
            // (--include-untracked would carry off .DS_Store and half-finished files too,
            // which is far too surprising)
            if tracked_dirty {
                let token = stash_token();
                let label = format!("gitdash auto-stash {} [{token}]", time::format(time::now()));
                let out = git::command::run(dir, &["stash", "push", "-m", &label]);
                if !out.ok() {
                    return Err(res(
                        repo,
                        Status::Failed,
                        format!("auto-stash failed: {}", out.err_reason()),
                    )
                    .count(behind));
                }
                match stash_oid_for_token(dir, &token) {
                    Ok(Some(oid)) => stashed_at = Some(oid),
                    Ok(None) => {
                        return Err(res(
                            repo,
                            Status::Manual,
                            format!(
                                "Auto-stash ran but its exact entry could not be verified, so nothing was pulled — find [{token}] with git stash list before continuing"
                            ),
                        )
                        .count(behind));
                    }
                    Err(reason) => {
                        return Err(res(
                            repo,
                            Status::Failed,
                            format!(
                                "auto-stash ran but its exact entry could not be read, so nothing was pulled: {reason} — find [{token}] with git stash list"
                            ),
                        )
                        .count(behind));
                    }
                }
            }
        } else if !ctx.pull_dirty {
            return Err(res(
                repo,
                Status::Manual,
                format!(
                    "Uncommitted changes kept in place; fetched only ({behind} new commit(s) on the remote) — use this repository's Pull button to let Git test which paths the update would replace, or choose Auto stash"
                ),
            )
            .count(behind));
        }
    }
    Ok(stashed_at)
}

/// The path of a `status --porcelain=v2` changed or unmerged entry that is a submodule.
///
/// Its third field is `S...` for a submodule and `N...` otherwise. The path is the last
/// field of an ordinary entry; a rename entry (`2`) carries its old path after a tab.
fn submodule_path(line: &str) -> Option<&str> {
    let (kind, rest) = line.split_once(' ')?;
    let fields = match kind {
        "1" => 8,
        "2" => 9,
        "u" => 10,
        _ => return None,
    };
    let mut parts = rest.splitn(fields, ' ');
    parts.nth(1).filter(|sub| sub.starts_with('S'))?;
    let path = parts.last()?;
    Some(path.split('\t').next().unwrap_or(path))
}

pub(super) fn stash_token() -> String {
    let sequence = NEXT_STASH.fetch_add(1, AtomicOrdering::Relaxed);
    format!("gitdash-{}-{}-{sequence}", std::process::id(), time::now())
}

pub(super) fn stash_oid_for_token(dir: &Path, token: &str) -> Result<Option<String>, String> {
    let out = git::command::run(dir, &["stash", "list", "--format=%H%x00%gs"]);
    if !out.ok() {
        return Err(out.err_reason());
    }
    Ok(out.stdout.lines().find_map(|line| {
        let (oid, subject) = line.split_once('\0')?;
        subject
            .ends_with(&format!("[{token}]"))
            .then(|| oid.to_string())
    }))
}

enum StashCleanup {
    Complete,
    BackupKept(String),
    Uncertain(String),
}

fn stash_oids(dir: &Path) -> Result<Vec<String>, String> {
    let out = git::command::run(dir, &["stash", "list", "--format=%H"]);
    if !out.ok() {
        return Err(out.err_reason());
    }
    let mut entries = Vec::new();
    for line in out.lines() {
        if !matches!(line.len(), 40 | 64) || !line.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("git returned a malformed stash object id".to_string());
        }
        entries.push(line.to_string());
    }
    Ok(entries)
}

fn clean_verified_stash(dir: &Path, expected: &str) -> StashCleanup {
    let entries = match stash_oids(dir) {
        Ok(entries) => entries,
        Err(reason) => return StashCleanup::Uncertain(reason),
    };
    if entries.is_empty() {
        // It was already removed after its immutable id was captured. The contents were
        // applied from that id, so there is no backup left for GitDash to clean up.
        return StashCleanup::Complete;
    }
    if !entries.iter().any(|entry| entry == expected) {
        return StashCleanup::Uncertain(
            "the exact backup was no longer present when cleanup began".to_string(),
        );
    }
    if entries.as_slice() != [expected] {
        return StashCleanup::BackupKept(
            "other stash entries exist, so the verified backup cannot be removed without a positional race"
                .to_string(),
        );
    }

    // Deleting refs/stash with its expected old value is one atomic compare-and-delete.
    // If another worktree or terminal pushes a stash after the list above, the ref no
    // longer equals `expected` and update-ref refuses instead of deleting the newcomer.
    let dropped = git::command::run(dir, &["update-ref", "-d", "refs/stash", expected]);
    if dropped.ok() {
        return StashCleanup::Complete;
    }
    match stash_oids(dir) {
        Ok(entries) if entries.iter().any(|entry| entry == expected) => {
            StashCleanup::BackupKept("the stash state changed during atomic cleanup".to_string())
        }
        Ok(_) => StashCleanup::Uncertain(
            "the stash state changed during atomic cleanup and the exact backup is no longer listed"
                .to_string(),
        ),
        Err(reason) => StashCleanup::Uncertain(format!(
            "the stash state changed during atomic cleanup and could not be re-read: {reason}"
        )),
    }
}

fn tracked_state_clean(dir: &Path) -> Result<bool, String> {
    let unmerged = git::command::run(dir, &["diff", "--name-only", "--diff-filter=U"]);
    if !unmerged.ok() {
        return Err(unmerged.err_reason());
    }
    if !unmerged.text().is_empty() {
        return Ok(false);
    }
    for args in [
        &["diff", "--quiet"][..],
        &["diff", "--cached", "--quiet"][..],
    ] {
        let out = git::command::run(dir, args);
        match out.code {
            0 => {}
            1 => return Ok(false),
            _ => return Err(out.err_reason()),
        }
    }
    Ok(true)
}

fn index_restore_refusal(out: &git::output::Out) -> bool {
    let text = format!("{}\n{}", out.stdout, out.stderr).to_ascii_lowercase();
    text.contains("conflicts in index") && text.contains("try without --index")
}

pub(super) fn short_oid(oid: &str) -> String {
    oid.chars().take(12).collect()
}

#[cfg(test)]
pub(super) fn stash_ref(dir: &Path) -> String {
    git::command::run(dir, &["rev-parse", "-q", "--verify", "refs/stash"])
        .text()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::super::fixture::{auto_stash_ctx, git_text, sh, PullFixture};
    use super::super::pull;
    use super::*;
    use crate::domain::operation::Status;

    #[test]
    fn auto_stash_restores_a_file_changed_on_both_sides_of_the_index() {
        let fx = PullFixture::new("stash-half-staged");
        fx.upstream_commit("remote.txt", "remote\n");
        std::fs::write(fx.down.join("seed.txt"), "staged\ntwo\nthree\nfour\n").unwrap();
        sh(&fx.down, &["add", "--", "seed.txt"]);
        std::fs::write(fx.down.join("seed.txt"), "unstaged\ntwo\nthree\nfour\n").unwrap();

        let result = pull(&fx.repo(), &auto_stash_ctx());

        assert_eq!(result.status, Status::Updated);
        assert_eq!(
            git_text(&fx.down, &["show", ":seed.txt"]),
            "staged\ntwo\nthree\nfour"
        );
        assert_eq!(
            std::fs::read_to_string(fx.down.join("seed.txt")).unwrap(),
            "unstaged\ntwo\nthree\nfour\n"
        );
        assert_eq!(
            git_text(&fx.down, &["diff", "--cached", "--name-only"]),
            "seed.txt"
        );
        assert_eq!(git_text(&fx.down, &["diff", "--name-only"]), "seed.txt");
        assert_eq!(stash_ref(&fx.down), "");
    }

    #[test]
    fn same_file_disjoint_hunks_restore_contents_and_keep_the_index_backup() {
        let fx = PullFixture::new("stash-index-fallback");
        fx.upstream_commit("seed.txt", "one\ntwo\nthree\nremote\n");
        std::fs::write(fx.down.join("seed.txt"), "local\ntwo\nthree\nfour\n").unwrap();
        sh(&fx.down, &["add", "--", "seed.txt"]);

        let result = pull(&fx.repo(), &auto_stash_ctx());

        assert_eq!(result.status, Status::Manual);
        let contents = std::fs::read_to_string(fx.down.join("seed.txt")).unwrap();
        assert!(contents.contains("local\n"));
        assert!(contents.contains("remote\n"));
        assert_eq!(git_text(&fx.down, &["diff", "--cached", "--name-only"]), "");
        assert_ne!(
            stash_ref(&fx.down),
            "",
            "the exact staged-state backup stays intact"
        );
        assert!(result
            .message
            .contains("could not reconstruct which changes were staged"));
        assert!(!result.message.contains("stash drop"));
    }

    #[test]
    fn a_true_restore_conflict_keeps_the_only_intact_backup_without_advising_drop() {
        let fx = PullFixture::new("stash-content-conflict");
        fx.upstream_commit("seed.txt", "remote\ntwo\nthree\nfour\n");
        std::fs::write(fx.down.join("seed.txt"), "local\ntwo\nthree\nfour\n").unwrap();
        sh(&fx.down, &["add", "--", "seed.txt"]);

        let result = pull(&fx.repo(), &auto_stash_ctx());

        assert_eq!(result.status, Status::Manual);
        assert_ne!(stash_ref(&fx.down), "");
        assert!(result.message.contains("Exact backup"));
        assert!(!result.message.contains("stash drop"));
    }

    #[test]
    fn restoring_by_oid_keeps_its_backup_when_other_stashes_make_cleanup_positional() {
        let fx = PullFixture::new("shifted-stash");
        std::fs::write(fx.down.join("older.txt"), "older\n").unwrap();
        sh(&fx.down, &["add", "--", "older.txt"]);
        sh(&fx.down, &["stash", "push", "-qm", "older"]);
        let expected = stash_ref(&fx.down);

        std::fs::write(fx.down.join("newer.txt"), "newer\n").unwrap();
        sh(&fx.down, &["add", "--", "newer.txt"]);
        sh(&fx.down, &["stash", "push", "-qm", "newer"]);
        let newer = stash_ref(&fx.down);

        assert!(matches!(
            restore_stash(&fx.down, &expected),
            StashRestore::BackupKept(_)
        ));
        assert_eq!(
            stash_ref(&fx.down),
            newer,
            "the unrelated top entry must remain"
        );
        let entries = git_text(&fx.down, &["stash", "list", "--format=%H"]);
        assert!(entries.lines().any(|oid| oid == expected));
        assert!(entries.lines().any(|oid| oid == newer));
        assert_eq!(
            std::fs::read_to_string(fx.down.join("older.txt")).unwrap(),
            "older\n"
        );
    }

    /// `git stash push` leaves every submodule change behind — content edits, new commits
    /// and even a staged gitlink — and says "No local changes to save" with exit 0. A pull
    /// whose only tracked changes are there must say so, not point at a stash never made.
    #[test]
    fn changes_only_inside_a_submodule_are_reported_as_unstashable() {
        let fx = PullFixture::new("stash-submodule-only");
        let sub_src = fx.root.join("sub-src");
        std::fs::create_dir_all(&sub_src).unwrap();
        sh(&sub_src, &["init", "-q", "-b", "main"]);
        sh(&sub_src, &["config", "user.name", "GitDash Test"]);
        sh(&sub_src, &["config", "user.email", "test@gitdash.invalid"]);
        std::fs::write(sub_src.join("a.txt"), "a\n").unwrap();
        sh(&sub_src, &["add", "--", "a.txt"]);
        sh(&sub_src, &["commit", "-qm", "a"]);
        // Local-path submodules are refused by default since git 2.38.1 (CVE-2022-39253).
        let allow = ["-c", "protocol.file.allow=always"];
        let sub_url = sub_src.display().to_string();
        sh(
            &fx.up,
            &[&allow[..], &["submodule", "add", "-q", &sub_url, "sub"]].concat(),
        );
        sh(&fx.up, &["commit", "-qm", "add submodule"]);
        sh(&fx.down, &["pull", "-q", "--ff-only"]);
        sh(
            &fx.down,
            &[&allow[..], &["submodule", "update", "-q", "--init"]].concat(),
        );
        fx.upstream_commit("remote.txt", "remote\n");
        std::fs::write(fx.down.join("sub/a.txt"), "edited inside the submodule\n").unwrap();
        let before = fx.head();
        let mut repo = fx.repo();
        repo.head_oid = before.clone();

        let result = pull(&repo, &auto_stash_ctx());

        assert_eq!(result.status, Status::Manual, "{}", result.message);
        assert!(
            result.message.contains("submodule sub"),
            "the message names where the change is: {}",
            result.message
        );
        assert!(
            !result.message.contains("git stash list"),
            "no stash was made, so none may be pointed at: {}",
            result.message
        );
        assert_eq!(stash_ref(&fx.down), "");
        assert_eq!(fx.head(), before, "nothing was pulled");
    }

    #[test]
    fn only_porcelain_v2_entries_marked_as_submodules_name_a_submodule_path() {
        let z = "0000000000000000000000000000000000000000";
        assert_eq!(
            submodule_path(&format!(
                "1 .M S.M. 160000 160000 160000 {z} {z} lib/sub dir"
            )),
            Some("lib/sub dir")
        );
        assert_eq!(
            submodule_path(&format!(
                "2 R. S... 160000 160000 160000 {z} {z} R100 new\told"
            )),
            Some("new")
        );
        assert_eq!(
            submodule_path(&format!("1 .M N... 100644 100644 100644 {z} {z} file.txt")),
            None
        );
        assert_eq!(submodule_path("? untracked.txt"), None);
    }
}
