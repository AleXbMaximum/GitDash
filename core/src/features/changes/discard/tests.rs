use super::contract::*;
use super::filesystem::{remove_exact_file_with_test_hook, restore_regular_blob_with_test_hook};
use super::model::*;
use super::operation::{
    apply as apply_with_mode, discard_path_with_test_hook, plan, undo, undo_plan,
};
use super::recovery::*;
use super::snapshot::*;
use super::worktree::WorktreeRoot;
use crate::domain::repository::Repo;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "gitdash-discard-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fixture = Self { root };
        fixture.git(&["init", "-q", "-b", "main"]);
        fixture.git(&["config", "user.name", "GitDash Test"]);
        fixture.git(&["config", "user.email", "test@gitdash.invalid"]);
        fixture.git(&["commit", "--allow-empty", "-qm", "seed"]);
        fixture
    }

    fn repo(&self) -> Repo {
        Repo {
            path: self.root.display().to_string(),
            rel: "fixture".into(),
            ..Repo::default()
        }
    }

    fn worktree(&self) -> WorktreeRoot {
        WorktreeRoot::open(&self.root).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.root.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(full, text).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn undo_effect(result: &DiscardOperationResult, path: &str) -> Option<DiscardUndoPathEffect> {
    result
        .paths
        .iter()
        .find(|planned| planned.path == path)
        .unwrap_or_else(|| panic!("missing result path {path}"))
        .undo_effect
}

fn apply(repo: &Repo, paths: &[String], confirmation_token: &str) -> DiscardOperationResult {
    apply_with_mode(repo, paths, confirmation_token, DiscardRecoveryMode::Create)
}

#[test]
fn partially_staged_file_discards_only_the_worktree_side_and_undo_restores_it() {
    let fixture = Fixture::new("partial");
    fixture.write("partial.txt", "base one\nbase two\n");
    fixture.git(&["add", "partial.txt"]);
    fixture.git(&["commit", "-qm", "base"]);
    fixture.write("partial.txt", "staged one\nbase two\n");
    fixture.git(&["add", "partial.txt"]);
    fixture.write("partial.txt", "staged one\nunstaged two\n");
    let index_before = fixture.git(&["rev-parse", ":partial.txt"]);
    let repo = fixture.repo();

    let planned = plan(&repo, &["partial.txt".into()]);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);
    assert!(planned.paths.iter().all(|path| path.undo_effect.is_none()));
    assert!(planned.to_json().contains("\"undoEffect\":null"));
    let applied = apply(&repo, &["partial.txt".into()], &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    assert!(applied.paths.iter().all(|path| path.undo_effect.is_none()));
    assert_eq!(
        fs::read_to_string(fixture.root.join("partial.txt")).unwrap(),
        "staged one\nbase two\n"
    );
    assert_eq!(fixture.git(&["rev-parse", ":partial.txt"]), index_before);
    assert_eq!(fixture.git(&["diff", "--name-only"]), "");

    let undo_ready = undo_plan(&repo, &applied.recovery_id);
    assert_eq!(
        undo_ready.status,
        DiscardStatus::Ready,
        "{}",
        undo_ready.message
    );
    assert_eq!(
        undo_effect(&undo_ready, "partial.txt"),
        Some(DiscardUndoPathEffect::Restore)
    );
    let undone = undo(&repo, &applied.recovery_id, &undo_ready.confirmation_token);
    assert_eq!(undone.status, DiscardStatus::Undone, "{}", undone.message);
    assert_eq!(
        undo_effect(&undone, "partial.txt"),
        Some(DiscardUndoPathEffect::Restore)
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("partial.txt")).unwrap(),
        "staged one\nunstaged two\n"
    );
    assert_eq!(fixture.git(&["rev-parse", ":partial.txt"]), index_before);
}

#[cfg(unix)]
#[test]
fn a_partial_restore_then_removal_failure_still_has_a_safe_supported_undo() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new("partial-removal-failure");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fixture.write("tracked.txt", "unstaged bytes\n");
    fixture.write("locked/untracked.txt", "already original\n");
    fs::set_permissions(
        fixture.root.join("locked"),
        fs::Permissions::from_mode(0o555),
    )
    .unwrap();
    let repo = fixture.repo();
    let paths = vec!["tracked.txt".into(), "locked/untracked.txt".into()];
    let planned = plan(&repo, &paths);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);

    let failed = apply(&repo, &paths, &planned.confirmation_token);
    assert_eq!(failed.status, DiscardStatus::Failed, "{}", failed.message);
    assert!(!failed.recovery_id.is_empty());
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "index bytes\n",
        "the tracked restore must have completed before the forced removal failure"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("locked/untracked.txt")).unwrap(),
        "already original\n",
        "a failed removal must leave the untracked recovery source in place"
    );

    let undo_ready = undo_plan(&repo, &failed.recovery_id);
    assert_eq!(
        undo_ready.status,
        DiscardStatus::Ready,
        "partial post-states must remain recoverable: {}",
        undo_ready.message
    );
    let undone = undo(&repo, &failed.recovery_id, &undo_ready.confirmation_token);
    assert_eq!(undone.status, DiscardStatus::Undone, "{}", undone.message);
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "unstaged bytes\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("locked/untracked.txt")).unwrap(),
        "already original\n"
    );
    fs::set_permissions(
        fixture.root.join("locked"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
}

#[cfg(unix)]
#[test]
fn discard_without_recovery_reports_irreversible_partial_progress() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new("direct-partial-removal-failure");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fixture.write("tracked.txt", "unstaged bytes\n");
    fixture.write("locked/untracked.txt", "must remain\n");
    fs::set_permissions(
        fixture.root.join("locked"),
        fs::Permissions::from_mode(0o555),
    )
    .unwrap();
    let repo = fixture.repo();
    let paths = vec!["tracked.txt".into(), "locked/untracked.txt".into()];
    let planned = plan(&repo, &paths);

    let failed = apply_with_mode(
        &repo,
        &paths,
        &planned.confirmation_token,
        DiscardRecoveryMode::Omit,
    );

    assert_eq!(failed.status, DiscardStatus::Failed, "{}", failed.message);
    assert_eq!(failed.recovery_mode, Some(DiscardRecoveryMode::Omit));
    assert!(failed.recovery_id.is_empty());
    assert!(failed
        .message
        .contains("earlier paths may already have been discarded"));
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "index bytes\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("locked/untracked.txt")).unwrap(),
        "must remain\n"
    );
    assert_eq!(fixture.git(&["for-each-ref", RECOVERY_REF_PREFIX]), "");
    fs::set_permissions(
        fixture.root.join("locked"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
}

#[test]
fn a_stable_external_write_is_sealed_and_skipped_while_other_paths_are_undone() {
    let fixture = Fixture::new("divergent-partial-undo");
    for name in ["first.txt", "second.txt", "third.txt"] {
        fixture.write(name, "index bytes\n");
        fixture.git(&["add", name]);
    }
    fixture.git(&["commit", "-qm", "tracked"]);
    fixture.write("first.txt", "first pre-state\n");
    fixture.write("second.txt", "second pre-state\n");
    fixture.write("third.txt", "third pre-state\n");
    let repo = fixture.repo();
    let selected = vec![
        "first.txt".to_string(),
        "second.txt".to_string(),
        "third.txt".to_string(),
    ];
    let root = fixture.worktree();
    let before = snapshot(&root, &selected).unwrap();
    let mut recovery = create_recovery(&root, &before).unwrap();

    discard_path_with_test_hook(&root, &before, &before.paths[0], || {}).unwrap();
    let second = discard_path_with_test_hook(&root, &before, &before.paths[1], || {
        fixture.write("second.txt", "external writer state\n")
    });
    assert!(
        second.is_err(),
        "the external writer must stop the second discard"
    );
    seal_recovery(&root, &mut recovery).unwrap();
    assert_eq!(
        recovery.paths[0].post.as_ref().unwrap().state,
        UndoPathState::Discarded
    );
    assert_eq!(
        recovery.paths[1].post.as_ref().unwrap().state,
        UndoPathState::Diverged
    );
    assert_eq!(
        recovery.paths[2].post.as_ref().unwrap().state,
        UndoPathState::Original
    );

    let ready = undo_plan(&repo, &recovery.id);
    assert_eq!(ready.status, DiscardStatus::Ready, "{}", ready.message);
    assert_eq!(
        ready.message,
        format!(
            "Ready to apply recovery {}: restore 1 path(s), leave 1 already-original path(s) unchanged, and preserve 1 externally changed path(s)",
            recovery.id
        )
    );
    assert_eq!(
        undo_effect(&ready, "first.txt"),
        Some(DiscardUndoPathEffect::Restore)
    );
    assert_eq!(
        undo_effect(&ready, "second.txt"),
        Some(DiscardUndoPathEffect::PreserveDiverged)
    );
    assert_eq!(
        undo_effect(&ready, "third.txt"),
        Some(DiscardUndoPathEffect::AlreadyOriginal)
    );
    let ready_json = ready.to_json();
    for effect in ["restore", "preserveDiverged", "alreadyOriginal"] {
        assert!(
            ready_json.contains(&format!("\"undoEffect\":\"{effect}\"")),
            "missing {effect} from {ready_json}"
        );
    }
    let partial = undo(&repo, &recovery.id, &ready.confirmation_token);
    assert_eq!(partial.status, DiscardStatus::Failed, "{}", partial.message);
    assert_eq!(
        partial.message,
        format!(
            "Undo restored 1 path(s), left 1 already-original path(s) unchanged, and preserved 1 externally changed path(s) (second.txt); recovery {} was kept for inspection or retry",
            recovery.id
        )
    );
    assert_eq!(partial.paths, ready.paths);
    assert_eq!(
        fs::read_to_string(fixture.root.join("first.txt")).unwrap(),
        "first pre-state\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("second.txt")).unwrap(),
        "external writer state\n",
        "Undo must not overwrite the divergent path"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("third.txt")).unwrap(),
        "third pre-state\n",
        "Undo must leave an already-original path unchanged"
    );
    assert!(fixture
        .git(&[
            "show-ref",
            "--verify",
            &format!("{RECOVERY_REF_PREFIX}{}", recovery.id)
        ])
        .contains(&recovery.oid));

    fixture.write("second.txt", "second pre-state\n");
    let retry = undo_plan(&repo, &recovery.id);
    assert_eq!(retry.status, DiscardStatus::Ready, "{}", retry.message);
    assert_eq!(
        retry.message,
        format!(
            "Ready to apply recovery {}: restore 0 path(s), leave 3 already-original path(s) unchanged, and preserve 0 externally changed path(s)",
            recovery.id
        )
    );
    for path in ["first.txt", "second.txt", "third.txt"] {
        assert_eq!(
            undo_effect(&retry, path),
            Some(DiscardUndoPathEffect::AlreadyOriginal)
        );
    }
    let completed = undo(&repo, &recovery.id, &retry.confirmation_token);
    assert_eq!(
        completed.status,
        DiscardStatus::Undone,
        "{}",
        completed.message
    );
    assert_eq!(
        completed.message,
        "Undo restored 0 path(s); 3 path(s) were already original"
    );
    assert_eq!(completed.paths, retry.paths);
    assert_eq!(
        fixture.git(&["for-each-ref", RECOVERY_REF_PREFIX]),
        "",
        "the recovery is forgotten only after every path is back at its pre-state"
    );
}

#[cfg(unix)]
#[test]
fn undo_restores_raw_bytes_and_full_unix_mode_without_checkout_filters() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new("raw-filter-recovery");
    fixture.write(".gitattributes", "*.dat filter=uppercase text eol=lf\n");
    fixture.git(&["add", ".gitattributes"]);
    fixture.git(&["commit", "-qm", "attributes"]);
    fixture.git(&["config", "filter.uppercase.clean", "cat"]);
    fixture.git(&["config", "filter.uppercase.smudge", "tr a-z A-Z"]);
    fixture.git(&["config", "filter.uppercase.required", "true"]);
    let original = b"lower-case\r\nraw bytes\r\n";
    fs::write(fixture.root.join("filtered.dat"), original).unwrap();
    fs::set_permissions(
        fixture.root.join("filtered.dat"),
        fs::Permissions::from_mode(0o640),
    )
    .unwrap();
    let repo = fixture.repo();
    let paths = vec!["filtered.dat".into()];
    let planned = plan(&repo, &paths);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);
    let applied = apply(&repo, &paths, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );

    let undo_ready = undo_plan(&repo, &applied.recovery_id);
    assert_eq!(
        undo_ready.status,
        DiscardStatus::Ready,
        "{}",
        undo_ready.message
    );
    let undone = undo(&repo, &applied.recovery_id, &undo_ready.confirmation_token);
    assert_eq!(undone.status, DiscardStatus::Undone, "{}", undone.message);
    assert_eq!(
        fs::read(fixture.root.join("filtered.dat")).unwrap(),
        original
    );
    assert_eq!(
        fs::metadata(fixture.root.join("filtered.dat"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777,
        0o640
    );
}

#[test]
fn literal_untracked_selection_uses_a_private_ref_and_never_the_user_stash() {
    let fixture = Fixture::new("literal-untracked");
    fixture.write("literal[1].txt", "recover me\n");
    fixture.write("literal1.txt", "leave me\n");
    let repo = fixture.repo();
    let planned = plan(&repo, &["literal[1].txt".into()]);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);

    let applied = apply(
        &repo,
        &["literal[1].txt".into()],
        &planned.confirmation_token,
    );
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    assert!(!fixture.root.join("literal[1].txt").exists());
    assert!(fixture.root.join("literal1.txt").exists());
    assert_eq!(fixture.git(&["stash", "list"]), "");
    let recovery_ref = format!("{RECOVERY_REF_PREFIX}{}", applied.recovery_id);
    assert_eq!(
        fixture
            .git(&["show-ref", "--verify", &recovery_ref])
            .split_ascii_whitespace()
            .count(),
        2
    );
    assert_eq!(
        fixture.git(&["rev-list", "--count", &recovery_ref]),
        "2",
        "the ref must retain the write-before backup as the sealed post-state commit's parent"
    );
    assert!(
        fixture
            .git(&["show", "-s", "--format=%B", &recovery_ref])
            .contains("post "),
        "the ref tip must durably bind the exact post descriptor"
    );

    let undo_ready = undo_plan(&repo, &applied.recovery_id);
    let undone = undo(&repo, &applied.recovery_id, &undo_ready.confirmation_token);
    assert_eq!(undone.status, DiscardStatus::Undone, "{}", undone.message);
    assert_eq!(
        fs::read_to_string(fixture.root.join("literal[1].txt")).unwrap(),
        "recover me\n"
    );
    assert!(fixture.root.join("literal1.txt").exists());
}

#[test]
fn recovery_ref_failure_leaves_untracked_content_untouched() {
    let fixture = Fixture::new("backup-first");
    fixture.write("untracked.txt", "must survive\n");
    let repo = fixture.repo();
    let planned = plan(&repo, &["untracked.txt".into()]);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);

    // A file at refs/gitdash makes the owned namespace impossible to create. Object
    // plumbing may have produced unreachable blobs, but the durable recovery ref did not
    // exist, so the working tree must remain byte-for-byte untouched.
    fs::write(
        fixture.root.join(".git/refs/gitdash"),
        "namespace blocked\n",
    )
    .unwrap();
    let failed = apply(
        &repo,
        &["untracked.txt".into()],
        &planned.confirmation_token,
    );
    assert_eq!(failed.status, DiscardStatus::Failed, "{}", failed.message);
    assert!(failed.message.contains("nothing was discarded"));
    assert_eq!(
        fs::read_to_string(fixture.root.join("untracked.txt")).unwrap(),
        "must survive\n"
    );
}

#[test]
fn discard_without_recovery_applies_exact_paths_without_private_refs_or_undo() {
    let fixture = Fixture::new("direct-discard");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fixture.write("tracked.txt", "unstaged bytes\n");
    fixture.write("untracked.txt", "remove directly\n");
    let index_before = fixture.git(&["rev-parse", ":tracked.txt"]);
    let repo = fixture.repo();
    let paths = vec!["tracked.txt".into(), "untracked.txt".into()];
    let planned = plan(&repo, &paths);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);
    assert_eq!(planned.recovery_mode, None);

    fs::write(
        fixture.root.join(".git/refs/gitdash"),
        "recovery namespace deliberately blocked\n",
    )
    .unwrap();
    let applied = apply_with_mode(
        &repo,
        &paths,
        &planned.confirmation_token,
        DiscardRecoveryMode::Omit,
    );

    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    assert_eq!(applied.recovery_mode, Some(DiscardRecoveryMode::Omit));
    assert!(applied.recovery_id.is_empty());
    assert!(applied.message.contains("GitDash Undo is unavailable"));
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "index bytes\n"
    );
    assert!(!fixture.root.join("untracked.txt").exists());
    assert_eq!(fixture.git(&["rev-parse", ":tracked.txt"]), index_before);
    assert_eq!(fixture.git(&["diff", "--name-only"]), "");
    assert_eq!(fixture.git(&["for-each-ref", RECOVERY_REF_PREFIX]), "");
}

#[test]
fn stale_discard_without_recovery_stops_before_mutation() {
    let fixture = Fixture::new("direct-stale");
    fixture.write("tracked.txt", "base\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "base"]);
    fixture.write("tracked.txt", "reviewed edit\n");
    let repo = fixture.repo();
    let paths = vec!["tracked.txt".into()];
    let planned = plan(&repo, &paths);
    fixture.write("tracked.txt", "later edit\n");

    let refused = apply_with_mode(
        &repo,
        &paths,
        &planned.confirmation_token,
        DiscardRecoveryMode::Omit,
    );

    assert_eq!(refused.status, DiscardStatus::Refused);
    assert_eq!(refused.recovery_mode, Some(DiscardRecoveryMode::Omit));
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "later edit\n"
    );
    assert_eq!(fixture.git(&["for-each-ref", RECOVERY_REF_PREFIX]), "");
}

#[cfg(unix)]
#[test]
fn seal_failure_keeps_the_initial_pre_state_ref_and_disables_automatic_undo() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new("seal-failure");
    fixture.write("untracked.txt", "must remain recoverable\n");
    let repo = fixture.repo();
    let root = fixture.worktree();
    let snapshot = snapshot(&root, &["untracked.txt".into()]).unwrap();
    let mut recovery = create_recovery(&root, &snapshot).unwrap();
    let initial_oid = recovery.oid.clone();
    super::operation::discard_to_index(&root, &snapshot).unwrap();
    assert!(!fixture.root.join("untracked.txt").exists());

    let ref_parent = fixture.root.join(".git/refs/gitdash/discard");
    fs::set_permissions(&ref_parent, fs::Permissions::from_mode(0o555)).unwrap();
    let sealed = seal_recovery(&root, &mut recovery);
    fs::set_permissions(&ref_parent, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(sealed.is_err(), "the test must force the ref CAS to fail");
    let reference = format!("{RECOVERY_REF_PREFIX}{}", recovery.id);
    assert_eq!(fixture.git(&["rev-parse", &reference]), initial_oid);
    assert_eq!(
        fixture.git(&["show", &format!("{initial_oid}:untracked.txt")]),
        "must remain recoverable",
        "the write-before commit must retain the original bytes"
    );
    let refused = undo_plan(&repo, &recovery.id);
    assert_eq!(refused.status, DiscardStatus::Refused);
    assert!(
        refused.message.contains("no durable exact post-state"),
        "{}",
        refused.message
    );
}

#[test]
fn stale_discard_and_modified_post_state_both_fail_closed() {
    let fixture = Fixture::new("stale-guards");
    fixture.write("tracked.txt", "base\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "base"]);
    fixture.write("tracked.txt", "first edit\n");
    let repo = fixture.repo();
    let stale = plan(&repo, &["tracked.txt".into()]);
    fixture.write("tracked.txt", "second edit\n");
    let refused = apply(&repo, &["tracked.txt".into()], &stale.confirmation_token);
    assert_eq!(refused.status, DiscardStatus::Refused);
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "second edit\n"
    );

    let current = plan(&repo, &["tracked.txt".into()]);
    let applied = apply(&repo, &["tracked.txt".into()], &current.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(
            fixture.root.join("tracked.txt"),
            fs::Permissions::from_mode(0o640),
        )
        .unwrap();
        let permission_refused = undo_plan(&repo, &applied.recovery_id);
        assert_eq!(permission_refused.status, DiscardStatus::Refused);
        assert!(
            permission_refused
                .message
                .contains("durably recorded discard post-state"),
            "{}",
            permission_refused.message
        );
        fs::set_permissions(
            fixture.root.join("tracked.txt"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();

        let confirmed = undo_plan(&repo, &applied.recovery_id);
        assert_eq!(confirmed.status, DiscardStatus::Ready);
        fs::set_permissions(
            fixture.root.join("tracked.txt"),
            fs::Permissions::from_mode(0o640),
        )
        .unwrap();
        let stale_undo = undo(&repo, &applied.recovery_id, &confirmed.confirmation_token);
        assert_eq!(stale_undo.status, DiscardStatus::Refused);
        assert_eq!(
            fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
            "base\n",
            "a permission-only post-plan edit must not be overwritten"
        );
        fs::set_permissions(
            fixture.root.join("tracked.txt"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
    }
    fixture.write("tracked.txt", "new work after discard\n");
    let undo_refused = undo_plan(&repo, &applied.recovery_id);
    assert_eq!(undo_refused.status, DiscardStatus::Refused);
    assert!(
        undo_refused
            .message
            .contains("durably recorded discard post-state"),
        "{}",
        undo_refused.message
    );
    assert_eq!(
        fixture
            .git(&[
                "show-ref",
                "--verify",
                &format!("{RECOVERY_REF_PREFIX}{}", applied.recovery_id)
            ])
            .split_ascii_whitespace()
            .count(),
        2,
        "a refused undo keeps its exact recovery"
    );
}

#[test]
fn clean_equivalent_raw_eol_change_after_discard_is_not_overwritten() {
    let fixture = Fixture::new("raw-post-state");
    fixture.write(".gitattributes", "*.txt text eol=lf\n");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", ".gitattributes", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked text"]);
    fixture.write("tracked.txt", "unstaged bytes\n");
    let repo = fixture.repo();
    let paths = vec!["tracked.txt".into()];
    let planned = plan(&repo, &paths);
    let applied = apply(&repo, &paths, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );

    let external = b"index bytes\r\n";
    fs::write(fixture.root.join("tracked.txt"), external).unwrap();
    fixture.git(&["diff", "--quiet", "--", "tracked.txt"]);
    let refused = undo_plan(&repo, &applied.recovery_id);
    assert_eq!(refused.status, DiscardStatus::Refused);
    assert!(
        refused
            .message
            .contains("durably recorded discard post-state"),
        "{}",
        refused.message
    );
    assert_eq!(
        fs::read(fixture.root.join("tracked.txt")).unwrap(),
        external,
        "a Git-clean but byte-different external edit must remain untouched"
    );
}

#[test]
fn recovery_is_bound_to_the_linked_worktree_that_created_it() {
    let fixture = Fixture::new("linked-identity");
    fixture.write("tracked.txt", "base\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "base"]);
    fixture.write("tracked.txt", "main worktree edit\n");
    let repo = fixture.repo();
    let planned = plan(&repo, &["tracked.txt".into()]);
    let applied = apply(&repo, &["tracked.txt".into()], &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );

    fixture.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        "linked-worktree",
        "HEAD",
    ]);
    let linked = Repo {
        path: fixture.root.join("linked-worktree").display().to_string(),
        rel: "linked".into(),
        ..Repo::default()
    };
    let refused = undo_plan(&linked, &applied.recovery_id);
    assert_eq!(refused.status, DiscardStatus::Refused);
    assert!(refused.message.contains("another linked worktree"));
    assert_eq!(
        fs::read_to_string(fixture.root.join("linked-worktree/tracked.txt")).unwrap(),
        "base\n"
    );
    fixture.git(&["worktree", "remove", "--force", "linked-worktree"]);
}

#[test]
fn staged_rename_accepts_both_ends_and_preserves_the_index() {
    let fixture = Fixture::new("rename");
    fixture.write("old.txt", "base\n");
    fixture.git(&["add", "old.txt"]);
    fixture.git(&["commit", "-qm", "base"]);
    fixture.git(&["mv", "old.txt", "new.txt"]);
    fixture.write("new.txt", "edited after rename\n");
    let index_before = fixture.git(&["write-tree"]);
    let repo = fixture.repo();
    let paths = vec!["old.txt".into(), "new.txt".into()];

    let planned = plan(&repo, &paths);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);
    assert!(planned
        .paths
        .iter()
        .any(|path| path.action == DiscardPathAction::KeepAbsent));
    let applied = apply(&repo, &paths, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    assert!(!fixture.root.join("old.txt").exists());
    assert_eq!(
        fs::read_to_string(fixture.root.join("new.txt")).unwrap(),
        "base\n"
    );
    assert_eq!(fixture.git(&["write-tree"]), index_before);

    let undo_ready = undo_plan(&repo, &applied.recovery_id);
    let undone = undo(&repo, &applied.recovery_id, &undo_ready.confirmation_token);
    assert_eq!(undone.status, DiscardStatus::Undone, "{}", undone.message);
    assert_eq!(
        fs::read_to_string(fixture.root.join("new.txt")).unwrap(),
        "edited after rename\n"
    );
    assert!(!fixture.root.join("old.txt").exists());
    assert_eq!(fixture.git(&["write-tree"]), index_before);
}

#[test]
fn unstaged_move_restores_the_old_end_and_recovers_the_new_end_on_undo() {
    let fixture = Fixture::new("unstaged-move");
    fixture.write("old.txt", "moved bytes\n");
    fixture.git(&["add", "old.txt"]);
    fixture.git(&["commit", "-qm", "base"]);
    fs::rename(
        fixture.root.join("old.txt"),
        fixture.root.join("new[1].txt"),
    )
    .unwrap();
    let index_before = fixture.git(&["write-tree"]);
    let repo = fixture.repo();
    let paths = vec!["old.txt".into(), "new[1].txt".into()];

    let planned = plan(&repo, &paths);
    assert_eq!(planned.status, DiscardStatus::Ready, "{}", planned.message);
    let applied = apply(&repo, &paths, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("old.txt")).unwrap(),
        "moved bytes\n"
    );
    assert!(!fixture.root.join("new[1].txt").exists());
    assert_eq!(fixture.git(&["write-tree"]), index_before);

    let undo_ready = undo_plan(&repo, &applied.recovery_id);
    let undone = undo(&repo, &applied.recovery_id, &undo_ready.confirmation_token);
    assert_eq!(undone.status, DiscardStatus::Undone, "{}", undone.message);
    assert!(!fixture.root.join("old.txt").exists());
    assert_eq!(
        fs::read_to_string(fixture.root.join("new[1].txt")).unwrap(),
        "moved bytes\n"
    );
    assert_eq!(fixture.git(&["write-tree"]), index_before);
}

#[test]
fn conflicts_and_nested_repositories_are_refused_without_a_recovery_write() {
    let fixture = Fixture::new("refusals");
    let nested = fixture.root.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let output = Command::new("git")
        .arg("-C")
        .arg(&nested)
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let repo = fixture.repo();
    let nested_plan = plan(&repo, &["nested".into()]);
    assert_eq!(nested_plan.status, DiscardStatus::Refused);
    assert!(nested_plan.message.contains("nested repository"));

    for args in [
        ["config", "user.name", "Nested Test"].as_slice(),
        ["config", "user.email", "nested@gitdash.invalid"].as_slice(),
    ] {
        let output = Command::new("git")
            .arg("-C")
            .arg(&nested)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
    }
    fs::write(nested.join("inside.txt"), "committed\n").unwrap();
    let output = Command::new("git")
        .arg("-C")
        .arg(&nested)
        .args(["add", "inside.txt"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let output = Command::new("git")
        .arg("-C")
        .arg(&nested)
        .args(["commit", "-qm", "nested seed"])
        .output()
        .unwrap();
    assert!(output.status.success());
    fixture.git(&["add", "nested"]);
    fixture.git(&["commit", "-qm", "track gitlink"]);
    fs::write(nested.join("inside.txt"), "dirty nested worktree\n").unwrap();
    let dirty_gitlink = plan(&repo, &["nested".into()]);
    assert_eq!(dirty_gitlink.status, DiscardStatus::Refused);
    assert!(dirty_gitlink.message.contains("gitlink/submodule"));

    fixture.write("conflict.txt", "base\n");
    fixture.git(&["add", "conflict.txt"]);
    fixture.git(&["commit", "-qm", "base conflict"]);
    fixture.git(&["switch", "-qc", "other"]);
    fixture.write("conflict.txt", "other\n");
    fixture.git(&["commit", "-qam", "other"]);
    fixture.git(&["switch", "-q", "main"]);
    fixture.write("conflict.txt", "main\n");
    fixture.git(&["commit", "-qam", "main"]);
    let merge = Command::new("git")
        .arg("-C")
        .arg(&fixture.root)
        .args(["merge", "other"])
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let conflict_plan = plan(&repo, &["conflict.txt".into()]);
    assert_eq!(conflict_plan.status, DiscardStatus::Refused);
    assert!(conflict_plan.message.contains("conflicted"));
    assert_eq!(fixture.git(&["for-each-ref", "refs/gitdash/discard"]), "");
}

#[cfg(unix)]
#[test]
fn untracked_symlink_is_recovered_without_following_its_target() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new("symlink");
    fixture.write("target.txt", "target stays\n");
    symlink("target.txt", fixture.root.join("link.txt")).unwrap();
    let repo = fixture.repo();
    let planned = plan(&repo, &["link.txt".into()]);
    let applied = apply(&repo, &["link.txt".into()], &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    assert!(fixture.root.join("target.txt").exists());
    assert!(fs::symlink_metadata(fixture.root.join("link.txt")).is_err());

    let undo_ready = undo_plan(&repo, &applied.recovery_id);
    let undone = undo(&repo, &applied.recovery_id, &undo_ready.confirmation_token);
    assert_eq!(undone.status, DiscardStatus::Undone, "{}", undone.message);
    assert!(fs::symlink_metadata(fixture.root.join("link.txt"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        fs::read_link(fixture.root.join("link.txt")).unwrap(),
        std::path::Path::new("target.txt")
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("target.txt")).unwrap(),
        "target stays\n"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn repository_root_symlink_is_refused_before_recovery_creation() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new("root-symlink");
    fixture.write("tracked.txt", "base\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "base"]);
    fixture.write("tracked.txt", "edit\n");
    let link = fixture.root.with_extension("root-link");
    let _ = fs::remove_file(&link);
    symlink(&fixture.root, &link).unwrap();
    let repo = Repo {
        path: link.display().to_string(),
        rel: "linked-root".into(),
        ..Repo::default()
    };

    let planned = plan(&repo, &["tracked.txt".into()]);
    let applied = apply(&repo, &["tracked.txt".into()], "discard-v1:untrusted");
    fs::remove_file(&link).unwrap();

    assert_eq!(planned.status, DiscardStatus::Refused);
    assert_eq!(applied.status, DiscardStatus::Refused);
    assert!(planned
        .message
        .contains("without following its final entry"));
    assert!(applied
        .message
        .contains("without following its final entry"));
    assert_eq!(fixture.git(&["for-each-ref", RECOVERY_REF_PREFIX]), "");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn opened_repository_root_keeps_git_and_file_access_on_the_same_directory() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new("root-swap");
    fixture.write("nested/file.txt", "inside\n");
    fixture.git(&["add", "nested/file.txt"]);
    fixture.git(&["commit", "-qm", "inside"]);
    let expected_head = fixture.git(&["rev-parse", "HEAD"]);
    let root = fixture.worktree();
    let moved = fixture.root.with_extension("opened-root");
    let outside = fixture.root.with_extension("replacement-root");
    let _ = fs::remove_dir_all(&moved);
    let _ = fs::remove_dir_all(&outside);
    fs::create_dir_all(outside.join("nested")).unwrap();
    fs::write(outside.join("nested/file.txt"), "outside\n").unwrap();
    fs::rename(&fixture.root, &moved).unwrap();
    symlink(&outside, &fixture.root).unwrap();

    let observed_head = head_oid(root.git()).unwrap();
    let removed = root.remove_entry("nested/file.txt");
    let outside_bytes = fs::read(outside.join("nested/file.txt")).unwrap();

    fs::remove_file(&fixture.root).unwrap();
    fs::rename(&moved, &fixture.root).unwrap();
    fs::remove_dir_all(&outside).unwrap();

    assert_eq!(observed_head, expected_head);
    assert!(removed.is_ok(), "{removed:?}");
    assert!(!fixture.root.join("nested/file.txt").exists());
    assert_eq!(outside_bytes, b"outside\n");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn opened_parent_prevents_ancestor_symlink_swap_from_redirecting_removal() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new("parent-swap");
    fixture.write("nested/file.txt", "inside\n");
    let root = fixture.worktree();
    let moved = fixture.root.join("nested-before-swap");
    let outside = fixture.root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("file.txt"), "outside\n").unwrap();

    let removed = root.remove_entry_with_test_hook("nested/file.txt", || {
        fs::rename(fixture.root.join("nested"), &moved).unwrap();
        symlink(&outside, fixture.root.join("nested")).unwrap();
    });
    let outside_bytes = fs::read(outside.join("file.txt")).unwrap();
    fs::remove_file(fixture.root.join("nested")).unwrap();
    fs::rename(&moved, fixture.root.join("nested")).unwrap();

    assert!(removed.is_ok(), "{removed:?}");
    assert!(!fixture.root.join("nested/file.txt").exists());
    assert_eq!(outside_bytes, b"outside\n");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn substituted_staged_file_is_rejected_before_rename() {
    use std::ffi::OsStr;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;

    let fixture = Fixture::new("staged-substitute");
    fixture.write("target.txt", "current\n");
    let root = fixture.worktree();
    let (mut staged, mut file) = root.create_staged_file("target.txt").unwrap();
    file.write_all(b"recovered\n").unwrap();
    file.sync_all().unwrap();
    root.seal_staged_file(&mut staged, &file, "target.txt")
        .unwrap();
    drop(file);
    let temporary_path = fixture
        .root
        .join(OsStr::from_bytes(staged.temporary_name().to_bytes()));
    fs::remove_file(&temporary_path).unwrap();
    fs::write(&temporary_path, "substitute\n").unwrap();

    let replaced = root.replace_with_staged(staged, "target.txt");
    let target = fs::read_to_string(fixture.root.join("target.txt")).unwrap();
    let substitute = fs::read_to_string(&temporary_path).unwrap();
    fs::remove_file(&temporary_path).unwrap();

    assert!(
        replaced
            .as_ref()
            .unwrap_err()
            .contains("was substituted before the final rename"),
        "{replaced:?}"
    );
    assert_eq!(target, "current\n");
    assert_eq!(substitute, "substitute\n");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn failed_final_guard_removes_newly_created_empty_parents() {
    let fixture = Fixture::new("created-parent-rollback");
    fixture.write("nested/tracked.txt", "index bytes\n");
    fixture.git(&["add", "nested/tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fs::remove_file(fixture.root.join("nested/tracked.txt")).unwrap();
    fs::remove_dir(fixture.root.join("nested")).unwrap();
    let selected = vec!["nested/tracked.txt".to_string()];
    let root = fixture.worktree();
    let before = snapshot(&root, &selected).unwrap();
    let path = before.paths[0].clone();

    let result = discard_path_with_test_hook(&root, &before, &path, || {
        fixture.git(&["rm", "--cached", "-q", "--", "nested/tracked.txt"]);
    });

    assert!(
        result
            .as_ref()
            .unwrap_err()
            .contains("index entry for nested/tracked.txt changed"),
        "{result:?}"
    );
    let created_parent = fixture.root.join("nested");
    let leftovers = fs::read_dir(&created_parent)
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    assert!(
        !created_parent.exists(),
        "a refused final write must not leave its newly created parent: {leftovers:?}"
    );
}

#[test]
fn discard_rechecks_each_path_immediately_before_handle_relative_write() {
    let fixture = Fixture::new("discard-path-race");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fixture.write("tracked.txt", "confirmed edit\n");

    let selected = vec!["tracked.txt".to_string()];
    let root = fixture.worktree();
    let before = snapshot(&root, &selected).unwrap();
    let path = before.paths[0].clone();
    let result = discard_path_with_test_hook(&root, &before, &path, || {
        fixture.write("tracked.txt", "intervening edit\n");
    });

    assert!(
        result
            .as_ref()
            .unwrap_err()
            .contains("changed immediately before discard"),
        "{result:?}"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "intervening edit\n",
        "the intervening write must not be replaced by the confirmed older state"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn final_symlink_swap_is_refused_without_following_its_target() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new("final-symlink-swap");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fixture.write("tracked.txt", "confirmed edit\n");
    let outside = fixture.root.with_extension("outside-target");
    let _ = fs::remove_file(&outside);
    fs::write(&outside, "outside\n").unwrap();
    let selected = vec!["tracked.txt".to_string()];
    let root = fixture.worktree();
    let before = snapshot(&root, &selected).unwrap();
    let path = before.paths[0].clone();

    let result = discard_path_with_test_hook(&root, &before, &path, || {
        fs::remove_file(fixture.root.join("tracked.txt")).unwrap();
        symlink(&outside, fixture.root.join("tracked.txt")).unwrap();
    });
    let outside_bytes = fs::read(&outside).unwrap();
    let final_is_symlink = fs::symlink_metadata(fixture.root.join("tracked.txt"))
        .unwrap()
        .file_type()
        .is_symlink();
    fs::remove_file(fixture.root.join("tracked.txt")).unwrap();
    fs::remove_file(&outside).unwrap();

    assert!(
        result
            .as_ref()
            .unwrap_err()
            .contains("changed immediately before discard"),
        "{result:?}"
    );
    assert!(final_is_symlink);
    assert_eq!(outside_bytes, b"outside\n");
}

#[test]
fn undo_rechecks_immediately_before_replacing_a_path() {
    let fixture = Fixture::new("undo-replace-race");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fixture.write("tracked.txt", "discarded edit\n");
    let repo = fixture.repo();
    let selected = vec!["tracked.txt".to_string()];
    let planned = plan(&repo, &selected);
    let applied = apply(&repo, &selected, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );

    let root = fixture.worktree();
    let recovery = load_recovery(root.git(), &applied.recovery_id).unwrap();
    let path = recovery.paths[0].clone();
    let result = restore_regular_blob_with_test_hook(&root, &recovery, &path, || {
        fixture.write("tracked.txt", "intervening edit\n");
    });

    assert!(
        result
            .as_ref()
            .unwrap_err()
            .contains("changed immediately before Undo"),
        "{result:?}"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "intervening edit\n",
        "the durable temporary recovery file must not replace the intervening edit"
    );
    assert!(fixture
        .git(&[
            "show-ref",
            "--verify",
            &format!("{RECOVERY_REF_PREFIX}{}", recovery.id)
        ])
        .contains(&recovery.oid));
}

#[test]
fn undo_rechecks_immediately_before_removing_a_path() {
    let fixture = Fixture::new("undo-remove-race");
    fixture.write("tracked.txt", "index bytes\n");
    fixture.git(&["add", "tracked.txt"]);
    fixture.git(&["commit", "-qm", "tracked"]);
    fs::remove_file(fixture.root.join("tracked.txt")).unwrap();
    let repo = fixture.repo();
    let selected = vec!["tracked.txt".to_string()];
    let planned = plan(&repo, &selected);
    let applied = apply(&repo, &selected, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );

    let root = fixture.worktree();
    let recovery = load_recovery(root.git(), &applied.recovery_id).unwrap();
    let path = recovery.paths[0].clone();
    assert_eq!(path.pre_kind, PreKind::Missing);
    let result = remove_exact_file_with_test_hook(&root, &recovery, &path, || {
        fixture.write("tracked.txt", "intervening edit\n");
    });

    assert!(
        result
            .as_ref()
            .unwrap_err()
            .contains("changed immediately before Undo"),
        "{result:?}"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("tracked.txt")).unwrap(),
        "intervening edit\n",
        "the intervening file must not be removed"
    );
}

#[test]
fn recovery_inventory_and_expected_old_drop_form_a_complete_lifecycle() {
    let fixture = Fixture::new("recovery-inventory");
    fixture.write("untracked.txt", "recover me\n");
    let repo = fixture.repo();
    let selected = vec!["untracked.txt".to_string()];
    let planned = plan(&repo, &selected);
    let applied = apply(&repo, &selected, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );

    let listed = inventory(&repo).unwrap();
    assert_eq!(listed.repo, repo.path);
    assert_eq!(listed.recoveries.len(), 1);
    let summary = &listed.recoveries[0];
    assert_eq!(summary.recovery_id, applied.recovery_id);
    assert!(summary.sealed);
    assert_eq!(summary.paths, selected);

    let ready = drop_recovery(
        &repo,
        &summary.recovery_id,
        &summary.expected_recovery_oid,
        false,
    );
    assert_eq!(ready.status, DiscardRecoveryDropStatus::Ready);
    assert_eq!(inventory(&repo).unwrap().recoveries.len(), 1);

    let stale = drop_recovery(
        &repo,
        &summary.recovery_id,
        &fixture.git(&["rev-parse", "HEAD"]),
        true,
    );
    assert_eq!(stale.status, DiscardRecoveryDropStatus::Refused);
    assert_eq!(inventory(&repo).unwrap().recoveries.len(), 1);

    let dropped = drop_recovery(
        &repo,
        &summary.recovery_id,
        &summary.expected_recovery_oid,
        true,
    );
    assert_eq!(dropped.status, DiscardRecoveryDropStatus::Dropped);
    assert!(inventory(&repo).unwrap().recoveries.is_empty());
}

#[test]
fn recovery_drop_expected_old_rejects_a_ref_race() {
    let fixture = Fixture::new("recovery-drop-race");
    fixture.write("untracked.txt", "recover me\n");
    let repo = fixture.repo();
    let selected = vec!["untracked.txt".to_string()];
    let planned = plan(&repo, &selected);
    let applied = apply(&repo, &selected, &planned.confirmation_token);
    assert_eq!(
        applied.status,
        DiscardStatus::Applied,
        "{}",
        applied.message
    );
    let root = fixture.worktree();
    let recovery = load_recovery(root.git(), &applied.recovery_id).unwrap();
    let reference = format!("{RECOVERY_REF_PREFIX}{}", recovery.id);
    let initial_recovery_oid = fixture.git(&["rev-parse", &format!("{}^", recovery.oid)]);

    let result = drop_recovery_with_test_hook(&repo, &recovery.id, &recovery.oid, || {
        fixture.git(&[
            "update-ref",
            &reference,
            &initial_recovery_oid,
            &recovery.oid,
        ]);
    });

    assert_eq!(result.status, DiscardRecoveryDropStatus::Refused);
    assert_eq!(
        fixture.git(&["rev-parse", &reference]),
        initial_recovery_oid
    );
}
