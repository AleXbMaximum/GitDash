//! Filesystem policy shared by outbound adapters.
//!
//! Knows nothing about settings, credentials or agents — only how to make a directory and how
//! to put a file in place without ever leaving a half-written one behind.

use std::fs::File;
#[cfg(unix)]
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// Create a directory and everything above it, naming it when that fails.
pub(crate) fn ensure_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| {
        format!(
            "Couldn't create the config directory {}: {error}",
            dir.display()
        )
    })
}

/// Write `text` beside `path` and then rename it over the top.
///
/// The rename is the point: a reader sees either the previous contents or the new ones, never a
/// truncated file. Dying between the two steps leaves a `.tmp` behind rather than a settings
/// file that no longer parses.
pub(crate) fn replace_atomically(path: &Path, text: &str) -> Result<(), String> {
    write_then_rename(path, text, false)
}

/// The same replacement, with the file restricted to its owner before it is moved into place.
///
/// The temporary file is created owner-only rather than chmod'd afterwards, so the contents are
/// never readable by anyone else, not even between the write and the chmod. The rename carries
/// the inode, and with it the mode, to the destination.
pub(crate) fn replace_atomically_private(path: &Path, text: &str) -> Result<(), String> {
    write_then_rename(path, text, true)
}

fn write_then_rename(path: &Path, text: &str, private: bool) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    create_tmp(&tmp, private)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|error| format!("Couldn't write {}: {error}", tmp.display()))?;
    std::fs::rename(&tmp, path)
        .map_err(|error| format!("Couldn't move it into place at {}: {error}", path.display()))
}

#[cfg(unix)]
fn create_tmp(tmp: &Path, private: bool) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    if !private {
        return File::create(tmp);
    }
    // A file left by an interrupted write keeps the mode it was created with; opening it again
    // would not change that, so it is removed and created anew.
    match std::fs::remove_file(tmp) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(tmp)
}

#[cfg(not(unix))]
fn create_tmp(tmp: &Path, _private: bool) -> std::io::Result<File> {
    File::create(tmp)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_private_file_is_owner_only_from_creation_even_over_a_stale_temporary() {
        let dir = std::env::temp_dir().join(format!("gitdash private file {}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the fixture directory is created");
        let path = dir.join("agent-keys.json");
        let stale = path.with_extension("json.tmp");
        std::fs::write(&stale, "stale").expect("the stale temporary is written");
        std::fs::set_permissions(&stale, std::fs::Permissions::from_mode(0o644))
            .expect("the stale temporary is world-readable");

        let file = create_tmp(&stale, true).expect("the temporary is created");
        let mode = file
            .metadata()
            .expect("the temporary has metadata")
            .permissions()
            .mode();
        drop(file);
        replace_atomically_private(&path, "{}").expect("the private file is written");
        let written = std::fs::metadata(&path)
            .expect("the file exists")
            .permissions()
            .mode();
        std::fs::remove_dir_all(&dir).expect("the fixture directory is removed");

        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(written & 0o777, 0o600);
    }
}
