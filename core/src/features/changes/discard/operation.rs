//! Plan/confirm orchestration for guarded working-tree discard and recovery-backed Undo.

use super::contract::*;
use super::filesystem::restore_recovery;
use super::model::*;
use super::recovery::{
    create_recovery, delete_recovery, descriptor_matches_pre, prepare_undo, seal_recovery,
};
use super::snapshot::*;
use super::worktree::WorktreeRoot;
use crate::domain::repository::Repo;
use crate::git;
use std::io::Write;
use std::path::Path;

pub fn plan(repo: &Repo, paths: &[String]) -> DiscardOperationResult {
    let dir = Path::new(&repo.path);
    let root = match WorktreeRoot::open(dir) {
        Ok(root) => root,
        Err(error) => {
            return DiscardOperationResult::refused(repo, DiscardOperation::Discard, error)
        }
    };
    match snapshot(&root, paths) {
        Ok(snapshot) => ready_discard(repo, &snapshot),
        Err(error) => DiscardOperationResult::refused(repo, DiscardOperation::Discard, error),
    }
}

pub fn apply(
    repo: &Repo,
    paths: &[String],
    confirmation_token: &str,
    recovery_mode: DiscardRecoveryMode,
) -> DiscardOperationResult {
    let dir = Path::new(&repo.path);
    let root = match WorktreeRoot::open(dir) {
        Ok(root) => root,
        Err(error) => return DiscardOperationResult::refused_discard(repo, recovery_mode, error),
    };
    let before = match snapshot(&root, paths) {
        Ok(snapshot) => snapshot,
        Err(error) => return DiscardOperationResult::refused_discard(repo, recovery_mode, error),
    };
    if confirmation_token != before.confirmation_token {
        return DiscardOperationResult::refused_discard(
            repo,
            recovery_mode,
            "The working tree or index changed after confirmation; nothing was discarded",
        );
    }

    match recovery_mode {
        DiscardRecoveryMode::Create => apply_with_recovery(repo, &root, paths, before),
        DiscardRecoveryMode::Omit => apply_without_recovery(repo, &root, before),
    }
}

fn apply_with_recovery(
    repo: &Repo,
    root: &WorktreeRoot,
    paths: &[String],
    before: Snapshot,
) -> DiscardOperationResult {
    let mut recovery = match create_recovery(root, &before) {
        Ok(recovery) => recovery,
        Err(error) => {
            return DiscardOperationResult::failed_after(
                repo,
                DiscardOperation::Discard,
                Some(DiscardRecoveryMode::Create),
                "",
                before
                    .paths
                    .iter()
                    .map(PathState::discard_result_path)
                    .collect(),
                format!("Could not write the recovery; nothing was discarded: {error}"),
            )
        }
    };

    // Hashing and recovery construction deliberately happen outside the real index. Re-read
    // once more after the durable ref exists: a file edited during backup must stop before the
    // first work-tree mutation, not turn the recovery into a picture of another instant.
    let stable = snapshot(root, paths);
    if stable
        .as_ref()
        .map(|state| state.confirmation_token.as_str())
        != Ok(before.confirmation_token.as_str())
    {
        let _ = delete_recovery(root.git(), &recovery);
        return DiscardOperationResult::refused_discard(
            repo,
            DiscardRecoveryMode::Create,
            "The working tree or index changed while the recovery was written; nothing was discarded",
        );
    }

    let public_paths: Vec<_> = before
        .paths
        .iter()
        .map(PathState::discard_result_path)
        .collect();
    let discard_result = discard_to_index(root, &before);
    if let Err(seal_error) = seal_recovery(root, &mut recovery) {
        let operation = discard_result
            .as_ref()
            .err()
            .map(|error| format!(" The write attempt also reported: {error}."))
            .unwrap_or_default();
        return DiscardOperationResult::failed_after(
            repo,
            DiscardOperation::Discard,
            Some(DiscardRecoveryMode::Create),
            &recovery.id,
            public_paths,
            format!(
                "Discard could not durably bind its exact post-state: {seal_error}.{operation} The byte-exact pre-state recovery was kept, but automatic Undo is disabled to avoid overwriting an unrecorded edit"
            ),
        );
    }
    if let Err(error) = discard_result {
        return DiscardOperationResult::failed_after(
            repo,
            DiscardOperation::Discard,
            Some(DiscardRecoveryMode::Create),
            &recovery.id,
            public_paths,
            format!(
                "Discard stopped after the recovery was saved: {error}. Undo with recovery {}",
                recovery.id
            ),
        );
    }
    if let Err(error) = verify_recoverable_post_state(root, &recovery) {
        return DiscardOperationResult::failed_after(
            repo,
            DiscardOperation::Discard,
            Some(DiscardRecoveryMode::Create),
            &recovery.id,
            public_paths,
            format!(
                "Discard did not reach its verified post-state: {error}. Recovery {} was kept",
                recovery.id
            ),
        );
    }

    DiscardOperationResult {
        operation: DiscardOperation::Discard,
        recovery_mode: Some(DiscardRecoveryMode::Create),
        repo: repo.path.clone(),
        status: DiscardStatus::Applied,
        message: format!(
            "Discarded {} working-tree path(s); recovery {} can undo it",
            before
                .paths
                .iter()
                .filter(|path| path.action != Action::KeepAbsent)
                .count(),
            recovery.id
        ),
        recovery_id: recovery.id,
        paths: public_paths,
        ..DiscardOperationResult::default()
    }
}

fn apply_without_recovery(
    repo: &Repo,
    root: &WorktreeRoot,
    before: Snapshot,
) -> DiscardOperationResult {
    let public_paths: Vec<_> = before
        .paths
        .iter()
        .map(PathState::discard_result_path)
        .collect();
    if let Err(error) = discard_to_index(root, &before) {
        return DiscardOperationResult::failed_after(
            repo,
            DiscardOperation::Discard,
            Some(DiscardRecoveryMode::Omit),
            "",
            public_paths,
            format!(
                "Discard without recovery stopped: {error}. GitDash created no recovery; earlier paths may already have been discarded"
            ),
        );
    }
    if let Err(error) = verify_discard_effect(root, &before.head, &before.paths) {
        return DiscardOperationResult::failed_after(
            repo,
            DiscardOperation::Discard,
            Some(DiscardRecoveryMode::Omit),
            "",
            public_paths,
            format!(
                "Discard without recovery did not reach its verified post-state: {error}. GitDash created no recovery; inspect the listed paths before continuing"
            ),
        );
    }

    DiscardOperationResult {
        operation: DiscardOperation::Discard,
        recovery_mode: Some(DiscardRecoveryMode::Omit),
        repo: repo.path.clone(),
        status: DiscardStatus::Applied,
        message: format!(
            "Discarded {} working-tree path(s) without creating a recovery; GitDash Undo is unavailable",
            before
                .paths
                .iter()
                .filter(|path| path.action != Action::KeepAbsent)
                .count(),
        ),
        paths: public_paths,
        ..DiscardOperationResult::default()
    }
}

pub fn undo_plan(repo: &Repo, recovery_id: &str) -> DiscardOperationResult {
    let root = match WorktreeRoot::open(Path::new(&repo.path)) {
        Ok(root) => root,
        Err(error) => return DiscardOperationResult::refused(repo, DiscardOperation::Undo, error),
    };
    match prepare_undo(&root, recovery_id) {
        Ok(prepared) => ready_undo(repo, &prepared).unwrap_or_else(|error| {
            DiscardOperationResult::refused(repo, DiscardOperation::Undo, error)
        }),
        Err(error) => DiscardOperationResult::refused(repo, DiscardOperation::Undo, error),
    }
}

pub fn undo(repo: &Repo, recovery_id: &str, confirmation_token: &str) -> DiscardOperationResult {
    let dir = Path::new(&repo.path);
    let root = match WorktreeRoot::open(dir) {
        Ok(root) => root,
        Err(error) => return DiscardOperationResult::refused(repo, DiscardOperation::Undo, error),
    };
    let prepared = match prepare_undo(&root, recovery_id) {
        Ok(prepared) => prepared,
        Err(error) => return DiscardOperationResult::refused(repo, DiscardOperation::Undo, error),
    };
    if confirmation_token != prepared.confirmation_token {
        return DiscardOperationResult::refused(
            repo,
            DiscardOperation::Undo,
            "The discard post-state changed after confirmation; nothing was restored",
        );
    }
    let public_paths = match undo_result_paths(&prepared.recovery, &prepared.states) {
        Ok(paths) => paths,
        Err(error) => return DiscardOperationResult::refused(repo, DiscardOperation::Undo, error),
    };
    let counts = UndoEffectCounts::from_states(&prepared.states);
    let recovery = prepared.recovery;
    if let Err(error) = restore_recovery(&root, &recovery, &prepared.states) {
        return DiscardOperationResult::failed_after(
            repo,
            DiscardOperation::Undo,
            None,
            &recovery.id,
            public_paths,
            format!("Undo failed; recovery {} was kept: {error}", recovery.id),
        );
    }
    let divergent = match verify_undo_states(&root, &recovery, &prepared.states) {
        Ok(divergent) => divergent,
        Err(error) => {
            return DiscardOperationResult::failed_after(
                repo,
                DiscardOperation::Undo,
                None,
                &recovery.id,
                public_paths,
                format!(
                    "Undo could not verify its result ({error}); recovery {} was kept",
                    recovery.id
                ),
            )
        }
    };
    if !divergent.is_empty() {
        return DiscardOperationResult::failed_after(
            repo,
            DiscardOperation::Undo,
            None,
            &recovery.id,
            public_paths,
            format!(
                "Undo restored {} path(s), left {} already-original path(s) unchanged, and preserved {} externally changed path(s) ({}); recovery {} was kept for inspection or retry",
                counts.restore,
                counts.already_original,
                counts.preserve_diverged,
                divergent.join(", "),
                recovery.id
            ),
        );
    }

    let cleanup = delete_recovery(root.git(), &recovery).err();
    let summary = format!(
        "Undo restored {} path(s); {} path(s) were already original",
        counts.restore, counts.already_original
    );
    DiscardOperationResult {
        operation: DiscardOperation::Undo,
        repo: repo.path.clone(),
        status: DiscardStatus::Undone,
        message: cleanup.map_or(summary.clone(), |error| {
            format!("{summary}; the recovery ref was retained: {error}")
        }),
        recovery_id: recovery.id,
        paths: public_paths,
        ..DiscardOperationResult::default()
    }
}

fn verify_undo_states(
    root: &WorktreeRoot,
    recovery: &Recovery,
    states: &[UndoPathState],
) -> Result<Vec<String>, String> {
    if states.len() != recovery.paths.len() {
        return Err("the confirmed recovery path set is inconsistent".into());
    }
    if head_oid(root.git())? != recovery.head {
        return Err("HEAD changed during Undo".into());
    }
    if !git::working_tree::conflicted_paths(root.git(), &[])?.is_empty() {
        return Err("an unmerged entry appeared during Undo".into());
    }
    let mut divergent = Vec::new();
    for (path, state) in recovery.paths.iter().zip(states) {
        if index_entry(root.git(), &path.path)? != path.index {
            return Err(format!(
                "the index entry for {} changed during Undo",
                path.path
            ));
        }
        let current = worktree_descriptor(root, &path.path, false)?;
        match state {
            UndoPathState::Original | UndoPathState::Discarded => {
                if !descriptor_matches_pre(&current, path) {
                    return Err(format!(
                        "{} did not retain its recovered byte-and-mode state",
                        path.path
                    ));
                }
            }
            UndoPathState::Diverged => {
                let recorded = path.post.as_ref().ok_or_else(|| {
                    format!("Recovery {} lost post-state for {}", recovery.id, path.path)
                })?;
                if current != recorded.descriptor {
                    return Err(format!(
                        "externally changed path {} moved again during Undo",
                        path.path
                    ));
                }
                divergent.push(path.path.clone());
            }
        }
    }
    Ok(divergent)
}

fn ready_discard(repo: &Repo, snapshot: &Snapshot) -> DiscardOperationResult {
    let count = snapshot
        .paths
        .iter()
        .filter(|path| path.action != Action::KeepAbsent)
        .count();
    DiscardOperationResult {
        operation: DiscardOperation::Discard,
        repo: repo.path.clone(),
        status: DiscardStatus::Ready,
        message: format!(
            "Ready to discard {count} exact working-tree path(s); choose whether to create a private recovery when confirming; the index will not change"
        ),
        confirmation_token: snapshot.confirmation_token.clone(),
        paths: snapshot
            .paths
            .iter()
            .map(PathState::discard_result_path)
            .collect(),
        ..DiscardOperationResult::default()
    }
}

fn ready_undo(repo: &Repo, prepared: &PreparedUndo) -> Result<DiscardOperationResult, String> {
    let counts = UndoEffectCounts::from_states(&prepared.states);
    Ok(DiscardOperationResult {
        operation: DiscardOperation::Undo,
        recovery_mode: None,
        repo: repo.path.clone(),
        status: DiscardStatus::Ready,
        message: format!(
            "Ready to apply recovery {}: restore {} path(s), leave {} already-original path(s) unchanged, and preserve {} externally changed path(s)",
            prepared.recovery.id,
            counts.restore,
            counts.already_original,
            counts.preserve_diverged,
        ),
        confirmation_token: prepared.confirmation_token.clone(),
        recovery_id: prepared.recovery.id.clone(),
        paths: undo_result_paths(&prepared.recovery, &prepared.states)?,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct UndoEffectCounts {
    restore: usize,
    already_original: usize,
    preserve_diverged: usize,
}

impl UndoEffectCounts {
    fn from_states(states: &[UndoPathState]) -> Self {
        let mut counts = Self::default();
        for state in states {
            match state {
                UndoPathState::Original => counts.already_original += 1,
                UndoPathState::Discarded => counts.restore += 1,
                UndoPathState::Diverged => counts.preserve_diverged += 1,
            }
        }
        counts
    }
}

fn undo_result_paths(
    recovery: &Recovery,
    states: &[UndoPathState],
) -> Result<Vec<DiscardPathPlan>, String> {
    if recovery.paths.len() != states.len() {
        return Err("the prepared Undo path effects are inconsistent".into());
    }
    Ok(recovery
        .paths
        .iter()
        .zip(states)
        .map(|(path, state)| path.undo_result_path(*state))
        .collect())
}

pub(super) fn discard_to_index(root: &WorktreeRoot, snapshot: &Snapshot) -> Result<(), String> {
    // Restore tracked paths before removing untracked paths. This preserves a stable partial
    // progress order while giving every individual write its own immediate compare-and-stop guard.
    for action in [Action::RestoreFromIndex, Action::RemoveUntracked] {
        for path in snapshot.paths.iter().filter(|path| path.action == action) {
            discard_path(root, snapshot, path, || {})?;
        }
    }
    Ok(())
}

fn ensure_discard_guard(
    root: &WorktreeRoot,
    snapshot: &Snapshot,
    path: &PathState,
) -> Result<(), String> {
    if head_oid(root.git())? != snapshot.head {
        return Err("HEAD changed immediately before discard".into());
    }
    if !git::working_tree::conflicted_paths(root.git(), &[])?.is_empty() {
        return Err("an unmerged entry appeared immediately before discard".into());
    }
    if index_entry(root.git(), &path.path)? != path.index {
        return Err(format!(
            "the index entry for {} changed immediately before discard",
            path.path
        ));
    }
    let current = worktree_descriptor(root, &path.path, false)?;
    if current.kind != path.pre_kind
        || current.mode != path.pre_mode
        || current.oid != path.pre_oid
        || current.permissions != path.pre_permissions
    {
        return Err(format!("{} changed immediately before discard", path.path));
    }
    Ok(())
}

fn discard_path<F>(
    root: &WorktreeRoot,
    snapshot: &Snapshot,
    path: &PathState,
    before_final_check: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    ensure_discard_guard(root, snapshot, path)?;
    match path.action {
        Action::RestoreFromIndex => restore_index_entry(root, snapshot, path, before_final_check),
        Action::RemoveUntracked => {
            before_final_check();
            ensure_discard_guard(root, snapshot, path)?;
            root.remove_entry(&path.path)
        }
        Action::KeepAbsent => return Ok(()),
    }
}

fn restore_index_entry<F>(
    root: &WorktreeRoot,
    snapshot: &Snapshot,
    path: &PathState,
    before_final_check: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    let index = path
        .index
        .as_ref()
        .ok_or_else(|| format!("{} lost its saved index entry", path.path))?;
    if index.mode == "120000" {
        let out = git::command::run_raw(root.git(), &["cat-file", "blob", &index.oid]);
        if !out.ok() {
            return Err(format!(
                "could not read index symlink bytes for {}: {}",
                path.path,
                out.err_reason()
            ));
        }
        let temporary = root.create_staged_symlink(&path.path, &out.stdout)?;
        before_final_check();
        ensure_discard_guard(root, snapshot, path)?;
        return root.replace_with_staged(temporary, &path.path);
    }
    if !matches!(index.mode.as_str(), "100644" | "100755") {
        return Err(format!(
            "{} has unsupported saved index mode {}",
            path.path, index.mode
        ));
    }
    let (mut temporary, mut file) = root.create_staged_file(&path.path)?;
    set_index_permissions(&file, index, &path.path)?;
    let path_argument = format!("--path={}", path.path);
    let mut write_error = None;
    let out = git::command::run_stdout_chunks_with_config(
        root.git(),
        &[],
        &["cat-file", "--filters", &path_argument, &index.oid],
        |chunk| {
            if write_error.is_none() {
                write_error = file.write_all(chunk).err();
            }
        },
    );
    if !out.ok() {
        return Err(format!(
            "could not materialize the saved index bytes for {}: {}",
            path.path,
            out.err_reason()
        ));
    }
    if let Some(error) = write_error {
        return Err(format!(
            "could not stage the saved index bytes for {}: {error}",
            path.path
        ));
    }
    file.flush()
        .map_err(|error| format!("could not flush index bytes for {}: {error}", path.path))?;
    file.sync_all()
        .map_err(|error| format!("could not sync index bytes for {}: {error}", path.path))?;
    root.seal_staged_file(&mut temporary, &file, &path.path)?;
    drop(file);
    before_final_check();
    ensure_discard_guard(root, snapshot, path)?;
    root.replace_with_staged(temporary, &path.path)
}

#[cfg(unix)]
fn set_index_permissions(
    file: &std::fs::File,
    index: &IndexEntry,
    path: &str,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let permissions = if index.mode == "100755" { 0o755 } else { 0o644 };
    file.set_permissions(std::fs::Permissions::from_mode(permissions))
        .map_err(|error| format!("could not set index permissions for {path}: {error}"))
}

#[cfg(not(unix))]
fn set_index_permissions(
    _file: &std::fs::File,
    _index: &IndexEntry,
    _path: &str,
) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
pub(super) fn discard_path_with_test_hook<F>(
    root: &WorktreeRoot,
    snapshot: &Snapshot,
    path: &PathState,
    before_final_check: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    discard_path(root, snapshot, path, before_final_check)
}

fn verify_discard_effect(
    root: &WorktreeRoot,
    expected_head: &str,
    paths: &[PathState],
) -> Result<(), String> {
    if head_oid(root.git())? != expected_head {
        return Err("HEAD changed during the operation".into());
    }
    if !git::working_tree::conflicted_paths(root.git(), &[])?.is_empty() {
        return Err("an unmerged entry appeared during the operation".into());
    }
    for path in paths {
        if index_entry(root.git(), &path.path)? != path.index {
            return Err(format!("the index entry for {} changed", path.path));
        }
        let current = worktree_descriptor(root, &path.path, false)?;
        match path.action {
            Action::RestoreFromIndex => {
                if exact_untracked(root.git(), &path.path)? || !diff_quiet(root.git(), &path.path)?
                {
                    return Err(format!(
                        "{} is not clean against the saved index",
                        path.path
                    ));
                }
            }
            Action::RemoveUntracked if current.kind != PreKind::Missing => {
                return Err(format!("{} still exists", path.path))
            }
            Action::KeepAbsent if current.kind != PreKind::Missing => {
                return Err(format!(
                    "staged-absent path {} unexpectedly exists",
                    path.path
                ));
            }
            Action::RemoveUntracked | Action::KeepAbsent => {}
        }
    }
    Ok(())
}

fn verify_recoverable_post_state(root: &WorktreeRoot, recovery: &Recovery) -> Result<(), String> {
    verify_discard_effect(root, &recovery.head, &recovery.paths)?;
    for path in &recovery.paths {
        let recorded = path
            .post
            .as_ref()
            .ok_or_else(|| format!("the exact post-state for {} was not sealed", path.path))?;
        let expected_state = match path.action {
            Action::RestoreFromIndex | Action::RemoveUntracked => UndoPathState::Discarded,
            Action::KeepAbsent => UndoPathState::Original,
        };
        let current = worktree_descriptor(root, &path.path, false)?;
        if recorded.state != expected_state || current != recorded.descriptor {
            return Err(format!(
                "{} changed after its exact discard post-state was sealed",
                path.path
            ));
        }
    }
    Ok(())
}
