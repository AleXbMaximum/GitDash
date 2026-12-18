//! Generic execution of one operation across resolved repository targets.
//!
//! This module knows how to preserve target failures, parallelize work, emit results, and
//! implement the common dry-run shape. Product capabilities belong to `application::use_cases`
//! and provide the operation closures used here.

use crate::application::presentation::emit::Emitter;
use crate::application::request::Invocation;
use crate::application::targeting::Target;
use crate::domain::operation::{missing, OpResult, Status};
use crate::domain::repository::Repo;
use crate::support::log::Log;
use crate::support::pool;
use std::sync::Mutex;

/// Emit a normal-shaped result for a write that dry-run must not execute.
pub(crate) fn preview(
    opts: &Invocation,
    targets: &[Target],
    describe: impl Fn(&Repo) -> String,
) -> i32 {
    let out = Emitter::new(opts);
    let mut failed = false;
    for target in targets {
        let result = match target {
            Target::Missing(path) => {
                failed = true;
                missing(path)
            }
            Target::Repo(repo) => {
                OpResult::new(&repo.path, &repo.rel, Status::Manual, describe(repo))
            }
        };
        out.push(&result);
    }
    out.finish();
    i32::from(failed)
}

/// Run one supplied operation per target and emit the results selected by `keep`.
pub(crate) fn run<Op, Keep>(
    opts: &Invocation,
    log: &Log,
    tag: &str,
    targets: &[Target],
    op: Op,
    keep: Keep,
) -> i32
where
    Op: Fn(&Repo) -> OpResult + Sync,
    Keep: Fn(&OpResult) -> bool + Sync,
{
    let out = Emitter::new(opts);
    let failed = Mutex::new(false);

    pool::for_each(targets, opts.net_jobs, |target| {
        let result = match target {
            Target::Missing(path) => missing(path),
            Target::Repo(repo) => op(repo),
        };
        if result.failed() {
            if let Ok(mut any_failed) = failed.lock() {
                *any_failed = true;
            }
        }
        if keep(&result) {
            super::record(log, tag, &result);
            out.push(&result);
        }
    });

    out.finish();
    i32::from(failed.into_inner().unwrap_or(false))
}
