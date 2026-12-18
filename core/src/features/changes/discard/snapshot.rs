//! Read-only exact-path snapshots and confirmation-token construction.

use super::model::*;
use super::worktree::{OpenedEntry, WorktreeRoot};
use crate::git;
use crate::git::command::PinnedGitDirectory;
use std::fs;
use std::path::{Component, Path};

pub(super) fn snapshot(root: &WorktreeRoot, requested: &[String]) -> Result<Snapshot, String> {
    let paths = exact_paths(requested)?;
    let conflicts = git::working_tree::conflicted_paths(root.git(), &[])?;
    if let Some(path) = conflicts.first() {
        return Err(format!(
            "{path} is still conflicted; discard is disabled until the repository has no unmerged entries"
        ));
    }
    let head = head_oid(root.git())?;
    let mut states = Vec::with_capacity(paths.len());
    for path in paths {
        states.push(read_path_state(root, &path)?);
    }
    if states.iter().all(|path| path.action == Action::KeepAbsent) {
        return Err("None of the exact paths has a working-tree change to discard".into());
    }
    let confirmation_token = discard_confirmation_token(root.git(), &head, &states)?;
    Ok(Snapshot {
        head,
        confirmation_token,
        paths: states,
    })
}

pub(super) fn exact_paths(requested: &[String]) -> Result<Vec<String>, String> {
    if requested.is_empty() {
        return Err("Discard needs at least one exact repository-relative file path".into());
    }
    let mut paths = Vec::with_capacity(requested.len());
    for raw in requested {
        if raw.is_empty() || raw.ends_with('/') {
            return Err(format!(
                "{raw:?} is not an exact file path; expand directories to their visible files"
            ));
        }
        let path = Path::new(raw);
        if path.is_absolute()
            || path
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(format!(
                "{raw:?} is not a safe repository-relative literal path"
            ));
        }
        if path.components().any(|part| {
            let Component::Normal(name) = part else {
                return false;
            };
            let lower = name.to_string_lossy().to_ascii_lowercase();
            let normalized = lower.trim_end_matches([' ', '.']);
            normalized == ".git"
                || normalized.starts_with(".git:")
                || normalized.starts_with("git~")
        }) {
            return Err(format!(
                "{raw:?} enters a Git administrative directory; discard paths must stay in the work tree"
            ));
        }
        paths.push(raw.clone());
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

pub(super) fn read_path_state(root: &WorktreeRoot, path: &str) -> Result<PathState, String> {
    let index = index_entry(root.git(), path)?;
    if index.as_ref().is_some_and(|entry| entry.mode == "160000") {
        return Err(format!(
            "{path} is a gitlink/submodule; GitDash will not recurse into or discard a nested repository"
        ));
    }

    let descriptor = worktree_descriptor(root, path, false)?;
    let pre_kind = descriptor.kind;
    let untracked = exact_untracked(root.git(), path)?;
    let action = if untracked {
        if index.is_some() {
            return Err(format!(
                "{path} is both indexed and New; refresh before discarding"
            ));
        }
        Action::RemoveUntracked
    } else if index.is_some() {
        if diff_quiet(root.git(), path)? {
            return Err(format!(
                "{path} has no working-tree-side change (staged-only and clean files are not discard targets)"
            ));
        }
        Action::RestoreFromIndex
    } else if pre_kind == PreKind::Missing && head_has_path(root.git(), path)? {
        // The source side of a staged rename is intentionally accepted as the inert half of
        // the exact two-path selection. Acting on only the destination would make rename
        // callers special-case the engine's safety contract.
        Action::KeepAbsent
    } else {
        return Err(format!(
            "{path} is not an exact unstaged or New path (ignored and staged-only files are not discard targets)"
        ));
    };

    Ok(PathState {
        path: path.to_string(),
        action,
        pre_kind,
        pre_mode: descriptor.mode,
        pre_oid: descriptor.oid,
        pre_permissions: descriptor.permissions,
        index,
        post: None,
    })
}

pub(super) fn worktree_descriptor(
    root: &WorktreeRoot,
    path: &str,
    write_object: bool,
) -> Result<WorktreeDescriptor, String> {
    match root.read_entry(path)? {
        OpenedEntry::Missing => {
            return Ok(WorktreeDescriptor {
                kind: PreKind::Missing,
                mode: "-".into(),
                oid: "-".into(),
                permissions: None,
            })
        }
        OpenedEntry::Symlink(target) => {
            let oid = hash_bytes(root.git(), &target, write_object)?;
            return Ok(WorktreeDescriptor {
                kind: PreKind::Symlink,
                mode: "120000".into(),
                oid,
                permissions: None,
            });
        }
        OpenedEntry::Regular { file, metadata } => {
            let mode = regular_mode(&metadata);
            let permissions = unix_permissions(&metadata);
            let input = file
                .try_clone()
                .map_err(|error| format!("could not retain opened bytes for {path}: {error}"))?;
            let mut args = vec!["hash-object"];
            if write_object {
                args.push("-w");
            }
            args.extend(["--no-filters", "--stdin"]);
            let out = git::command::run_raw_with_file_stdin(root.git(), &args, input);
            let oid = oid_from_raw(&out, &format!("could not hash {path}"))?;
            if !root.regular_file_is_unchanged(path, &metadata, &file)? {
                return Err(format!("{path} changed while its bytes were being hashed"));
            }
            Ok(WorktreeDescriptor {
                kind: PreKind::Regular,
                mode,
                oid,
                permissions,
            })
        }
    }
}

#[cfg(unix)]
pub(super) fn regular_mode(metadata: &fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    if metadata.permissions().mode() & 0o111 == 0 {
        "100644"
    } else {
        "100755"
    }
    .into()
}

#[cfg(unix)]
pub(super) fn unix_permissions(metadata: &fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
pub(super) fn unix_permissions(_metadata: &fs::Metadata) -> Option<u32> {
    None
}

#[cfg(not(unix))]
pub(super) fn regular_mode(_metadata: &fs::Metadata) -> String {
    "100644".into()
}

pub(super) fn hash_bytes(
    dir: &PinnedGitDirectory,
    bytes: &[u8],
    write: bool,
) -> Result<String, String> {
    let args: &[&str] = if write {
        &["hash-object", "-w", "--stdin"]
    } else {
        &["hash-object", "--stdin"]
    };
    let out = git::command::run_raw_with_stdin(dir, args, bytes);
    oid_from_raw(&out, "git hash-object failed")
}

pub(super) fn oid_from_raw(
    out: &crate::git::output::RawOut,
    context: &str,
) -> Result<String, String> {
    if !out.ok() {
        return Err(format!("{context}: {}", out.err_reason()));
    }
    let text = std::str::from_utf8(&out.stdout)
        .map_err(|_| format!("{context}: git returned a non-UTF-8 object id"))?
        .trim();
    if !valid_oid(text) {
        return Err(format!("{context}: git returned an invalid object id"));
    }
    Ok(text.to_ascii_lowercase())
}

pub(super) fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64) && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn head_oid(dir: &PinnedGitDirectory) -> Result<String, String> {
    let out = git::command::run(dir, &["rev-parse", "--verify", "-q", "HEAD"]);
    match out.code {
        0 if valid_oid(out.text()) => Ok(out.text().to_ascii_lowercase()),
        1 => Ok(String::new()),
        _ => Err(format!("could not read HEAD: {}", out.err_reason())),
    }
}

pub(super) fn index_entry(
    dir: &PinnedGitDirectory,
    path: &str,
) -> Result<Option<IndexEntry>, String> {
    let out = git::command::run_raw(
        dir,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--stage",
            "-z",
            "--",
            path,
        ],
    );
    if !out.ok() {
        return Err(format!(
            "could not read the index for {path}: {}",
            out.err_reason()
        ));
    }
    let mut found = None;
    for record in out
        .stdout
        .split(|byte| *byte == 0)
        .filter(|row| !row.is_empty())
    {
        let Some(tab) = record.iter().position(|byte| *byte == b'\t') else {
            return Err(format!("git returned malformed index data for {path}"));
        };
        if &record[tab + 1..] != path.as_bytes() {
            return Err(format!("git widened literal index path {path}"));
        }
        let header = std::str::from_utf8(&record[..tab])
            .map_err(|_| format!("git returned malformed index metadata for {path}"))?;
        let mut fields = header.split_ascii_whitespace();
        let mode = fields.next().unwrap_or_default();
        let oid = fields.next().unwrap_or_default();
        let stage = fields.next().unwrap_or_default();
        if fields.next().is_some() || !valid_oid(oid) || stage != "0" {
            return Err(format!(
                "{path} has an unmerged or malformed index entry; discard is refused"
            ));
        }
        if found.is_some() {
            return Err(format!(
                "{path} has multiple index entries; discard is refused"
            ));
        }
        found = Some(IndexEntry {
            mode: mode.to_string(),
            oid: oid.to_ascii_lowercase(),
        });
    }
    Ok(found)
}

pub(super) fn exact_untracked(dir: &PinnedGitDirectory, path: &str) -> Result<bool, String> {
    let out = git::command::run_raw(
        dir,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            path,
        ],
    );
    if !out.ok() {
        return Err(format!("could not classify {path}: {}", out.err_reason()));
    }
    let rows: Vec<_> = out
        .stdout
        .split(|byte| *byte == 0)
        .filter(|row| !row.is_empty())
        .collect();
    if rows.iter().any(|row| *row != path.as_bytes()) {
        return Err(format!(
            "{path} expanded to another path; only literal exact files may be discarded"
        ));
    }
    Ok(!rows.is_empty())
}

/// `true` means clean against the index, `false` means an unstaged delta exists.
pub(super) fn diff_quiet(dir: &PinnedGitDirectory, path: &str) -> Result<bool, String> {
    let out = git::command::run(
        dir,
        &[
            "--literal-pathspecs",
            "diff",
            "--quiet",
            "--no-ext-diff",
            "--ignore-submodules=none",
            "--",
            path,
        ],
    );
    match out.code {
        0 => Ok(true),
        1 => Ok(false),
        _ => Err(format!(
            "could not compare {path} to the index: {}",
            out.err_reason()
        )),
    }
}

pub(super) fn head_has_path(dir: &PinnedGitDirectory, path: &str) -> Result<bool, String> {
    let out = git::command::run_raw(
        dir,
        &["--literal-pathspecs", "ls-tree", "-z", "HEAD", "--", path],
    );
    match out.code {
        0 => Ok(!out.stdout.is_empty()),
        128 if head_oid(dir)?.is_empty() => Ok(false),
        _ => Err(format!(
            "could not inspect HEAD path {path}: {}",
            out.err_reason()
        )),
    }
}

pub(super) fn discard_confirmation_token(
    dir: &PinnedGitDirectory,
    head: &str,
    paths: &[PathState],
) -> Result<String, String> {
    // The token freezes repository identity plus exact HEAD/index/worktree path state. Recovery
    // mode is deliberately chosen later by the explicit confirmation action and carried as a
    // separate typed command value; it does not change the reviewed filesystem effect.
    let mut bytes = Vec::new();
    field(&mut bytes, b"gitdash-discard-plan-v1");
    field(
        &mut bytes,
        dir.display_path().as_os_str().to_string_lossy().as_bytes(),
    );
    field(&mut bytes, head.as_bytes());
    for path in paths {
        state_fields(&mut bytes, path);
    }
    Ok(format!("discard-v1:{}", hash_bytes(dir, &bytes, false)?))
}

pub(super) fn state_fields(bytes: &mut Vec<u8>, path: &PathState) {
    field(bytes, path.path.as_bytes());
    field(bytes, path.action.code().as_bytes());
    field(bytes, path.pre_kind.code().as_bytes());
    field(bytes, path.pre_mode.as_bytes());
    field(bytes, path.pre_oid.as_bytes());
    field(
        bytes,
        path.pre_permissions
            .map(|mode| format!("{mode:o}"))
            .as_deref()
            .unwrap_or("-")
            .as_bytes(),
    );
    if let Some(index) = &path.index {
        field(bytes, index.mode.as_bytes());
        field(bytes, index.oid.as_bytes());
    } else {
        field(bytes, b"-");
        field(bytes, b"-");
    }
}

pub(super) fn field(bytes: &mut Vec<u8>, value: &[u8]) {
    bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
    bytes.extend_from_slice(value);
}
