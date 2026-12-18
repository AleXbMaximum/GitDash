//! Byte-exact recovery writes rooted in opened work-tree directory capabilities.

use super::model::*;
use super::snapshot::{head_oid, index_entry, worktree_descriptor};
use super::worktree::WorktreeRoot;
use crate::git;
use std::fs::File;
use std::io::Write;

pub(super) fn restore_recovery(
    root: &WorktreeRoot,
    recovery: &Recovery,
    states: &[UndoPathState],
) -> Result<(), String> {
    if states.len() != recovery.paths.len() {
        return Err("the confirmed recovery path set is inconsistent".into());
    }
    for (path, state) in recovery.paths.iter().zip(states) {
        if matches!(state, UndoPathState::Original | UndoPathState::Diverged)
            || path.action == Action::KeepAbsent
        {
            continue;
        }
        ensure_undo_guard(root, recovery, path)?;
        match path.pre_kind {
            PreKind::Missing => remove_exact_file(root, recovery, path, || {})?,
            PreKind::Regular => restore_regular_blob(root, recovery, path, || {})?,
            PreKind::Symlink => restore_symlink_blob(root, recovery, path)?,
        }
    }
    Ok(())
}

fn ensure_undo_guard(
    root: &WorktreeRoot,
    recovery: &Recovery,
    path: &PathState,
) -> Result<(), String> {
    if head_oid(root.git())? != recovery.head {
        return Err("HEAD changed during Undo; the recovery was kept".into());
    }
    if !git::working_tree::conflicted_paths(root.git(), &[])?.is_empty() {
        return Err("an unmerged entry appeared during Undo; the recovery was kept".into());
    }
    if index_entry(root.git(), &path.path)? != path.index {
        return Err(format!(
            "the index entry for {} changed during Undo; the recovery was kept",
            path.path
        ));
    }
    let recorded = path.post.as_ref().ok_or_else(|| {
        format!(
            "Recovery {} has no exact discard post-state for {}",
            recovery.id, path.path
        )
    })?;
    if recorded.state != UndoPathState::Discarded
        || worktree_descriptor(root, &path.path, false)? != recorded.descriptor
    {
        return Err(format!(
            "{} changed immediately before Undo; the recovery was kept",
            path.path
        ));
    }
    Ok(())
}

fn remove_exact_file<F>(
    root: &WorktreeRoot,
    recovery: &Recovery,
    path: &PathState,
    before_final_check: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    before_final_check();
    ensure_undo_guard(root, recovery, path)?;
    root.remove_entry(&path.path)
}

fn restore_regular_blob<F>(
    root: &WorktreeRoot,
    recovery: &Recovery,
    path: &PathState,
    before_final_check: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    let (mut temporary, mut file) = root.create_staged_file(&path.path)?;
    // Set the recovered access mode before writing so private content is never staged with
    // broader permissions. The opened descriptor remains writable when that mode is read-only.
    set_recovered_permissions(&file, path)?;
    let mut write_error = None;
    let out = git::command::run_stdout_chunks_with_config(
        root.git(),
        &[],
        &["cat-file", "blob", &path.pre_oid],
        |chunk| {
            if write_error.is_none() {
                write_error = file.write_all(chunk).err();
            }
        },
    );
    if !out.ok() {
        return Err(format!(
            "could not read recovery bytes for {}: {}",
            path.path,
            out.err_reason()
        ));
    }
    if let Some(error) = write_error {
        return Err(format!(
            "could not write recovery bytes for {}: {error}",
            path.path
        ));
    }
    file.flush()
        .map_err(|error| format!("could not flush recovery bytes for {}: {error}", path.path))?;
    file.sync_all().map_err(|error| {
        format!(
            "could not make recovered bytes durable for {}: {error}",
            path.path
        )
    })?;
    root.seal_staged_file(&mut temporary, &file, &path.path)?;
    drop(file);
    before_final_check();
    ensure_undo_guard(root, recovery, path)?;
    root.replace_with_staged(temporary, &path.path)
}

#[cfg(test)]
pub(super) fn restore_regular_blob_with_test_hook<F>(
    root: &WorktreeRoot,
    recovery: &Recovery,
    path: &PathState,
    before_final_check: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    restore_regular_blob(root, recovery, path, before_final_check)
}

#[cfg(test)]
pub(super) fn remove_exact_file_with_test_hook<F>(
    root: &WorktreeRoot,
    recovery: &Recovery,
    path: &PathState,
    before_final_check: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    remove_exact_file(root, recovery, path, before_final_check)
}

#[cfg(unix)]
fn set_recovered_permissions(file: &File, path: &PathState) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = path
        .pre_permissions
        .ok_or_else(|| format!("recovery {} lost its Unix permission bits", path.path))?;
    file.set_permissions(std::fs::Permissions::from_mode(mode))
        .map_err(|error| format!("could not restore permissions for {}: {error}", path.path))
}

#[cfg(not(unix))]
fn set_recovered_permissions(_file: &File, _path: &PathState) -> Result<(), String> {
    Ok(())
}

fn restore_symlink_blob(
    root: &WorktreeRoot,
    recovery: &Recovery,
    path: &PathState,
) -> Result<(), String> {
    let out = git::command::run_raw(root.git(), &["cat-file", "blob", &path.pre_oid]);
    if !out.ok() {
        return Err(format!(
            "could not read recovery link for {}: {}",
            path.path,
            out.err_reason()
        ));
    }
    let temporary = root.create_staged_symlink(&path.path, &out.stdout)?;
    ensure_undo_guard(root, recovery, path)?;
    root.replace_with_staged(temporary, &path.path)
}
