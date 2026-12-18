//! Files GitDash keeps for itself.

use std::sync::Arc;

pub trait StoragePort: Send + Sync {
    /// The settings file as it is on disk, or `None` when there has never been one.
    fn read_settings(&self) -> Result<Option<String>, String>;

    /// Replace the settings file whole, or leave it as it was.
    fn write_settings(&self, text: &str) -> Result<(), String>;

    /// Copy the settings file beside itself, with `label` in the copy's name. An earlier copy of
    /// that name is left as it is. Returns the name.
    fn keep_settings(&self, label: &str) -> Result<String, String>;

    fn load_blob(&self, name: String) -> String;
    fn save_blob(&self, name: String, value: String) -> Result<(), String>;
}

/// The one spelling of this port's managed type, so the Tauri state it is installed under
/// and the state later asked for cannot drift apart — that pairing is checked at runtime, not
/// by the compiler.
pub type SharedStorage = Arc<dyn StoragePort>;
