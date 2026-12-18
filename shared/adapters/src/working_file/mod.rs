//! Filesystem adapter for repository-bounded working-tree file access.

mod capability;

use gitdash_client::ports::working_file::{
    WorkingFileLineEnding, WorkingFileSaveCapability, WorkingFileSaveReceipt, WorkingFileSnapshot,
};
// The guarded save path is Unix-only, and these three are reached from nowhere else.
#[cfg(any(unix, test))]
use gitdash_client::ports::working_file::{WorkingFileSaveWarning, MAX_WORKING_FILE_BYTES};
use gitdash_client::ports::working_file::WorkingFilePort;
use capability::RepositoryFileCapability;
#[cfg(any(unix, test))]
use std::io;
#[cfg(unix)]
use std::sync::Mutex;

const SAVE_UNAVAILABLE_REASON: &str = "Saving working-tree files is unavailable on this platform because GitDash cannot guarantee both repository-bounded path handling and metadata-preserving atomic replacement.";

/// Native working-tree files, deliberately independent of Git operations in the engine.
#[derive(Default)]
pub struct FilesystemWorkingFile {
    #[cfg(unix)]
    save_lock: Mutex<()>,
}

impl WorkingFilePort for FilesystemWorkingFile {
    fn read(
        &self,
        repository_root: &str,
        relative_path: &str,
    ) -> Result<WorkingFileSnapshot, String> {
        let working_file = RepositoryFileCapability::open(repository_root, relative_path)?;
        let (bytes, _) = working_file.read(relative_path)?;
        snapshot(relative_path, bytes)
    }

    fn save(
        &self,
        repository_root: &str,
        relative_path: &str,
        expected_content: &str,
        content: &str,
    ) -> Result<WorkingFileSaveReceipt, String> {
        #[cfg(unix)]
        {
            self.save_guarded(repository_root, relative_path, expected_content, content)
        }
        #[cfg(not(unix))]
        {
            let _ = (repository_root, relative_path, expected_content, content);
            Err(SAVE_UNAVAILABLE_REASON.to_owned())
        }
    }
}

impl FilesystemWorkingFile {
    #[cfg(unix)]
    fn save_guarded(
        &self,
        repository_root: &str,
        relative_path: &str,
        expected_content: &str,
        content: &str,
    ) -> Result<WorkingFileSaveReceipt, String> {
        self.save_guarded_transaction(
            repository_root,
            relative_path,
            expected_content,
            content,
            || Ok(()),
        )
    }

    #[cfg(all(unix, test))]
    fn save_guarded_with_commit_hook<BeforeCommit>(
        &self,
        repository_root: &str,
        relative_path: &str,
        expected_content: &str,
        content: &str,
        before_commit: BeforeCommit,
    ) -> Result<WorkingFileSaveReceipt, String>
    where
        BeforeCommit: FnOnce() -> Result<(), String>,
    {
        self.save_guarded_transaction(
            repository_root,
            relative_path,
            expected_content,
            content,
            before_commit,
        )
    }

    #[cfg(unix)]
    fn save_guarded_transaction<BeforeCommit>(
        &self,
        repository_root: &str,
        relative_path: &str,
        expected_content: &str,
        content: &str,
        before_commit: BeforeCommit,
    ) -> Result<WorkingFileSaveReceipt, String>
    where
        BeforeCommit: FnOnce() -> Result<(), String>,
    {
        validate_supplied_content("Expected working-file content", expected_content.as_bytes())?;
        validate_supplied_content("New working-file content", content.as_bytes())?;
        let known_saved = snapshot(relative_path, content.as_bytes().to_vec())?;

        let _save = self
            .save_lock
            .lock()
            .map_err(|_| "The working-file save lock is unavailable".to_owned())?;
        let working_file = RepositoryFileCapability::open(repository_root, relative_path)?;
        let (current, metadata) = working_file.read(relative_path)?;
        require_expected_content(&current, expected_content.as_bytes())?;

        let mut replacement =
            working_file.prepare_replacement(metadata.permissions(), content.as_bytes())?;
        let (latest, _) = working_file.read(relative_path)?;
        require_expected_content(&latest, expected_content.as_bytes())?;
        before_commit()?;
        working_file
            .commit_replacement(&mut replacement)
            .map_err(|error| format!("Couldn't atomically replace the working file: {error}"))?;

        Ok(receipt_after_replace(
            known_saved,
            || working_file.sync_parent(),
            || {
                let (saved, _) = working_file.read(relative_path)?;
                snapshot(relative_path, saved)
            },
        ))
    }
}

// Reached only from the Unix save transaction, but it is pure decision logic over two
// closures, so it stays compiled under `test` and is exercised on every platform.
#[cfg(any(unix, test))]
fn receipt_after_replace<SyncParent, ReadSaved>(
    known_saved: WorkingFileSnapshot,
    sync_parent: SyncParent,
    read_saved: ReadSaved,
) -> WorkingFileSaveReceipt
where
    SyncParent: FnOnce() -> io::Result<()>,
    ReadSaved: FnOnce() -> Result<WorkingFileSnapshot, String>,
{
    // Atomic replacement is the commit point; failures after it are observations, not a
    // retryable save result, because retrying against the old baseline would be incorrect.
    let mut warnings = Vec::new();
    if let Err(error) = sync_parent() {
        warnings.push(WorkingFileSaveWarning::DirectoryDurabilityUnconfirmed {
            message: format!(
                "The file was replaced, but its parent directory could not be synced: {error}"
            ),
        });
    }

    let snapshot = match read_saved() {
        Ok(observed) => {
            if observed.content != known_saved.content {
                warnings.push(WorkingFileSaveWarning::ChangedAfterSave);
            }
            observed
        }
        Err(message) => {
            warnings.push(WorkingFileSaveWarning::ReadBackFailed {
                message: format!("The file was replaced, but it could not be read back: {message}"),
            });
            known_saved
        }
    };

    WorkingFileSaveReceipt { snapshot, warnings }
}

#[cfg(unix)]
fn validate_supplied_content(label: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_WORKING_FILE_BYTES {
        return Err(format!(
            "{label} exceeds the {MAX_WORKING_FILE_BYTES}-byte limit"
        ));
    }
    if bytes.contains(&0) {
        return Err(format!("{label} contains binary NUL bytes"));
    }
    Ok(())
}

#[cfg(unix)]
fn require_expected_content(current: &[u8], expected: &[u8]) -> Result<(), String> {
    if current == expected {
        Ok(())
    } else {
        Err("The working file changed outside GitDash; reload it before saving".to_owned())
    }
}

fn snapshot(relative_path: &str, bytes: Vec<u8>) -> Result<WorkingFileSnapshot, String> {
    let utf8_bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
    let line_ending = classify_line_endings(&bytes);
    let byte_len = bytes.len() as u32;
    let content =
        String::from_utf8(bytes).map_err(|_| "The working file is not valid UTF-8".to_owned())?;
    Ok(WorkingFileSnapshot {
        path: relative_path.to_owned(),
        content,
        byte_len,
        utf8_bom,
        line_ending,
        save_capability: platform_save_capability(),
    })
}

fn platform_save_capability() -> WorkingFileSaveCapability {
    if cfg!(unix) {
        WorkingFileSaveCapability::GuardedAtomic
    } else {
        WorkingFileSaveCapability::Unavailable {
            reason: SAVE_UNAVAILABLE_REASON.to_owned(),
        }
    }
}

fn classify_line_endings(bytes: &[u8]) -> WorkingFileLineEnding {
    let mut saw_lf = false;
    let mut saw_crlf = false;
    let mut saw_lone_cr = false;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' if bytes.get(index + 1) == Some(&b'\n') => {
                saw_crlf = true;
                index += 2;
            }
            b'\r' => {
                saw_lone_cr = true;
                index += 1;
            }
            b'\n' => {
                saw_lf = true;
                index += 1;
            }
            _ => index += 1,
        }
    }

    match (saw_lf, saw_crlf, saw_lone_cr) {
        (false, false, false) => WorkingFileLineEnding::None,
        (true, false, false) => WorkingFileLineEnding::Lf,
        (false, true, false) => WorkingFileLineEnding::Crlf,
        _ => WorkingFileLineEnding::Mixed,
    }
}

#[cfg(test)]
mod tests;
