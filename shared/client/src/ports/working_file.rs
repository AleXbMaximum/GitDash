//! Stable host contract for bounded working-tree file access.
//!
//! Outbound boundary for bounded working-tree file access.

use serde::Serialize;
use std::sync::Arc;

/// The largest working-tree file that may cross the host boundary.
pub const MAX_WORKING_FILE_BYTES: usize = 1024 * 1024;

/// The line-ending shape observed in the exact UTF-8 bytes.
#[derive(Serialize, specta::Type, Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum WorkingFileLineEnding {
    None,
    Lf,
    Crlf,
    Mixed,
}

/// Whether this host can save the snapshot without weakening repository containment.
#[derive(Serialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkingFileSaveCapability {
    GuardedAtomic,
    Unavailable { reason: String },
}

/// A byte-faithful UTF-8 working-tree file and display-oriented metadata about it.
///
/// `content` is not normalized: a UTF-8 BOM remains the leading U+FEFF character, CRLF
/// remains `\r\n`, and a missing final newline remains missing in `content`. Consequently,
/// passing an earlier snapshot's `content` as `expected_content` performs an exact byte comparison.
#[derive(Serialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkingFileSnapshot {
    pub path: String,
    pub content: String,
    pub byte_len: u32,
    pub utf8_bom: bool,
    pub line_ending: WorkingFileLineEnding,
    pub save_capability: WorkingFileSaveCapability,
}

/// A post-commit condition that could not turn an already replaced file into a failed save.
#[derive(Serialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
/// Only the Unix guarded-save transaction raises these, but the shape crosses to TypeScript
/// through specta and must stay identical on every platform: a variant that disappeared from a
/// Windows build would change the generated union and the interface's exhaustive match with it.
#[cfg_attr(not(any(unix, test)), allow(dead_code))]
pub enum WorkingFileSaveWarning {
    DirectoryDurabilityUnconfirmed { message: String },
    ReadBackFailed { message: String },
    ChangedAfterSave,
}

/// The committed working-file snapshot plus any observation or durability warnings.
#[derive(Serialize, specta::Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkingFileSaveReceipt {
    pub snapshot: WorkingFileSnapshot,
    pub warnings: Vec<WorkingFileSaveWarning>,
}

pub trait WorkingFilePort: Send + Sync {
    fn read(
        &self,
        repository_root: &str,
        relative_path: &str,
    ) -> Result<WorkingFileSnapshot, String>;

    fn save(
        &self,
        repository_root: &str,
        relative_path: &str,
        expected_content: &str,
        content: &str,
    ) -> Result<WorkingFileSaveReceipt, String>;
}

/// How bootstrap hands the port to the client in [`crate::ports::Ports`].
pub type SharedWorkingFile = Arc<dyn WorkingFilePort>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_warnings_have_stable_discriminants() {
        let warnings = [
            (
                WorkingFileSaveWarning::DirectoryDurabilityUnconfirmed {
                    message: "directory".into(),
                },
                "directoryDurabilityUnconfirmed",
            ),
            (
                WorkingFileSaveWarning::ReadBackFailed {
                    message: "readback".into(),
                },
                "readBackFailed",
            ),
            (WorkingFileSaveWarning::ChangedAfterSave, "changedAfterSave"),
        ];

        for (warning, expected_kind) in warnings {
            let value = serde_json::to_value(warning).unwrap();
            assert_eq!(value["kind"], expected_kind);
        }
    }

    #[test]
    fn save_capabilities_have_stable_discriminants() {
        let capabilities = [
            (WorkingFileSaveCapability::GuardedAtomic, "guardedAtomic"),
            (
                WorkingFileSaveCapability::Unavailable {
                    reason: "read only".into(),
                },
                "unavailable",
            ),
        ];

        for (capability, expected_kind) in capabilities {
            let value = serde_json::to_value(capability).unwrap();
            assert_eq!(value["kind"], expected_kind);
        }
    }
}
