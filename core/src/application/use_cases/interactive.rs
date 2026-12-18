//! Interactive transfer workflow.

use crate::application::execution::transfer;
use crate::application::presentation::tty::Session;
use crate::application::request::{Command, Invocation};
use crate::application::targeting::Target;
use crate::features::remotes::command::transfer as remote_transfer;
use crate::support::log::Log;
use crate::support::notify;
use std::collections::HashMap;

pub(crate) fn run(opts: &Invocation, log: &Log) -> i32 {
    let session = Session::new(opts, log);
    session.intro();
    let repos = super::fleet::scan(opts);
    let selectable = session.listing(&repos);
    if repos.is_empty() {
        return 0;
    }
    if opts.dry_run {
        session.dry_run();
        return 0;
    }
    if selectable.is_empty() {
        session.nothing_to_update();
        return 0;
    }

    let selected = match session.choose(&selectable, &repos) {
        Ok(selected) => selected,
        Err(code) => return code,
    };
    if selected.is_empty() {
        session.nothing_selected();
        return 0;
    }
    let targets: Vec<Target> = selected
        .iter()
        .map(|index| Target::Repo(repos[*index].clone()))
        .collect();
    let verb = match opts.command {
        Command::Sync(_) => "Syncing",
        Command::Push(_) => "Pushing",
        Command::Fetch => "Fetching",
        _ => "Updating",
    };
    session.begin(verb, targets.len(), opts.net_jobs);

    let ctx = remote_transfer::Ctx {
        timeout: opts.timeout,
        auto_stash: opts.auto_stash,
        pull_dirty: opts.pull_dirty,
        fetch_before_pull: opts.fetch_before_pull,
        push_read_only: opts.push_read_only,
        push_access_probe: opts.push_access_probe,
        expected_states: HashMap::new(),
    };
    let Some(operation) = super::remotes::operation(&opts.command) else {
        unreachable!("checkout requires --repo and never reaches interactive mode")
    };
    let progress = session.progress(targets.len());
    let failed = transfer::run(
        operation,
        &targets,
        opts.net_jobs,
        |operation, repo| match operation {
            transfer::Operation::Pull => remote_transfer::pull(repo, &ctx),
            transfer::Operation::Push => remote_transfer::push(repo, &ctx, false),
            transfer::Operation::Sync => remote_transfer::sync(repo, &ctx),
            transfer::Operation::Fetch => {
                remote_transfer::fetch::fetch_family(&[repo], &ctx).remove(0)
            }
        },
        // One member is not a special case: `fetch_family` takes its leader, runs the same
        // `do_fetch` and reports the same row. Branching here only created a second place a
        // future grouping change would have to be made.
        |repos| remote_transfer::fetch::fetch_family(repos, &ctx),
        |result| progress.push(result),
    );

    let tally = progress.tally();
    session.summary(tally);
    if opts.notify && tally[3] > 0 {
        notify::post(&format!("{} repositories failed, see the log", tally[3]));
    }
    i32::from(failed)
}
