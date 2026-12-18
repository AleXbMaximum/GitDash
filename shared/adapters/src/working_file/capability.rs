//! Handle-rooted filesystem capability for one repository working-tree file.

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, Metadata, OpenOptions};
use gitdash_client::ports::working_file::MAX_WORKING_FILE_BYTES;
use std::ffi::{OsStr, OsString};
#[cfg(unix)]
use std::io;
use std::io::Read;
use std::path::{Component, Path};
#[cfg(unix)]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
static NEXT_TEMPORARY_NAME_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct RepositoryFileCapability {
    parent: Dir,
    file_name: OsString,
}

impl RepositoryFileCapability {
    pub(super) fn open(repository_root: &str, relative_path: &str) -> Result<Self, String> {
        let repository = open_repository(repository_root)?;
        let (ancestors, file_name) = parse_working_file_path(relative_path)?;
        let mut parent = repository;
        for ancestor in ancestors {
            parent = parent.open_dir_nofollow(&ancestor).map_err(|error| {
                format!(
                    "Couldn't open working-file ancestor '{}' without following links: {error}",
                    ancestor.to_string_lossy()
                )
            })?;
            validate_open_directory(&parent, "working-file ancestor")?;
        }

        Ok(Self { parent, file_name })
    }

    pub(super) fn read(&self, display_path: &str) -> Result<(Vec<u8>, Metadata), String> {
        let mut file = open_regular_file(&self.parent, &self.file_name, display_path)?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("Couldn't inspect working file '{display_path}': {error}"))?;
        reject_open_file_reparse_point(&metadata, display_path)?;
        if !metadata.is_file() {
            return Err("The working-file path is not a regular file".to_owned());
        }
        if metadata.len() > MAX_WORKING_FILE_BYTES as u64 {
            return Err(format!(
                "The working file exceeds the {MAX_WORKING_FILE_BYTES}-byte limit"
            ));
        }

        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        (&mut file)
            .take((MAX_WORKING_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Couldn't read working file '{display_path}': {error}"))?;
        validate_file_bytes(&bytes)?;
        Ok((bytes, metadata))
    }

    #[cfg(unix)]
    pub(super) fn prepare_replacement(
        &self,
        permissions: cap_std::fs::Permissions,
        content: &[u8],
    ) -> Result<PreparedReplacement, String> {
        PreparedReplacement::create(&self.parent, permissions, content)
    }

    #[cfg(unix)]
    pub(super) fn commit_replacement(
        &self,
        replacement: &mut PreparedReplacement,
    ) -> io::Result<()> {
        replacement.ensure_name_matches_open_file()?;
        replacement
            .parent
            .rename(&replacement.file_name, &self.parent, &self.file_name)?;
        replacement.remove_on_drop = false;
        Ok(())
    }

    #[cfg(unix)]
    pub(super) fn sync_parent(&self) -> io::Result<()> {
        self.parent.try_clone()?.into_std_file().sync_all()
    }
}

fn open_repository(repository_root: &str) -> Result<Dir, String> {
    let root = Path::new(repository_root);
    validate_repository_root_path(root)?;

    let repository = match (root.parent(), root.file_name()) {
        (Some(parent_path), Some(root_name)) => {
            let parent =
                Dir::open_ambient_dir(parent_path, ambient_authority()).map_err(|error| {
                    format!("Couldn't open the repository-root parent directory: {error}")
                })?;
            parent.open_dir_nofollow(root_name).map_err(|error| {
                format!("Couldn't open the repository root without following links: {error}")
            })?
        }
        _ => Dir::open_ambient_dir(root, ambient_authority())
            .map_err(|error| format!("Couldn't open the repository root: {error}"))?,
    };
    validate_open_directory(&repository, "repository root")?;
    validate_git_worktree_marker(&repository)?;
    Ok(repository)
}

fn validate_repository_root_path(root: &Path) -> Result<(), String> {
    if !root.is_absolute() {
        return Err("The repository root must be an absolute path".to_owned());
    }
    if root
        .components()
        .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err("The repository root must not contain '.' or '..'".to_owned());
    }
    Ok(())
}

fn validate_git_worktree_marker(repository: &Dir) -> Result<(), String> {
    if let Ok(marker) = repository.open_dir_nofollow(".git") {
        validate_open_directory(&marker, "repository '.git' marker")?;
        return Ok(());
    }

    let mut marker =
        open_regular_file(repository, OsStr::new(".git"), ".git").map_err(|error| {
            format!("The repository root is not a Git working-tree top-level: {error}")
        })?;
    let metadata = marker
        .metadata()
        .map_err(|error| format!("Couldn't inspect the open repository '.git' marker: {error}"))?;
    reject_open_file_reparse_point(&metadata, ".git")?;
    if !metadata.is_file() {
        return Err("The repository '.git' marker is neither a directory nor a file".to_owned());
    }
    validate_gitdir_marker_file(&mut marker, metadata.len())
}

fn validate_gitdir_marker_file(marker: &mut File, byte_len: u64) -> Result<(), String> {
    const MAX_GITDIR_MARKER_BYTES: u64 = 16 * 1024;
    if byte_len == 0 || byte_len > MAX_GITDIR_MARKER_BYTES {
        return Err("The repository '.git' file is not a valid gitdir marker".to_owned());
    }

    let mut bytes = Vec::with_capacity(byte_len as usize);
    marker
        .take(MAX_GITDIR_MARKER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Couldn't read the repository '.git' marker: {error}"))?;
    if bytes.len() as u64 > MAX_GITDIR_MARKER_BYTES || bytes.contains(&0) {
        return Err("The repository '.git' file is not a valid gitdir marker".to_owned());
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "The repository '.git' file is not valid UTF-8".to_owned())?;
    let line = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text);
    let gitdir = line
        .strip_prefix("gitdir: ")
        .ok_or_else(|| "The repository '.git' file is not a valid gitdir marker".to_owned())?;
    if gitdir.trim().is_empty() || gitdir.contains(['\r', '\n']) {
        return Err("The repository '.git' file is not a valid gitdir marker".to_owned());
    }
    Ok(())
}

fn parse_working_file_path(relative_path: &str) -> Result<(Vec<OsString>, OsString), String> {
    let relative = Path::new(relative_path);
    if relative.as_os_str().is_empty() {
        return Err("The repository-relative path must not be empty".to_owned());
    }
    if relative.is_absolute() {
        return Err("The working-file path must be repository-relative".to_owned());
    }

    let mut names = Vec::new();
    for component in relative.components() {
        let name = match component {
            Component::Normal(name) => name,
            Component::ParentDir => {
                return Err("The working-file path must not contain '..'".to_owned())
            }
            Component::CurDir => {
                return Err("The working-file path must not contain '.'".to_owned())
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("The working-file path must be repository-relative".to_owned())
            }
        };
        validate_component(name)?;
        names.push(name.to_os_string());
    }

    let file_name = names
        .pop()
        .ok_or_else(|| "The repository-relative path must name a file".to_owned())?;
    Ok((names, file_name))
}

fn validate_component(component: &OsStr) -> Result<(), String> {
    let name = component.to_string_lossy();
    let protected_name = if cfg!(windows) {
        name.trim_end_matches([' ', '.'])
    } else {
        name.as_ref()
    };
    if protected_name.eq_ignore_ascii_case(".git") {
        return Err("Working-file paths must not enter '.git'".to_owned());
    }
    #[cfg(windows)]
    if name.contains(':') {
        return Err("Working-file paths must not use Windows alternate data streams".to_owned());
    }
    Ok(())
}

fn open_regular_file(parent: &Dir, file_name: &OsStr, display_path: &str) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    parent.open_with(file_name, &options).map_err(|error| {
        format!("Couldn't open working file '{display_path}' without following links: {error}")
    })
}

fn validate_file_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_WORKING_FILE_BYTES {
        return Err(format!(
            "The working file exceeds the {MAX_WORKING_FILE_BYTES}-byte limit"
        ));
    }
    if bytes.contains(&0) {
        return Err("The working file is binary and cannot be edited as text".to_owned());
    }
    std::str::from_utf8(bytes)
        .map(|_| ())
        .map_err(|_| "The working file is not valid UTF-8".to_owned())
}

fn validate_open_directory(directory: &Dir, label: &str) -> Result<(), String> {
    let metadata = directory
        .dir_metadata()
        .map_err(|error| format!("Couldn't inspect the open {label}: {error}"))?;
    ensure_not_reparse_point(&metadata, label)?;
    if metadata.is_dir() {
        Ok(())
    } else {
        Err(format!("The {label} is not a directory"))
    }
}

fn reject_open_file_reparse_point(metadata: &Metadata, display_path: &str) -> Result<(), String> {
    ensure_not_reparse_point(metadata, &format!("working file '{display_path}'"))
}

#[cfg(windows)]
fn ensure_not_reparse_point(metadata: &Metadata, label: &str) -> Result<(), String> {
    use cap_std::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        Err(format!("The {label} must not be a Windows reparse point"))
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn ensure_not_reparse_point(metadata: &Metadata, label: &str) -> Result<(), String> {
    if metadata.is_symlink() {
        Err(format!("The {label} must not be a symbolic link"))
    } else {
        Ok(())
    }
}

#[cfg(unix)]
pub(super) struct PreparedReplacement {
    parent: Dir,
    file_name: OsString,
    file: File,
    remove_on_drop: bool,
}

#[cfg(unix)]
impl PreparedReplacement {
    fn create(
        parent: &Dir,
        permissions: cap_std::fs::Permissions,
        content: &[u8],
    ) -> Result<Self, String> {
        use std::io::Write;

        let mut replacement = Self::claim(parent)?;
        replacement
            .file
            .set_permissions(permissions)
            .map_err(|error| format!("Couldn't preserve the working file's mode bits: {error}"))?;
        replacement
            .file
            .write_all(content)
            .and_then(|_| replacement.file.flush())
            .and_then(|_| replacement.file.sync_all())
            .map_err(|error| format!("Couldn't write the temporary working file: {error}"))?;
        Ok(replacement)
    }

    fn claim(parent: &Dir) -> Result<Self, String> {
        use cap_std::fs::OpenOptionsExt;

        let parent = parent
            .try_clone()
            .map_err(|error| format!("Couldn't retain the working-file parent handle: {error}"))?;
        for _ in 0..32 {
            let sequence = NEXT_TEMPORARY_NAME_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let file_name = OsString::from(format!(
                ".gitdash-working-file-{}-{sequence}.tmp",
                std::process::id()
            ));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true).mode(0o600);
            match parent.open_with(&file_name, &options) {
                Ok(file) => {
                    return Ok(Self {
                        parent,
                        file_name,
                        file,
                        remove_on_drop: true,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!(
                        "Couldn't create a temporary working file beside the original: {error}"
                    ))
                }
            }
        }
        Err("Couldn't allocate a unique temporary working file".to_owned())
    }

    fn ensure_name_matches_open_file(&self) -> io::Result<()> {
        use cap_std::fs::MetadataExt;

        let open_metadata = self.file.metadata()?;
        let named_metadata = self.parent.symlink_metadata(&self.file_name)?;
        if named_metadata.is_symlink()
            || open_metadata.dev() != named_metadata.dev()
            || open_metadata.ino() != named_metadata.ino()
        {
            return Err(io::Error::other(
                "the temporary working-file directory entry changed before replacement",
            ));
        }
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for PreparedReplacement {
    fn drop(&mut self) {
        if self.remove_on_drop {
            let _ = self.parent.remove_file(&self.file_name);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn failed_preparation_removes_the_partial_temporary_entry() {
        let sequence = NEXT_TEMPORARY_NAME_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "gitdash-working-file-prepare-test-{}-{sequence}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        let parent = Dir::open_ambient_dir(&root, ambient_authority()).unwrap();

        let error = (|| -> Result<(), String> {
            let mut replacement = PreparedReplacement::claim(&parent)?;
            replacement.file.write_all(b"partial user content").unwrap();
            Err("injected preparation failure".to_owned())
        })()
        .unwrap_err();

        assert_eq!(error, "injected preparation failure");
        assert!(std::fs::read_dir(&root).unwrap().next().is_none());
        drop(parent);
        std::fs::remove_dir(root).unwrap();
    }
}
