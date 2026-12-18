//! Repository-root capability and handle-relative work-tree entry access.

use crate::git::command::PinnedGitDirectory;
use std::fs::{File, Metadata};
use std::path::Path;

pub(super) struct WorktreeRoot {
    git_directory: PinnedGitDirectory,
}

#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
pub(super) enum OpenedEntry {
    Missing,
    Regular { file: File, metadata: Metadata },
    Symlink(Vec<u8>),
}

pub(super) struct StagedEntry {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    parent: File,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    temporary_name: std::ffi::CString,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    destination_name: std::ffi::CString,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    created_directories: CreatedDirectories,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    identity: StagedIdentity,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    remove_on_drop: bool,
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
impl StagedEntry {
    pub(super) fn temporary_name(&self) -> &std::ffi::CStr {
        &self.temporary_name
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
enum StagedIdentity {
    Regular {
        file: File,
        sealed_metadata: Option<Metadata>,
    },
    Symlink(Vec<u8>),
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
struct CreatedDirectories {
    entries: Vec<(File, std::ffi::CString)>,
    remove_on_drop: bool,
}

impl WorktreeRoot {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        supported::open_root(path)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub(super) fn open(_path: &Path) -> Result<Self, String> {
        Err(
            "Working-tree discard is unavailable on this platform because GitDash cannot guarantee handle-relative, no-follow work-tree mutations"
                .into(),
        )
    }

    pub(super) fn git(&self) -> &PinnedGitDirectory {
        &self.git_directory
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod supported {
    use super::{CreatedDirectories, OpenedEntry, StagedEntry, StagedIdentity, WorktreeRoot};
    use crate::git::command::PinnedGitDirectory;
    use std::ffi::{CStr, CString, OsStr};
    use std::fs::{File, Metadata, OpenOptions};
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::raw::{c_char, c_int, c_uint};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Component, Path};
    use std::sync::atomic::{AtomicU64, Ordering};

    const O_RDONLY: c_int = 0;
    const O_WRONLY: c_int = 1;
    #[cfg(target_os = "macos")]
    const O_NONBLOCK: c_int = 0x0000_0004;
    #[cfg(target_os = "macos")]
    const O_NOFOLLOW: c_int = 0x0000_0100;
    #[cfg(target_os = "macos")]
    const O_CREAT: c_int = 0x0000_0200;
    #[cfg(target_os = "macos")]
    const O_EXCL: c_int = 0x0000_0800;
    #[cfg(target_os = "macos")]
    const O_DIRECTORY: c_int = 0x0010_0000;
    #[cfg(target_os = "macos")]
    const O_CLOEXEC: c_int = 0x0100_0000;
    #[cfg(target_os = "macos")]
    const ELOOP: i32 = 62;
    #[cfg(target_os = "macos")]
    const AT_REMOVEDIR: c_int = 0x0080;

    #[cfg(target_os = "linux")]
    const O_NONBLOCK: c_int = 0x0000_0800;
    #[cfg(target_os = "linux")]
    const O_NOFOLLOW: c_int = 0x0002_0000;
    #[cfg(target_os = "linux")]
    const O_CREAT: c_int = 0x0000_0040;
    #[cfg(target_os = "linux")]
    const O_EXCL: c_int = 0x0000_0080;
    #[cfg(target_os = "linux")]
    const O_DIRECTORY: c_int = 0x0001_0000;
    #[cfg(target_os = "linux")]
    const O_CLOEXEC: c_int = 0x0008_0000;
    #[cfg(target_os = "linux")]
    const ELOOP: i32 = 40;
    #[cfg(target_os = "linux")]
    const AT_REMOVEDIR: c_int = 0x0200;

    unsafe extern "C" {
        fn mkdirat(directory_fd: c_int, path: *const c_char, mode: c_uint) -> c_int;
        fn openat(directory_fd: c_int, path: *const c_char, flags: c_int, mode: c_uint) -> c_int;
        fn readlinkat(
            directory_fd: c_int,
            path: *const c_char,
            buffer: *mut c_char,
            size: usize,
        ) -> isize;
        fn renameat(
            old_directory_fd: c_int,
            old_path: *const c_char,
            new_directory_fd: c_int,
            new_path: *const c_char,
        ) -> c_int;
        fn symlinkat(target: *const c_char, directory_fd: c_int, path: *const c_char) -> c_int;
        fn unlinkat(directory_fd: c_int, path: *const c_char, flags: c_int) -> c_int;
    }

    enum ParentResolution {
        Missing,
        Ready {
            parent: File,
            name: CString,
            created_directories: CreatedDirectories,
        },
    }

    pub(super) fn open_root(path: &Path) -> Result<WorktreeRoot, String> {
        let final_name = path.file_name().ok_or_else(|| {
            format!(
                "repository root {} has no final directory name",
                path.display()
            )
        })?;
        let parent_path = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let parent = OpenOptions::new()
            .read(true)
            .custom_flags(O_DIRECTORY | O_CLOEXEC | O_NONBLOCK)
            .open(parent_path)
            .map_err(|error| {
                format!(
                    "could not open the repository root parent {} as a directory: {error}",
                    parent_path.display()
                )
            })?;
        let final_name = c_string(final_name)?;
        let directory = open_at(
            &parent,
            &final_name,
            O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK,
            0,
        )
        .map_err(|error| {
            format!(
                "could not open repository root {} without following its final entry: {error}",
                path.display()
            )
        })?;
        Ok(WorktreeRoot {
            git_directory: PinnedGitDirectory::from_open_directory(path, directory),
        })
    }

    impl WorktreeRoot {
        pub(in crate::features::changes::discard) fn read_entry(
            &self,
            path: &str,
        ) -> Result<OpenedEntry, String> {
            let ParentResolution::Ready { parent, name, .. } = self.resolve_parent(path, false)?
            else {
                return Ok(OpenedEntry::Missing);
            };
            read_entry_at(&parent, &name, path)
        }

        pub(in crate::features::changes::discard) fn regular_file_is_unchanged(
            &self,
            path: &str,
            expected: &Metadata,
            opened: &File,
        ) -> Result<bool, String> {
            if !same_regular_file(
                expected,
                &opened
                    .metadata()
                    .map_err(|error| format!("could not re-inspect {path}: {error}"))?,
            ) {
                return Ok(false);
            }
            let OpenedEntry::Regular {
                metadata: current, ..
            } = self.read_entry(path)?
            else {
                return Ok(false);
            };
            Ok(same_regular_file(expected, &current))
        }

        pub(in crate::features::changes::discard) fn create_staged_file(
            &self,
            path: &str,
        ) -> Result<(StagedEntry, File), String> {
            let ParentResolution::Ready {
                parent,
                name: destination_name,
                created_directories,
            } = self.resolve_parent(path, true)?
            else {
                return Err(format!("could not create the parent directory for {path}"));
            };
            for _ in 0..32 {
                let temporary_name = temporary_name()?;
                match open_at(
                    &parent,
                    &temporary_name,
                    O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC,
                    0o600,
                ) {
                    Ok(file) => {
                        let writer = file.try_clone();
                        let staged = StagedEntry {
                            parent,
                            temporary_name,
                            destination_name,
                            created_directories,
                            identity: StagedIdentity::Regular {
                                file,
                                sealed_metadata: None,
                            },
                            remove_on_drop: true,
                        };
                        let writer = writer.map_err(|error| {
                            format!("could not retain a staged-file writer for {path}: {error}")
                        })?;
                        return Ok((staged, writer));
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => {
                        return Err(format!(
                            "could not create a handle-relative temporary replacement file for {path}: {error}"
                        ))
                    }
                }
            }
            Err(format!(
                "could not claim a unique handle-relative temporary replacement file for {path}"
            ))
        }

        pub(in crate::features::changes::discard) fn create_staged_symlink(
            &self,
            path: &str,
            target: &[u8],
        ) -> Result<StagedEntry, String> {
            let target = CString::new(target)
                .map_err(|_| format!("discard link target for {path} contains a NUL byte"))?;
            let ParentResolution::Ready {
                parent,
                name: destination_name,
                created_directories,
            } = self.resolve_parent(path, true)?
            else {
                return Err(format!("could not create the parent directory for {path}"));
            };
            for _ in 0..32 {
                let temporary_name = temporary_name()?;
                let created = unsafe {
                    symlinkat(target.as_ptr(), parent.as_raw_fd(), temporary_name.as_ptr())
                };
                if created == 0 {
                    return Ok(StagedEntry {
                        parent,
                        temporary_name,
                        destination_name,
                        created_directories,
                        identity: StagedIdentity::Symlink(target.as_bytes().to_vec()),
                        remove_on_drop: true,
                    });
                }
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(format!(
                        "could not create a handle-relative temporary replacement symlink for {path}: {error}"
                    ));
                }
            }
            Err(format!(
                "could not claim a unique handle-relative temporary replacement symlink for {path}"
            ))
        }

        pub(in crate::features::changes::discard) fn replace_with_staged(
            &self,
            mut staged: StagedEntry,
            path: &str,
        ) -> Result<(), String> {
            if !staged_identity_matches(&staged)? {
                return Err(format!(
                    "the staged entry for {path} was substituted before the final rename"
                ));
            }
            let renamed = unsafe {
                renameat(
                    staged.parent.as_raw_fd(),
                    staged.temporary_name.as_ptr(),
                    staged.parent.as_raw_fd(),
                    staged.destination_name.as_ptr(),
                )
            };
            if renamed != 0 {
                return Err(format!(
                    "could not replace {path} through its opened parent directory: {}",
                    io::Error::last_os_error()
                ));
            }
            staged.remove_on_drop = false;
            staged.created_directories.remove_on_drop = false;
            staged.parent.sync_all().map_err(|error| {
                format!("replaced {path}, but could not make its parent directory durable: {error}")
            })
        }

        pub(in crate::features::changes::discard) fn seal_staged_file(
            &self,
            staged: &mut StagedEntry,
            writer: &File,
            path: &str,
        ) -> Result<(), String> {
            let StagedIdentity::Regular {
                file,
                sealed_metadata,
            } = &mut staged.identity
            else {
                return Err(format!("the staged entry for {path} is not a regular file"));
            };
            let held = file.metadata().map_err(|error| {
                format!("could not inspect the staged file for {path}: {error}")
            })?;
            let written = writer.metadata().map_err(|error| {
                format!("could not inspect the staged writer for {path}: {error}")
            })?;
            if held.dev() != written.dev() || held.ino() != written.ino() {
                return Err(format!("the staged writer identity changed for {path}"));
            }
            *sealed_metadata = Some(written);
            Ok(())
        }

        pub(in crate::features::changes::discard) fn remove_entry(
            &self,
            path: &str,
        ) -> Result<(), String> {
            self.remove_entry_after_check(path, || {})
        }

        #[cfg(test)]
        pub(in crate::features::changes::discard) fn remove_entry_with_test_hook<F>(
            &self,
            path: &str,
            after_parent_check: F,
        ) -> Result<(), String>
        where
            F: FnOnce(),
        {
            self.remove_entry_after_check(path, after_parent_check)
        }

        fn remove_entry_after_check<F>(
            &self,
            path: &str,
            after_parent_check: F,
        ) -> Result<(), String>
        where
            F: FnOnce(),
        {
            let ParentResolution::Ready { parent, name, .. } = self.resolve_parent(path, false)?
            else {
                return Ok(());
            };
            match read_entry_at(&parent, &name, path)? {
                OpenedEntry::Missing => return Ok(()),
                OpenedEntry::Regular { .. } | OpenedEntry::Symlink(_) => {}
            }
            after_parent_check();
            if unsafe { unlinkat(parent.as_raw_fd(), name.as_ptr(), 0) } == 0 {
                parent.sync_all().map_err(|error| {
                    format!(
                        "removed {path}, but could not make its parent directory durable: {error}"
                    )
                })
            } else {
                Err(format!(
                    "could not remove {path} through its opened parent directory: {}",
                    io::Error::last_os_error()
                ))
            }
        }

        fn resolve_parent(&self, path: &str, create: bool) -> Result<ParentResolution, String> {
            let components: Vec<_> = Path::new(path).components().collect();
            let Some((final_component, parents)) = components.split_last() else {
                return Err("discard path is empty".into());
            };
            let Component::Normal(final_name) = final_component else {
                return Err(format!("{path:?} is not a literal relative path"));
            };
            let mut current = self
                .git_directory
                .directory()
                .try_clone()
                .map_err(|error| format!("could not duplicate the repository root: {error}"))?;
            let mut created_directories = CreatedDirectories {
                entries: Vec::new(),
                remove_on_drop: true,
            };
            for component in parents {
                let Component::Normal(name) = component else {
                    return Err(format!("{path:?} is not a literal relative path"));
                };
                let name = c_string(name)?;
                loop {
                    match open_at(
                        &current,
                        &name,
                        O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK,
                        0,
                    ) {
                        Ok(next) => {
                            current = next;
                            break;
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound && !create => {
                            return Ok(ParentResolution::Missing)
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound && create => {
                            let cleanup_parent = current.try_clone().map_err(|error| {
                                format!("could not retain a created parent for {path}: {error}")
                            })?;
                            if unsafe { mkdirat(current.as_raw_fd(), name.as_ptr(), 0o777) } == 0 {
                                created_directories
                                    .entries
                                    .push((cleanup_parent, name.clone()));
                                continue;
                            }
                            drop(cleanup_parent);
                            let mkdir_error = io::Error::last_os_error();
                            if mkdir_error.kind() == io::ErrorKind::AlreadyExists {
                                continue;
                            }
                            return Err(format!(
                                "could not create a work-tree parent for {path}: {mkdir_error}"
                            ));
                        }
                        Err(error) => {
                            return Err(format!(
                                "{path} does not resolve through ordinary directories beneath the opened repository root: {error}"
                            ))
                        }
                    }
                }
            }
            Ok(ParentResolution::Ready {
                parent: current,
                name: c_string(final_name)?,
                created_directories,
            })
        }
    }

    impl Drop for StagedEntry {
        fn drop(&mut self) {
            if self.remove_on_drop && staged_name_has_same_identity(self) == Ok(true) {
                unsafe {
                    unlinkat(self.parent.as_raw_fd(), self.temporary_name.as_ptr(), 0);
                }
            }
        }
    }

    impl Drop for CreatedDirectories {
        fn drop(&mut self) {
            if self.remove_on_drop {
                for (parent, name) in self.entries.iter().rev() {
                    unsafe {
                        unlinkat(parent.as_raw_fd(), name.as_ptr(), AT_REMOVEDIR);
                    }
                }
            }
        }
    }

    fn read_entry_at(parent: &File, name: &CStr, display: &str) -> Result<OpenedEntry, String> {
        match open_at(
            parent,
            name,
            O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK,
            0,
        ) {
            Ok(file) => {
                let metadata = file
                    .metadata()
                    .map_err(|error| format!("could not inspect {display}: {error}"))?;
                let file_type = metadata.file_type();
                if file_type.is_dir() {
                    return Err(format!(
                        "{display} is a directory or nested repository atom; expand ordinary directories to files, and never discard nested repositories"
                    ));
                }
                if !file_type.is_file() {
                    return Err(format!(
                        "{display} is not a regular file or symlink; special files cannot be discarded safely"
                    ));
                }
                Ok(OpenedEntry::Regular { file, metadata })
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(OpenedEntry::Missing),
            Err(error) if error.raw_os_error() == Some(ELOOP) => {
                let first = read_link_at(parent, name)
                    .map_err(|error| format!("could not read symlink {display}: {error}"))?;
                let second = read_link_at(parent, name).map_err(|error| {
                    format!("symlink {display} changed while it was read: {error}")
                })?;
                if first != second {
                    return Err(format!("symlink {display} changed while it was read"));
                }
                Ok(OpenedEntry::Symlink(first))
            }
            Err(error) => Err(format!(
                "could not open {display} without following links: {error}"
            )),
        }
    }

    fn open_at(parent: &File, name: &CStr, flags: c_int, mode: c_uint) -> io::Result<File> {
        let fd = unsafe { openat(parent.as_raw_fd(), name.as_ptr(), flags, mode) };
        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(unsafe { File::from_raw_fd(fd) })
        }
    }

    fn read_link_at(parent: &File, name: &CStr) -> io::Result<Vec<u8>> {
        let mut capacity = 256usize;
        loop {
            let mut bytes = vec![0u8; capacity];
            let read = unsafe {
                readlinkat(
                    parent.as_raw_fd(),
                    name.as_ptr(),
                    bytes.as_mut_ptr().cast(),
                    bytes.len(),
                )
            };
            if read < 0 {
                return Err(io::Error::last_os_error());
            }
            let read = read as usize;
            if read < bytes.len() {
                bytes.truncate(read);
                return Ok(bytes);
            }
            capacity = capacity
                .checked_mul(2)
                .filter(|size| *size <= 1024 * 1024)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "symlink target is too long")
                })?;
        }
    }

    fn c_string(value: &OsStr) -> Result<CString, String> {
        CString::new(value.as_bytes()).map_err(|_| "work-tree path contains a NUL byte".into())
    }

    fn temporary_name() -> Result<CString, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        CString::new(format!(
            ".gitdash-restore-{}-{serial:016x}",
            std::process::id()
        ))
        .map_err(|_| "could not construct a recovery temporary name".into())
    }

    fn same_regular_file(left: &Metadata, right: &Metadata) -> bool {
        left.dev() == right.dev()
            && left.ino() == right.ino()
            && left.len() == right.len()
            && left.mode() == right.mode()
            && left.mtime() == right.mtime()
            && left.mtime_nsec() == right.mtime_nsec()
            && left.ctime() == right.ctime()
            && left.ctime_nsec() == right.ctime_nsec()
    }

    fn staged_identity_matches(staged: &StagedEntry) -> Result<bool, String> {
        match &staged.identity {
            StagedIdentity::Regular {
                file: expected_file,
                sealed_metadata,
            } => {
                let Some(expected_metadata) = sealed_metadata else {
                    return Ok(false);
                };
                let current = match open_at(
                    &staged.parent,
                    &staged.temporary_name,
                    O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK,
                    0,
                ) {
                    Ok(file) => file,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                    Err(error) => {
                        return Err(format!(
                            "could not validate the temporary replacement file: {error}"
                        ))
                    }
                };
                let held_metadata = expected_file.metadata().map_err(|error| {
                    format!("could not inspect the temporary replacement file: {error}")
                })?;
                let current_metadata = current.metadata().map_err(|error| {
                    format!("could not re-open the temporary replacement file: {error}")
                })?;
                Ok(same_regular_file(expected_metadata, &held_metadata)
                    && same_regular_file(expected_metadata, &current_metadata))
            }
            StagedIdentity::Symlink(expected) => {
                let first = match read_link_at(&staged.parent, &staged.temporary_name) {
                    Ok(target) => target,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                    Err(error) => {
                        return Err(format!(
                            "could not validate the temporary replacement symlink: {error}"
                        ))
                    }
                };
                let second =
                    read_link_at(&staged.parent, &staged.temporary_name).map_err(|error| {
                        format!("temporary replacement symlink changed while checked: {error}")
                    })?;
                Ok(&first == expected && first == second)
            }
        }
    }

    fn staged_name_has_same_identity(staged: &StagedEntry) -> Result<bool, String> {
        match &staged.identity {
            StagedIdentity::Regular { file, .. } => {
                let current = match open_at(
                    &staged.parent,
                    &staged.temporary_name,
                    O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK,
                    0,
                ) {
                    Ok(file) => file,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                    Err(error) => {
                        return Err(format!(
                            "could not identify the temporary replacement file: {error}"
                        ))
                    }
                };
                let expected = file.metadata().map_err(|error| {
                    format!("could not inspect the temporary replacement file: {error}")
                })?;
                let observed = current.metadata().map_err(|error| {
                    format!("could not re-open the temporary replacement file: {error}")
                })?;
                Ok(expected.dev() == observed.dev() && expected.ino() == observed.ino())
            }
            StagedIdentity::Symlink(expected) => {
                let first = match read_link_at(&staged.parent, &staged.temporary_name) {
                    Ok(target) => target,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                    Err(error) => {
                        return Err(format!(
                            "could not identify the temporary replacement symlink: {error}"
                        ))
                    }
                };
                let second =
                    read_link_at(&staged.parent, &staged.temporary_name).map_err(|error| {
                        format!("temporary replacement symlink changed while identified: {error}")
                    })?;
                Ok(&first == expected && first == second)
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
impl WorktreeRoot {
    pub(super) fn read_entry(&self, _path: &str) -> Result<OpenedEntry, String> {
        Err("handle-relative work-tree access is unavailable on this platform".into())
    }

    pub(super) fn regular_file_is_unchanged(
        &self,
        _path: &str,
        _expected: &Metadata,
        _opened: &File,
    ) -> Result<bool, String> {
        Err("handle-relative work-tree access is unavailable on this platform".into())
    }

    pub(super) fn create_staged_file(&self, _path: &str) -> Result<(StagedEntry, File), String> {
        Err("handle-relative work-tree access is unavailable on this platform".into())
    }

    pub(super) fn create_staged_symlink(
        &self,
        _path: &str,
        _target: &[u8],
    ) -> Result<StagedEntry, String> {
        Err("handle-relative work-tree access is unavailable on this platform".into())
    }

    pub(super) fn replace_with_staged(
        &self,
        _staged: StagedEntry,
        _path: &str,
    ) -> Result<(), String> {
        Err("handle-relative work-tree access is unavailable on this platform".into())
    }

    pub(super) fn seal_staged_file(
        &self,
        _staged: &mut StagedEntry,
        _writer: &File,
        _path: &str,
    ) -> Result<(), String> {
        Err("handle-relative work-tree access is unavailable on this platform".into())
    }

    pub(super) fn remove_entry(&self, _path: &str) -> Result<(), String> {
        Err("handle-relative work-tree access is unavailable on this platform".into())
    }
}
