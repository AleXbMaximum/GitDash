//! Run the same git command inside every target repository.
//!
//! **This is the one operation in this crate that does not honour the safety floor.**
//! Every other op is hard-coded and guaranteed by the engine itself: ff only, no --force,
//! branch deletion via -d only. What runs here is whatever you handed in, and not one of
//! those guarantees applies.
//!
//! So it tightens only two things:
//!
//! 1. **The command is always `git`**, and what you give are its arguments. It is not a
//!    shell — `--exec 'rm -rf .'` becomes `git "rm -rf ."`, and git ends it with a single
//!    unknown-command complaint. gita's `shell` subcommand really does start a shell;
//!    this deliberately does not.
//! 2. **-y is mandatory**, and the single-instance lock must be taken: since this may well
//!    be a network operation, treat it as one.
//!
//! It also does not appear in the GUI. Every button in the interface has to be able to say
//! what pressing it will do, and this command's answer is "depends what you typed".

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use crate::support::json::Obj;
use std::path::Path;

pub fn exec(repo: &Repo, args: &[String], timeout: u64) -> OpResult {
    let dir = Path::new(&repo.path);
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();

    // Use run_timeout: what came in may be a network command such as fetch, or a hook that
    // hangs. In a batch tool, one repository hanging means the whole batch hangs.
    let out = git::command::run_timeout(dir, &argv, timeout);

    // The full output goes into extra for the caller and message keeps only the first line
    // — dozens of repositories spitting ten lines each is unreadable in a terminal
    let head = out
        .stdout
        .lines()
        .chain(out.stderr.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("(no output)")
        .to_string();
    let payload = Obj::new()
        .n("exit", i64::from(out.code))
        .s("stdout", &out.stdout)
        .s("stderr", &out.stderr)
        .done();

    if out.timed_out {
        return res(repo, Status::Failed, format!("timed out (>{timeout}s)"))
            .extra("exec", payload);
    }
    let status = if out.ok() {
        Status::Executed
    } else {
        Status::Failed
    };
    let message = if out.ok() {
        head
    } else {
        format!("exit {}: {head}", out.code)
    };
    res(repo, status, message).extra("exec", payload)
}
