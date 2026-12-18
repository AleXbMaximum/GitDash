//! A lock file per repository, outside it, that the operating system releases when the
//! process holding it ends, so a file left by a crash never refuses anyone.
//!
//! The files live in the folder every GitDash program shares, not in an app's own config
//! folder: the two Mac apps have different identifiers, so their own folders differ, and each
//! must see the other's locks.
//!
//! The files are never deleted: removing one while another process has it open would let two
//! processes each lock a different file under the same name.

use crate::platform::file;
use gitdash_client::ports::assistant_locks::{AssistantLocks, HeldRepository};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::PathBuf;

pub struct AssistantLockFiles {
    folder: PathBuf,
}

impl AssistantLockFiles {
    /// Lock files go in `assistant-locks` under `shared_folder`.
    pub fn new(shared_folder: PathBuf) -> Self {
        Self {
            folder: shared_folder.join("assistant-locks"),
        }
    }
}

struct Held(File);

impl HeldRepository for Held {}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl AssistantLocks for AssistantLockFiles {
    fn hold(&self, repo: &str) -> Result<Option<Box<dyn HeldRepository>>, String> {
        file::ensure_dir(&self.folder)?;
        let path = self
            .folder
            .join(format!("{:016x}.lock", fnv1a(repo.as_bytes())));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|error| format!("Couldn't open {}: {error}", path.display()))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Box::new(Held(lock)))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => {
                Err(format!("Couldn't lock {}: {error}", path.display()))
            }
        }
    }
}

/// A file name for the path that no path text can escape from.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    const CHILD: &str = "GITDASH_ASSISTANT_LOCK_CHILD";

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gitdash assistant locks {name} {}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Run in a second process by the test below: hold the repository and wait to be killed.
    #[test]
    #[ignore = "run by another test as a second process"]
    fn hold_in_a_second_process() {
        let Some(dir) = std::env::var_os(CHILD) else {
            return;
        };
        let held = AssistantLockFiles::new(dir.into()).hold("/code/a");
        assert!(matches!(held, Ok(Some(_))));
        println!("held");
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[test]
    fn another_process_holds_the_repository_until_it_dies() {
        let dir = folder("process");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--ignored", "--nocapture"])
            .arg("storage::assistant_locks::tests::hold_in_a_second_process")
            .env(CHILD, &dir)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(said.any(|line| line.unwrap() == "held"));

        let locks = AssistantLockFiles::new(dir.clone());
        assert!(locks.hold("/code/a").unwrap().is_none(), "while it lives");
        assert!(
            locks.hold("/code/b").unwrap().is_some(),
            "another repository"
        );

        child.kill().unwrap();
        child.wait().unwrap();
        assert!(locks.hold("/code/a").unwrap().is_some(), "once it has died");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_left_file_refuses_no_one_and_a_dropped_hold_frees_it() {
        let dir = folder("left");
        let locks = AssistantLockFiles::new(dir.clone());
        drop(locks.hold("/code/a").unwrap());
        let files = std::fs::read_dir(dir.join("assistant-locks"))
            .unwrap()
            .count();
        assert_eq!(files, 1, "the file stays");

        let held = locks.hold("/code/a").unwrap();
        assert!(held.is_some());
        assert!(
            locks.hold("/code/a").unwrap().is_none(),
            "held by this process too"
        );
        drop(held);
        assert!(locks.hold("/code/a").unwrap().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
