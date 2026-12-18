//! Explicit raw Git command execution across repositories.

use crate::application::execution::batch;
use crate::application::presentation::emit::Emitter;
use crate::application::request::Invocation;
use crate::application::targeting::{self, Target};
use crate::domain::operation::{OpResult, Status};
use crate::features::raw_exec;
use crate::support::log::Log;

pub(crate) fn run(opts: &Invocation, log: &Log, args: &[String]) -> i32 {
    if !opts.assume_yes && !opts.dry_run {
        eprintln!("--exec runs whatever you hand it, so none of the safety rules apply.");
        eprintln!(
            "Add -y once you're sure: gitdash --repo <path> -y --exec {}",
            args.join(" ")
        );
        return 2;
    }

    let targets: Vec<Target> = targeting::selected_targets(opts);

    if opts.dry_run {
        let out = Emitter::new(opts);
        for target in &targets {
            if let Target::Repo(repo) = target {
                out.push(&OpResult::new(
                    &repo.path,
                    &repo.rel,
                    Status::Manual,
                    format!("Would run: git {}", args.join(" ")),
                ));
            }
        }
        out.finish();
        return 0;
    }

    batch::run(
        opts,
        log,
        "exec",
        &targets,
        |repo| raw_exec::command::exec(repo, args, opts.timeout),
        |_| true,
    )
}
