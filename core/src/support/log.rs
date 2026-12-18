//! Run log. A failed write never affects the main flow — a broken log should not make
//! a pull fail.

use super::path::log_dir;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const MAX_BYTES: u64 = 2 * 1024 * 1024;

pub struct Log {
    path: Option<PathBuf>,
}

impl Log {
    /// Rotation keeps only the current file plus the previous one
    pub fn open() -> Self {
        let dir = log_dir();
        if fs::create_dir_all(&dir).is_err() {
            return Log { path: None };
        }
        let path = dir.join("gitdash.log");
        if let Ok(meta) = fs::metadata(&path) {
            if meta.len() > MAX_BYTES {
                // Rotation renames to a pid-stamped name first to claim it: when two
                // processes notice the limit at the same moment only one succeeds, and
                // the loser gets NotFound and skips. Renaming straight to .1 instead
                // would let the loser overwrite .1 with the new log the winner just
                // started, throwing away 2MB of history.
                let claim = dir.join(format!("gitdash.log.rot.{}", std::process::id()));
                if fs::rename(&path, &claim).is_ok() {
                    let _ = fs::rename(&claim, dir.join("gitdash.log.1"));
                }
            }
        }
        Log { path: Some(path) }
    }

    /// Append one line, stamped with the time it was written.
    ///
    /// Stamped because an undated stream cannot answer the question this file exists for:
    /// "GitDash was left open overnight, something ran at some point, and by morning the
    /// receipts have been swept". A blank line stays blank — it is a separator, and a
    /// stamped one would no longer separate.
    pub fn write(&self, line: &str) {
        if line.trim().is_empty() {
            self.append(line.to_string());
        } else {
            self.append(format!(
                "{} {line}",
                super::time::format(super::time::now())
            ));
        }
    }

    /// Append a line that belongs to the result above it — git's own words, indented.
    ///
    /// Its own method rather than a prefix this file sniffs for: the indent is the caller's
    /// formatting choice, and a reader in `application` who changed it would silently start
    /// stamping every transcript line. Unstamped because the result line above carries the
    /// time, and repeating it on each of forty lines buries the transcript in timestamps.
    pub fn write_continuation(&self, line: &str) {
        self.append(format!("      | {line}"));
    }

    fn append(&self, line: String) {
        let Some(path) = &self.path else { return };
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }

    pub fn display(&self) -> String {
        match &self.path {
            Some(p) => p.display().to_string(),
            None => "(log unavailable)".into(),
        }
    }
}
