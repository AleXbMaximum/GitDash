//! Durable recovery commits, manifests, private refs, and Undo preparation.

use super::contract::{
    DiscardRecoveryDropResult, DiscardRecoveryDropStatus, DiscardRecoveryInventory,
    DiscardRecoverySummary,
};
use super::model::*;
use super::snapshot::*;
use super::worktree::WorktreeRoot;
use crate::domain::repository::Repo;
use crate::git;
use crate::git::command::PinnedGitDirectory;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const RECOVERY_REF_PREFIX: &str = "refs/gitdash/discard/";
const MANIFEST_HEADER: &str = "gitdash-discard-recovery-v3";

struct TempIndex {
    dir: PathBuf,
    path: PathBuf,
}

impl TempIndex {
    fn create() -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..100 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("gitdash-discard-index-{}-{id}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    let path = dir.join("index");
                    return Ok(Self { dir, path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("could not create a temporary index: {error}")),
            }
        }
        Err("could not claim a unique temporary index".into())
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.dir);
    }
}

pub(super) fn create_recovery(
    root: &WorktreeRoot,
    snapshot: &Snapshot,
) -> Result<Recovery, String> {
    let index_tree = object_command(root.git(), &["write-tree"], "could not snapshot the index")?;
    let temp = TempIndex::create()?;
    let read =
        git::command::run_raw_with_index(root.git(), &temp.path, &["read-tree", &index_tree]);
    if !read.ok() {
        return Err(format!(
            "could not initialize the recovery index: {}",
            read.err_reason()
        ));
    }

    let mut index_info = Vec::new();
    let zero = "0".repeat(index_tree.len());
    for path in &snapshot.paths {
        match path.pre_kind {
            PreKind::Missing => {
                index_info.extend_from_slice(format!("0 {zero}\t").as_bytes());
                index_info.extend_from_slice(path.path.as_bytes());
                index_info.push(0);
            }
            PreKind::Regular | PreKind::Symlink => {
                let descriptor = worktree_descriptor(root, &path.path, true)?;
                if descriptor.kind != path.pre_kind
                    || descriptor.mode != path.pre_mode
                    || descriptor.oid != path.pre_oid
                    || descriptor.permissions != path.pre_permissions
                {
                    return Err(format!(
                        "{} changed while its recovery object was written",
                        path.path
                    ));
                }
                index_info.extend_from_slice(
                    format!("{} {}\t", descriptor.mode, descriptor.oid).as_bytes(),
                );
                index_info.extend_from_slice(path.path.as_bytes());
                index_info.push(0);
            }
        }
    }
    let update = git::command::run_raw_with_index_stdin(
        root.git(),
        &temp.path,
        &["update-index", "-z", "--index-info"],
        &index_info,
    );
    if !update.ok() {
        return Err(format!(
            "could not construct the recovery tree: {}",
            update.err_reason()
        ));
    }
    let tree = object_index_command(
        root.git(),
        &temp.path,
        &["write-tree"],
        "could not write the recovery tree",
    )?;

    let created_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64;
    for _ in 0..10 {
        let id = recovery_id();
        let mut recovery = Recovery {
            id: id.clone(),
            oid: String::new(),
            tree: tree.clone(),
            index_tree: index_tree.clone(),
            worktree_id: worktree_identity(root.git())?,
            created_at_ms,
            head: snapshot.head.clone(),
            pre_confirmation_token: snapshot.confirmation_token.clone(),
            paths: snapshot.paths.clone(),
        };
        let message = manifest(&recovery);
        let out = git::command::run_raw_with_stdin(
            root.git(),
            &[
                "-c",
                "user.name=GitDash Recovery",
                "-c",
                "user.email=recovery@gitdash.invalid",
                "commit-tree",
                &tree,
            ],
            message.as_bytes(),
        );
        let commit = oid_from_raw(&out, "could not write the recovery commit")?;
        let reference = recovery_ref(&id)?;
        let zeros = "0".repeat(commit.len());
        let create = git::command::run(root.git(), &["update-ref", &reference, &commit, &zeros]);
        if create.ok() {
            recovery.oid = commit;
            return Ok(recovery);
        }
    }
    Err("could not claim a unique GitDash recovery ref".into())
}

/// Bind the stable per-path state observed after the write attempt into a second immutable commit.
///
/// The first commit/ref already makes every pre-state blob durable before a worktree write.
/// This second commit is a child of it and moves the private ref with an expected-old CAS, so
/// Undo never substitutes Git's semantic "clean" answer for the raw bytes and permissions that
/// were observed after the attempt. Partial writes are represented path by path.
pub(super) fn seal_recovery(root: &WorktreeRoot, recovery: &mut Recovery) -> Result<(), String> {
    capture_post_state(root, recovery)?;
    let message = manifest(recovery);
    let out = git::command::run_raw_with_stdin(
        root.git(),
        &[
            "-c",
            "user.name=GitDash Recovery",
            "-c",
            "user.email=recovery@gitdash.invalid",
            "commit-tree",
            &recovery.tree,
            "-p",
            &recovery.oid,
        ],
        message.as_bytes(),
    );
    let sealed_oid = oid_from_raw(&out, "could not write the sealed recovery commit")?;
    let reference = recovery_ref(&recovery.id)?;
    let update = git::command::run(
        root.git(),
        &["update-ref", &reference, &sealed_oid, &recovery.oid],
    );
    if !update.ok() {
        return Err(format!(
            "could not seal the recovery ref: {}",
            update.err_reason()
        ));
    }
    recovery.oid = sealed_oid;
    Ok(())
}

pub(super) fn capture_post_state(
    root: &WorktreeRoot,
    recovery: &mut Recovery,
) -> Result<(), String> {
    if head_oid(root.git())? != recovery.head {
        return Err("HEAD changed during the discard".into());
    }
    if !git::working_tree::conflicted_paths(root.git(), &[])?.is_empty() {
        return Err("an unmerged entry appeared during the discard".into());
    }
    for path in &mut recovery.paths {
        if index_entry(root.git(), &path.path)? != path.index {
            return Err(format!("the index entry for {} changed", path.path));
        }
        let before_check = worktree_descriptor(root, &path.path, false)?;
        let state = if descriptor_matches_pre(&before_check, path) {
            UndoPathState::Original
        } else {
            match path.action {
                Action::RestoreFromIndex
                    if !exact_untracked(root.git(), &path.path)?
                        && diff_quiet(root.git(), &path.path)? =>
                {
                    UndoPathState::Discarded
                }
                Action::RemoveUntracked if before_check.kind == PreKind::Missing => {
                    UndoPathState::Discarded
                }
                _ => UndoPathState::Diverged,
            }
        };
        let after_check = worktree_descriptor(root, &path.path, false)?;
        if after_check != before_check {
            return Err(format!(
                "{} changed while its exact post-state was being recorded",
                path.path
            ));
        }
        path.post = Some(RecordedPost {
            state,
            descriptor: after_check,
        });
    }
    Ok(())
}

pub(super) fn object_command(
    dir: &PinnedGitDirectory,
    args: &[&str],
    context: &str,
) -> Result<String, String> {
    let out = git::command::run_raw(dir, args);
    oid_from_raw(&out, context)
}

pub(super) fn object_index_command(
    dir: &PinnedGitDirectory,
    index: &Path,
    args: &[&str],
    context: &str,
) -> Result<String, String> {
    let out = git::command::run_raw_with_index(dir, index, args);
    oid_from_raw(&out, context)
}

pub(super) fn recovery_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{now:032x}-{:08x}-{serial:016x}", std::process::id())
}

pub(super) fn recovery_ref(id: &str) -> Result<String, String> {
    if id.is_empty()
        || id.len() > 96
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return Err("Recovery id is malformed".into());
    }
    Ok(format!("{RECOVERY_REF_PREFIX}{}", id.to_ascii_lowercase()))
}

pub(super) fn manifest(recovery: &Recovery) -> String {
    let mut text = format!(
        "{MANIFEST_HEADER}\nid {}\nworktree {}\ncreated-at-ms {}\nhead {}\npre-confirmation {}\nindex-tree {}\n",
        recovery.id,
        hex(recovery.worktree_id.as_bytes()),
        recovery.created_at_ms,
        if recovery.head.is_empty() {
            "-"
        } else {
            &recovery.head
        },
        recovery.pre_confirmation_token,
        recovery.index_tree
    );
    for path in &recovery.paths {
        let (index_mode, index_oid) = path
            .index
            .as_ref()
            .map(|entry| (entry.mode.as_str(), entry.oid.as_str()))
            .unwrap_or(("-", "-"));
        text.push_str(&format!(
            "path {} {} {} {} {} {} {} {}\n",
            hex(path.path.as_bytes()),
            path.action.code(),
            path.pre_kind.code(),
            path.pre_mode,
            path.pre_oid,
            path.pre_permissions
                .map(|mode| format!("{mode:o}"))
                .as_deref()
                .unwrap_or("-"),
            index_mode,
            index_oid
        ));
        if let Some(post) = &path.post {
            text.push_str(&format!(
                "post {} {} {} {} {} {}\n",
                hex(path.path.as_bytes()),
                post.state.code(),
                post.descriptor.kind.code(),
                post.descriptor.mode,
                post.descriptor.oid,
                post.descriptor
                    .permissions
                    .map(|mode| format!("{mode:o}"))
                    .as_deref()
                    .unwrap_or("-")
            ));
        }
    }
    text
}

pub(super) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0xf) as usize] as char);
    }
    out
}

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    if text.len() & 1 != 0 {
        return Err("Recovery path encoding has an odd length".into());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks_exact(2) {
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        };
        let hi = digit(pair[0]).ok_or_else(|| "Recovery path is not hexadecimal".to_string())?;
        let lo = digit(pair[1]).ok_or_else(|| "Recovery path is not hexadecimal".to_string())?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

pub(super) fn prepare_undo(root: &WorktreeRoot, id: &str) -> Result<PreparedUndo, String> {
    let recovery = load_recovery(root.git(), id)?;
    if head_oid(root.git())? != recovery.head {
        return Err("HEAD changed after the discard; nothing was restored".into());
    }
    if !git::working_tree::conflicted_paths(root.git(), &[])?.is_empty() {
        return Err("an unmerged entry appeared after the discard; nothing was restored".into());
    }

    let mut bytes = Vec::new();
    field(&mut bytes, b"gitdash-discard-undo-v1");
    field(&mut bytes, recovery.oid.as_bytes());
    field(&mut bytes, recovery.pre_confirmation_token.as_bytes());
    field(&mut bytes, recovery.head.as_bytes());
    let mut states = Vec::with_capacity(recovery.paths.len());
    for path in &recovery.paths {
        let recorded = path.post.as_ref().ok_or_else(|| {
            format!(
                "Recovery {} has no durable exact post-state for {}; automatic Undo is disabled",
                recovery.id, path.path
            )
        })?;
        if (recorded.state == UndoPathState::Original
            && !descriptor_matches_pre(&recorded.descriptor, path))
            || (path.action == Action::KeepAbsent && recorded.state == UndoPathState::Discarded)
        {
            return Err(format!(
                "Recovery {} has inconsistent post-state metadata for {}",
                recovery.id, path.path
            ));
        }
        if index_entry(root.git(), &path.path)? != path.index {
            return Err(format!(
                "the index entry for {} changed after the discard; nothing was restored",
                path.path
            ));
        }
        let current = worktree_descriptor(root, &path.path, false)?;
        let state = if descriptor_matches_pre(&current, path) {
            UndoPathState::Original
        } else if recorded.state == UndoPathState::Discarded && current == recorded.descriptor {
            UndoPathState::Discarded
        } else if recorded.state == UndoPathState::Diverged && current == recorded.descriptor {
            UndoPathState::Diverged
        } else {
            return Err(format!(
                "{} changed from its durably recorded discard post-state; nothing was restored",
                path.path
            ));
        };
        state_fields(&mut bytes, path);
        field(
            &mut bytes,
            match state {
                UndoPathState::Original => b"original",
                UndoPathState::Discarded => b"discarded",
                UndoPathState::Diverged => b"diverged",
            },
        );
        descriptor_fields(&mut bytes, &current);
        states.push(state);
    }
    let confirmation_token = format!("undo-v1:{}", hash_bytes(root.git(), &bytes, false)?);
    Ok(PreparedUndo {
        recovery,
        confirmation_token,
        states,
    })
}

pub(super) fn descriptor_matches_pre(current: &WorktreeDescriptor, path: &PathState) -> bool {
    current.kind == path.pre_kind
        && current.mode == path.pre_mode
        && current.oid == path.pre_oid
        && current.permissions == path.pre_permissions
}

pub(super) fn descriptor_fields(bytes: &mut Vec<u8>, descriptor: &WorktreeDescriptor) {
    field(bytes, descriptor.kind.code().as_bytes());
    field(bytes, descriptor.mode.as_bytes());
    field(bytes, descriptor.oid.as_bytes());
    field(
        bytes,
        descriptor
            .permissions
            .map(|mode| format!("{mode:o}"))
            .as_deref()
            .unwrap_or("-")
            .as_bytes(),
    );
}

fn load_recovery_unbound(dir: &PinnedGitDirectory, id: &str) -> Result<Recovery, String> {
    let reference = recovery_ref(id)?;
    let resolved = git::command::run(
        dir,
        &[
            "rev-parse",
            "--verify",
            "-q",
            &format!("{reference}^{{commit}}"),
        ],
    );
    if !resolved.ok() || !valid_oid(resolved.text()) {
        return Err(format!("No GitDash discard recovery named {id}"));
    }
    let oid = resolved.text().to_ascii_lowercase();
    let shown = git::command::run(dir, &["show", "-s", "--format=%T%n%B", &oid]);
    if !shown.ok() {
        return Err(format!(
            "Could not read recovery {id}: {}",
            shown.err_reason()
        ));
    }
    let mut lines = shown.stdout.lines();
    let tree = lines.next().unwrap_or_default().trim().to_ascii_lowercase();
    if !valid_oid(&tree) || lines.next() != Some(MANIFEST_HEADER) {
        return Err(format!("Recovery {id} is not a GitDash discard recovery"));
    }

    let mut parsed_id = None;
    let mut worktree_id = None;
    let mut created_at_ms = None;
    let mut head = None;
    let mut pre_confirmation_token = None;
    let mut index_tree = None;
    let mut paths = Vec::new();
    let mut posts = Vec::new();
    for line in lines {
        if let Some(value) = line.strip_prefix("id ") {
            parsed_id = Some(value.to_string());
        } else if let Some(value) = line.strip_prefix("worktree ") {
            worktree_id = Some(
                String::from_utf8(unhex(value)?)
                    .map_err(|_| format!("Recovery {id} has a non-UTF-8 worktree identity"))?,
            );
        } else if let Some(value) = line.strip_prefix("created-at-ms ") {
            created_at_ms = Some(
                value
                    .parse::<u64>()
                    .map_err(|_| format!("Recovery {id} has an invalid creation time"))?,
            );
        } else if let Some(value) = line.strip_prefix("head ") {
            head = Some(if value == "-" {
                String::new()
            } else {
                value.to_string()
            });
        } else if let Some(value) = line.strip_prefix("pre-confirmation ") {
            pre_confirmation_token = Some(value.to_string());
        } else if let Some(value) = line.strip_prefix("index-tree ") {
            index_tree = Some(value.to_ascii_lowercase());
        } else if let Some(value) = line.strip_prefix("path ") {
            let fields: Vec<_> = value.split_ascii_whitespace().collect();
            if fields.len() != 8 {
                return Err(format!("Recovery {id} has malformed path metadata"));
            }
            let path_bytes = unhex(fields[0])?;
            let path = String::from_utf8(path_bytes)
                .map_err(|_| format!("Recovery {id} contains a non-UTF-8 interface path"))?;
            let action = Action::parse(fields[1])
                .ok_or_else(|| format!("Recovery {id} has an unknown action"))?;
            let pre_kind = PreKind::parse(fields[2])
                .ok_or_else(|| format!("Recovery {id} has an unknown file kind"))?;
            let pre_permissions = if fields[5] == "-" {
                None
            } else {
                let mode = u32::from_str_radix(fields[5], 8)
                    .map_err(|_| format!("Recovery {id} has invalid permission metadata"))?;
                if mode > 0o7777 {
                    return Err(format!("Recovery {id} has invalid permission metadata"));
                }
                Some(mode)
            };
            if (pre_kind == PreKind::Regular) != pre_permissions.is_some() && cfg!(unix) {
                return Err(format!(
                    "Recovery {id} has inconsistent permission metadata"
                ));
            }
            let index = if fields[6] == "-" && fields[7] == "-" {
                None
            } else if valid_oid(fields[7]) {
                Some(IndexEntry {
                    mode: fields[6].to_string(),
                    oid: fields[7].to_ascii_lowercase(),
                })
            } else {
                return Err(format!("Recovery {id} has invalid index metadata"));
            };
            paths.push(PathState {
                path,
                action,
                pre_kind,
                pre_mode: fields[3].to_string(),
                pre_oid: fields[4].to_ascii_lowercase(),
                pre_permissions,
                index,
                post: None,
            });
        } else if let Some(value) = line.strip_prefix("post ") {
            let fields: Vec<_> = value.split_ascii_whitespace().collect();
            if fields.len() != 6 {
                return Err(format!("Recovery {id} has malformed post-state metadata"));
            }
            let path = String::from_utf8(unhex(fields[0])?)
                .map_err(|_| format!("Recovery {id} contains a non-UTF-8 interface path"))?;
            let state = UndoPathState::parse(fields[1])
                .ok_or_else(|| format!("Recovery {id} has an unknown post-state"))?;
            let descriptor = WorktreeDescriptor {
                kind: PreKind::parse(fields[2])
                    .ok_or_else(|| format!("Recovery {id} has an unknown post-state kind"))?,
                mode: fields[3].to_string(),
                oid: fields[4].to_ascii_lowercase(),
                permissions: parse_permissions(id, fields[5])?,
            };
            if !valid_descriptor(&descriptor) {
                return Err(format!("Recovery {id} has invalid post-state metadata"));
            }
            posts.push((path, RecordedPost { state, descriptor }));
        }
    }
    if parsed_id.as_deref() != Some(id)
        || worktree_id.is_none()
        || created_at_ms.is_none()
        || head.is_none()
        || pre_confirmation_token
            .as_deref()
            .is_none_or(|confirmation_token| !confirmation_token.starts_with("discard-v1:"))
        || index_tree.as_deref().is_none_or(|tree| !valid_oid(tree))
        || paths.is_empty()
    {
        return Err(format!(
            "Recovery {id} is incomplete or does not own this id"
        ));
    }
    exact_paths(
        &paths
            .iter()
            .map(|path| path.path.clone())
            .collect::<Vec<_>>(),
    )?;
    for (post_path, post) in posts {
        let path = paths
            .iter_mut()
            .find(|path| path.path == post_path)
            .ok_or_else(|| format!("Recovery {id} records a post-state for an unknown path"))?;
        if path.post.replace(post).is_some() {
            return Err(format!(
                "Recovery {id} records more than one post-state for {post_path}"
            ));
        }
    }
    let recovery = Recovery {
        id: id.to_string(),
        oid,
        tree,
        index_tree: index_tree.unwrap(),
        worktree_id: worktree_id.unwrap(),
        created_at_ms: created_at_ms.unwrap(),
        head: head.unwrap(),
        pre_confirmation_token: pre_confirmation_token.unwrap(),
        paths,
    };
    verify_recovery_tree(dir, &recovery)?;
    Ok(recovery)
}

pub(super) fn load_recovery(dir: &PinnedGitDirectory, id: &str) -> Result<Recovery, String> {
    let recovery = load_recovery_unbound(dir, id)?;
    if recovery.worktree_id != worktree_identity(dir)? {
        return Err(format!(
            "Recovery {id} belongs to another linked worktree; nothing was touched"
        ));
    }
    Ok(recovery)
}

pub(super) fn parse_permissions(id: &str, value: &str) -> Result<Option<u32>, String> {
    if value == "-" {
        return Ok(None);
    }
    let mode = u32::from_str_radix(value, 8)
        .map_err(|_| format!("Recovery {id} has invalid permission metadata"))?;
    if mode > 0o7777 {
        return Err(format!("Recovery {id} has invalid permission metadata"));
    }
    Ok(Some(mode))
}

pub(super) fn valid_descriptor(descriptor: &WorktreeDescriptor) -> bool {
    match descriptor.kind {
        PreKind::Missing => {
            descriptor.mode == "-" && descriptor.oid == "-" && descriptor.permissions.is_none()
        }
        PreKind::Regular => {
            matches!(descriptor.mode.as_str(), "100644" | "100755")
                && valid_oid(&descriptor.oid)
                && (descriptor.permissions.is_some() || !cfg!(unix))
        }
        PreKind::Symlink => {
            descriptor.mode == "120000"
                && valid_oid(&descriptor.oid)
                && descriptor.permissions.is_none()
        }
    }
}

pub(super) fn worktree_identity(dir: &PinnedGitDirectory) -> Result<String, String> {
    let out = git::command::run(dir, &["rev-parse", "--absolute-git-dir"]);
    if !out.ok() || out.text().is_empty() {
        return Err(format!(
            "could not identify this worktree's Git directory: {}",
            out.err_reason()
        ));
    }
    let path = PathBuf::from(out.text());
    if !path.is_absolute() {
        return Err("Git returned a non-absolute worktree identity".into());
    }
    Ok(path
        .canonicalize()
        .map(crate::support::path::simplify)
        .unwrap_or(path)
        .display()
        .to_string())
}

pub(super) fn verify_recovery_tree(
    dir: &PinnedGitDirectory,
    recovery: &Recovery,
) -> Result<(), String> {
    for path in &recovery.paths {
        let out = git::command::run_raw(
            dir,
            &[
                "--literal-pathspecs",
                "ls-tree",
                "-z",
                &recovery.tree,
                "--",
                &path.path,
            ],
        );
        if !out.ok() {
            return Err(format!("Could not verify recovery path {}", path.path));
        }
        let row = out
            .stdout
            .split(|byte| *byte == 0)
            .find(|row| !row.is_empty());
        match path.pre_kind {
            PreKind::Missing if row.is_none() => {}
            PreKind::Missing => {
                return Err(format!("Recovery tree unexpectedly contains {}", path.path))
            }
            PreKind::Regular | PreKind::Symlink => {
                let row = row.ok_or_else(|| format!("Recovery tree lost {}", path.path))?;
                let tab = row.iter().position(|byte| *byte == b'\t').ok_or_else(|| {
                    format!("Recovery tree metadata for {} is malformed", path.path)
                })?;
                if &row[tab + 1..] != path.path.as_bytes() {
                    return Err(format!("Recovery tree widened {}", path.path));
                }
                let header = std::str::from_utf8(&row[..tab]).map_err(|_| {
                    format!("Recovery tree metadata for {} is malformed", path.path)
                })?;
                let mut fields = header.split_ascii_whitespace();
                let mode = fields.next().unwrap_or_default();
                let kind = fields.next().unwrap_or_default();
                let oid = fields.next().unwrap_or_default();
                if mode != path.pre_mode || kind != "blob" || oid != path.pre_oid {
                    return Err(format!(
                        "Recovery tree content for {} does not match its manifest",
                        path.path
                    ));
                }
            }
        }
    }
    Ok(())
}

pub fn inventory(repo: &Repo) -> Result<DiscardRecoveryInventory, String> {
    let root = WorktreeRoot::open(Path::new(&repo.path))?;
    let current_worktree = worktree_identity(root.git())?;
    let listed = git::command::run(
        root.git(),
        &["for-each-ref", "--format=%(refname)", RECOVERY_REF_PREFIX],
    );
    if !listed.ok() {
        return Err(format!(
            "Could not list GitDash discard recoveries: {}",
            listed.err_reason()
        ));
    }
    let mut recoveries = Vec::new();
    for reference in listed.lines().filter(|line| !line.is_empty()) {
        let id = reference.strip_prefix(RECOVERY_REF_PREFIX).ok_or_else(|| {
            "Git returned a discard recovery outside its private namespace".to_string()
        })?;
        let recovery = load_recovery_unbound(root.git(), id)?;
        if recovery.worktree_id != current_worktree {
            continue;
        }
        recoveries.push(DiscardRecoverySummary {
            recovery_id: recovery.id,
            expected_recovery_oid: recovery.oid,
            created_at_ms: recovery.created_at_ms,
            head_oid: if recovery.head.is_empty() {
                None
            } else {
                Some(recovery.head)
            },
            sealed: recovery.paths.iter().all(|path| path.post.is_some()),
            paths: recovery.paths.into_iter().map(|path| path.path).collect(),
        });
    }
    recoveries.sort_by(|left, right| {
        right
            .created_at_ms
            .cmp(&left.created_at_ms)
            .then_with(|| right.recovery_id.cmp(&left.recovery_id))
    });
    Ok(DiscardRecoveryInventory {
        repo: repo.path.clone(),
        recoveries,
    })
}

pub fn drop_recovery(
    repo: &Repo,
    recovery_id: &str,
    expected_recovery_oid: &str,
    apply: bool,
) -> DiscardRecoveryDropResult {
    drop_recovery_after_check(repo, recovery_id, expected_recovery_oid, apply, || {})
}

fn drop_recovery_after_check<F>(
    repo: &Repo,
    recovery_id: &str,
    expected_recovery_oid: &str,
    apply: bool,
    before_delete: F,
) -> DiscardRecoveryDropResult
where
    F: FnOnce(),
{
    let refused = |message: String| DiscardRecoveryDropResult {
        repo: repo.path.clone(),
        recovery_id: recovery_id.to_string(),
        expected_recovery_oid: expected_recovery_oid.to_string(),
        status: DiscardRecoveryDropStatus::Refused,
        message,
    };
    if !valid_oid(expected_recovery_oid) {
        return refused("Expected recovery OID is malformed; nothing was dropped".to_string());
    }
    let root = match WorktreeRoot::open(Path::new(&repo.path)) {
        Ok(root) => root,
        Err(reason) => return refused(reason),
    };
    let recovery = match load_recovery(root.git(), recovery_id) {
        Ok(recovery) => recovery,
        Err(reason) => return refused(reason),
    };
    if recovery.oid != expected_recovery_oid {
        return refused(format!(
            "Recovery {recovery_id} changed after confirmation; nothing was dropped"
        ));
    }
    if !apply {
        return DiscardRecoveryDropResult {
            repo: repo.path.clone(),
            recovery_id: recovery_id.to_string(),
            expected_recovery_oid: expected_recovery_oid.to_string(),
            status: DiscardRecoveryDropStatus::Ready,
            message: format!("Ready to drop discard recovery {recovery_id}"),
        };
    }
    let reference = match recovery_ref(recovery_id) {
        Ok(reference) => reference,
        Err(reason) => return refused(reason),
    };
    before_delete();
    let deleted = git::command::run(
        root.git(),
        &[
            "update-ref",
            "-d",
            reference.as_str(),
            expected_recovery_oid,
        ],
    );
    if !deleted.ok() {
        return refused(format!(
            "Recovery {recovery_id} changed while it was being dropped; nothing else was touched"
        ));
    }
    if git::rev::exists(root.git(), &reference) {
        return refused(format!(
            "Dropped the reviewed recovery, but another writer recreated {recovery_id}; the new ref was preserved"
        ));
    }
    DiscardRecoveryDropResult {
        repo: repo.path.clone(),
        recovery_id: recovery_id.to_string(),
        expected_recovery_oid: expected_recovery_oid.to_string(),
        status: DiscardRecoveryDropStatus::Dropped,
        message: format!("Dropped discard recovery {recovery_id}"),
    }
}

#[cfg(test)]
pub(super) fn drop_recovery_with_test_hook<F>(
    repo: &Repo,
    recovery_id: &str,
    expected_recovery_oid: &str,
    before_delete: F,
) -> DiscardRecoveryDropResult
where
    F: FnOnce(),
{
    drop_recovery_after_check(
        repo,
        recovery_id,
        expected_recovery_oid,
        true,
        before_delete,
    )
}

pub(super) fn delete_recovery(dir: &PinnedGitDirectory, recovery: &Recovery) -> Result<(), String> {
    let reference = recovery_ref(&recovery.id)?;
    let out = git::command::run(dir, &["update-ref", "-d", &reference, &recovery.oid]);
    if out.ok() {
        Ok(())
    } else {
        Err(out.err_reason())
    }
}
