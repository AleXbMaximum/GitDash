//! Branch cleanup use case.

use crate::application::execution::batch;
use crate::application::request::Invocation;
use crate::application::targeting::{self, Target};
use crate::domain::operation::{OpResult, Status};
use crate::features::branches::command::cleanup;
use crate::support::log::Log;

pub(crate) fn prune(opts: &Invocation, log: &Log, options: &cleanup::PruneOpts) -> i32 {
    let targets: Vec<Target> = targeting::selected_targets(opts);

    let prune = cleanup::PruneOpts {
        apply: options.apply && !opts.dry_run,
        remote: options.remote,
        timeout: options.timeout,
    };

    batch::run(
        opts,
        log,
        "prune",
        &targets,
        |repo| {
            if !repo.supports_branch_cleanup() {
                OpResult::new(
                    &repo.path,
                    &repo.rel,
                    Status::Nothing,
                    format!("{}, skipped", repo.skip),
                )
            } else {
                cleanup::prune(repo, &prune)
            }
        },
        |result| result.status != Status::Nothing || opts.json,
    )
}
