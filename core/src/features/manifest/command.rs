//! Restore a repository from a manifest.
//!
//! This is the **only** operation in the whole tool that conjures a repository out of
//! nothing, so it moves in one direction only: if the destination path already exists it
//! is skipped, and it never overwrites, never deletes, and never clones into an existing
//! repository. "Restore" means filling in what is missing, not turning this machine into a
//! mirror of the manifest.

use crate::domain::manifest::Entry;
use crate::domain::operation::{OpResult, Status};
use crate::git;
use std::path::Path;

/// Restore one manifest record underneath root.
pub fn clone(root: &Path, e: &Entry, timeout: u64) -> OpResult {
    let dest = root.join(&e.rel);
    let res = |status: Status, msg: String| {
        OpResult::new(&dest.display().to_string(), &e.rel, status, msg)
    };

    if dest.exists() {
        return res(Status::Nothing, "Already there, left alone".into());
    }

    // clone runs with root as its working directory and a relative destination — git
    // creates the intermediate directories along with it
    let out = git::command::run_timeout(root, &["clone", "--", &e.url, &e.rel], timeout);
    if !out.ok() {
        let reason = if out.timed_out {
            format!("timed out (>{timeout}s)")
        } else {
            let diagnostic = if out.stderr.trim().is_empty() {
                &out.stdout
            } else {
                &out.stderr
            };
            // Redact before `extract_error` applies its length cap; a truncated endpoint
            // cannot be matched safely against the complete URL afterward.
            let scrubbed =
                git::redaction::scrub_remote_endpoint(diagnostic, &e.url, "<remote URL>");
            git::output::extract_error(&scrubbed)
        };
        return res(Status::Failed, format!("clone failed: {reason}"));
    }

    res(Status::Cloned, "Cloned remote repository".into()).count(1)
}
