//! Manifest restore: clone back the repositories the manifest lists but that are
//! missing.
//!
//! It does not go through generic batch execution because that takes `&[Target]` —
//! repositories already probed and genuinely present. The input here is the opposite: paths that **do
//! not exist yet**. Forcing them into Target would only turn that enum into "sometimes a
//! repository, sometimes a line of text", so this walks pool + Emitter itself.

use crate::application::presentation::emit::Emitter;
use crate::application::request::Invocation;
use crate::domain::manifest::Entry;
use crate::domain::operation::{OpResult, Status};
use crate::features::branches::command::checkout;
use crate::features::fleet::probe;
use crate::features::manifest::{
    command as manifest_command,
    model::{entries, tsv as manifest_format},
};
use crate::features::worktrees::command as worktree_command;
use crate::support::log::Log;
use crate::support::pool;
use std::path::Path;
use std::sync::Mutex;

pub fn run(opts: &Invocation, log: &Log, file: &Path) -> i32 {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Couldn't read {}: {e}", file.display());
            return 1;
        }
    };

    let (found, refused) = entries::restorable(manifest_format::parse(&text));
    if found.is_empty() && refused.is_empty() {
        eprintln!(
            "No usable entries in {} (expected rel<TAB>url<TAB>branch)",
            file.display()
        );
        return 1;
    }

    // Reported first and the same way in both modes: a line that would land outside the
    // root fails on its own, and the lines that stay inside still restore.
    let refusals: Vec<OpResult> = refused
        .iter()
        .map(|(rel, reason)| {
            OpResult::new(
                &opts.primary().join(rel).display().to_string(),
                rel,
                Status::Failed,
                format!("Not restored, nothing was created: {reason}"),
            )
        })
        .collect();

    // -n only says what would happen. Restore is the one operation in this tool that
    // conjures repositories out of nothing, so "take a look first" has to be free
    if opts.dry_run {
        let out = Emitter::new(opts);
        for r in &refusals {
            out.push(r);
        }
        for e in &found.repos {
            let dest = opts.primary().join(&e.rel);
            let (status, msg) = if dest.exists() {
                (
                    Status::Nothing,
                    "Already there, would be left alone".to_string(),
                )
            } else {
                (Status::Manual, "Would clone remote repository".to_string())
            };
            out.push(&OpResult::new(
                &dest.display().to_string(),
                &e.rel,
                status,
                msg,
            ));
        }
        for w in &found.worktrees {
            let dest = opts.primary().join(&w.rel);
            let (status, msg) = if dest.exists() {
                (
                    Status::Nothing,
                    "Already there, would be left alone".to_string(),
                )
            } else {
                (
                    Status::Manual,
                    format!("Would add a work tree of {}", w.main_rel),
                )
            };
            out.push(&OpResult::new(
                &dest.display().to_string(),
                &w.rel,
                status,
                msg,
            ));
        }
        out.finish();
        return i32::from(!refusals.is_empty());
    }

    let out = Emitter::new(opts);
    let failed = Mutex::new(false);
    let note = |r: &OpResult| {
        if r.failed() {
            if let Ok(mut f) = failed.lock() {
                *f = true;
            }
        }
        log.write(&format!(
            "  [restore] {} — {}: {}",
            r.rel, r.status, r.message
        ));
        out.push(r);
    };
    for r in &refusals {
        note(r);
    }

    pool::for_each(&found.repos, opts.net_jobs, |e| {
        note(&clone_entry(opts.primary(), e, opts.timeout));
    });

    // **After** every clone, and one at a time. A work tree is added *into* a repository, so
    // the clone it belongs to has to be finished — and two `worktree add` calls into the same
    // repository would collide on the very administration they are both writing. There is no
    // network here either, so nothing is gained by spreading them out.
    for w in &found.worktrees {
        note(&worktree_command::restore(opts.primary(), w));
    }

    out.finish();
    i32::from(failed.into_inner().unwrap_or(false))
}

/// `--clone <url>`: one repository into the primary root, the same way a restore clones
/// each of its records.
///
/// It shares `clone_entry` with restore rather than spelling out a second clone, so the
/// promise both make is one promise: an existing destination is left alone and never
/// overwritten.
pub fn clone_one(opts: &Invocation, log: &Log, url: &str, into: &str) -> i32 {
    let rel = if into.is_empty() {
        destination_name(url)
    } else {
        into.trim_matches('/').to_string()
    };
    if rel.is_empty() {
        eprintln!(
            "Couldn't work out a directory name from the clone URL — pass --clone-into <name>"
        );
        return 2;
    }
    let entry = Entry {
        rel,
        url: url.to_string(),
        branch: String::new(),
    };

    let dest = opts.primary().join(&entry.rel);
    let out = Emitter::new(opts);
    if opts.dry_run {
        let (status, message) = if dest.exists() {
            (
                Status::Nothing,
                format!("{} already exists, would be left alone", entry.rel),
            )
        } else {
            (
                Status::Manual,
                format!("Would clone remote repository into {}", entry.rel),
            )
        };
        out.push(&OpResult::new(
            &dest.display().to_string(),
            &entry.rel,
            status,
            message,
        ));
        out.finish();
        return 0;
    }

    let result = clone_entry(opts.primary(), &entry, opts.timeout);
    log.write(&format!(
        "  [clone] {} — {}: {}",
        result.rel, result.status, result.message
    ));
    out.push(&result);
    out.finish();
    i32::from(result.failed())
}

/// The directory a clone URL ends with, the way git itself would name it: the last path
/// segment without `.git`. scp-style (`git@host:owner/repo.git`) and every URL scheme end
/// the same way, so one split does for all of them.
fn destination_name(url: &str) -> String {
    url.trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(".git")
        .to_string()
}

/// Clone is one feature operation; probing the new repository and selecting its requested
/// branch are cross-feature workflow steps owned by the application.
fn clone_entry(root: &Path, entry: &Entry, timeout: u64) -> OpResult {
    let cloned = manifest_command::clone(root, entry, timeout);
    if cloned.status != Status::Cloned || entry.branch.is_empty() {
        return cloned;
    }

    let dest = root.join(&entry.rel);
    let Some(fresh) =
        probe::probe_paths_mapped(&[dest.display().to_string()], &[root.to_path_buf()], 1)
            .into_iter()
            .next()
            .and_then(|probed| probed.repo)
    else {
        return OpResult::new(
            &dest.display().to_string(),
            &entry.rel,
            Status::Cloned,
            format!(
                "Cloned, but couldn't read it back to switch to {}",
                entry.branch
            ),
        )
        .count(1);
    };

    let switched = checkout::checkout(&fresh, &entry.branch);
    if switched.failed() {
        return OpResult::new(
            &dest.display().to_string(),
            &entry.rel,
            Status::Cloned,
            format!(
                "Cloned, but staying on {}: {}",
                fresh.branch, switched.message
            ),
        )
        .count(1);
    }
    OpResult::new(
        &dest.display().to_string(),
        &entry.rel,
        Status::Cloned,
        format!("Cloned remote repository on {}", entry.branch),
    )
    .count(1)
}
