//! Filesystem storage for settings and interface-owned blobs.

use crate::platform::file;
use gitdash_client::ports::storage::StoragePort;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const BLOBS: [&str; 2] = ["agent-threads", "github-oauth-client"];
const LEGACY_ID: &str = "local.alexbmaximum.GitDash";

pub struct FileStorage {
    config_dir: Result<PathBuf, String>,
}

impl FileStorage {
    pub fn new(config_dir: Result<PathBuf, String>) -> Self {
        Self { config_dir }
    }

    fn config_dir(&self) -> Result<&PathBuf, String> {
        self.config_dir.as_ref().map_err(Clone::clone)
    }

    fn settings_file(&self) -> Result<PathBuf, String> {
        let dir = self.config_dir()?;
        file::ensure_dir(dir)?;
        let path = dir.join("settings.json");
        adopt_legacy_settings(dir, &path);
        Ok(path)
    }

    fn blob_file(&self, name: &str) -> Option<PathBuf> {
        if !BLOBS.contains(&name) {
            return None;
        }
        let dir = self.config_dir().ok()?;
        file::ensure_dir(dir).ok()?;
        Some(dir.join(format!("{name}.json")))
    }
}

impl StoragePort for FileStorage {
    fn read_settings(&self) -> Result<Option<String>, String> {
        let path = self.settings_file()?;
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("Couldn't read {}: {error}", path.display())),
        }
    }

    fn write_settings(&self, text: &str) -> Result<(), String> {
        file::replace_atomically(&self.settings_file()?, text)
    }

    fn keep_settings(&self, label: &str) -> Result<String, String> {
        let path = self.settings_file()?;
        let name = format!("settings.{label}.json");
        let copy = path.with_file_name(&name);
        // Going back to an older GitDash and forward again makes a second file of the same label.
        // The first copy is the one the user would want back.
        if !copy.exists() {
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("Couldn't read {}: {error}", path.display()))?;
            file::replace_atomically(&copy, &text)?;
        }
        Ok(name)
    }

    fn load_blob(&self, name: String) -> String {
        let Some(path) = self.blob_file(&name) else {
            return String::new();
        };
        std::fs::read_to_string(path).unwrap_or_default()
    }

    fn save_blob(&self, name: String, value: String) -> Result<(), String> {
        let path = self
            .blob_file(&name)
            .ok_or_else(|| format!("`{name}` is not a file GitDash keeps."))?;
        file::replace_atomically(&path, &value)
    }
}

/// Carry a settings file forward from the bundle identifier GitDash used to ship under.
///
/// A one-time migration, named and called explicitly rather than happening as a side effect of
/// asking for a path. Failure is deliberately silent: the worst case is starting from defaults,
/// which is also what a first run does.
fn adopt_legacy_settings(dir: &Path, path: &Path) {
    if path.exists() {
        return;
    }
    let Some(legacy) = dir
        .parent()
        .map(|parent| parent.join(LEGACY_ID).join("settings.json"))
    else {
        return;
    };
    if legacy.is_file() {
        let _ = std::fs::copy(&legacy, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn storage(name: &str) -> (PathBuf, FileStorage) {
        let root = std::env::temp_dir().join(format!("gitdash {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("config");
        (root, FileStorage::new(Ok(dir)))
    }

    #[test]
    fn a_missing_settings_file_is_not_an_error_and_an_unreadable_one_is() {
        let (root, storage) = storage("settings read");
        assert_eq!(storage.read_settings(), Ok(None));

        storage.write_settings("{}").expect("settings are written");
        assert_eq!(storage.read_settings(), Ok(Some("{}".into())));

        std::fs::write(root.join("config/settings.json"), [0xff, 0xfe]).expect("bytes are written");
        assert!(storage.read_settings().is_err());
        std::fs::remove_dir_all(root).expect("the fixture is removed");
    }

    #[test]
    fn a_kept_copy_is_the_file_byte_for_byte_and_leaves_the_original() {
        let (root, storage) = storage("settings keep");
        assert!(storage.keep_settings("before-v1").is_err());

        storage
            .write_settings("not { json")
            .expect("text is written");
        let name = storage.keep_settings("before-v1").expect("a copy is made");
        assert_eq!(name, "settings.before-v1.json");
        let copy = std::fs::read_to_string(root.join("config").join(&name));
        assert_eq!(copy.expect("the copy is readable"), "not { json");
        assert_eq!(storage.read_settings(), Ok(Some("not { json".into())));

        storage.write_settings("{}").expect("text is written");
        storage.keep_settings("before-v1").expect("a copy exists");
        let copy = std::fs::read_to_string(root.join("config").join(&name));
        assert_eq!(copy.expect("the copy is readable"), "not { json");
        std::fs::remove_dir_all(root).expect("the fixture is removed");
    }
}
