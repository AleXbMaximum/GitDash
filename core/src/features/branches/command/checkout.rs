//! Switching branches.
//!
//! Nothing here tidies the working tree for you first: git checkout refuses on its own
//! whenever it would overwrite uncommitted changes, so changes are never lost, and
//! carrying non-conflicting changes onto the new branch is git's normal behaviour and what
//! the user expects. So all this does is relay git's result.

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

pub fn checkout(repo: &Repo, target: &str) -> OpResult {
    let dir = Path::new(&repo.path);

    // The target can be written three ways — a local branch, a full remote ref such as
    // `origin/feat` (the shape the GUI's branch menu supplies), or a bare name that only
    // exists on the remote, which is the state of a freshly cloned repository. `branch_target`
    // tells them apart. Checking out is not a way to create: a name nothing holds is refused
    // here, where `worktree add` would offer to make it.
    let (short, source) = match git::rev::branch_target(dir, target) {
        git::rev::BranchTarget::Local(name) => (name, None),
        git::rev::BranchTarget::Tracking { local, remote } => (local, Some(remote)),
        git::rev::BranchTarget::New(_) => {
            return res(repo, Status::Failed, format!("No branch named {target}"))
        }
    };

    if short == repo.branch {
        return res(repo, Status::Nothing, format!("Already on {short}"));
    }

    // Check again for a local branch of the same name: `origin/x` resolves to the remote even
    // when a local `x` exists, and that local one is what should be checked out.
    let out = match source {
        Some(ref full) if !git::rev::exists(dir, &format!("refs/heads/{short}")) => {
            // Remote-only: create a local branch tracking it, so that later pull/push have
            // an upstream to work with
            git::command::run(dir, &["checkout", "-b", &short, "--track", full])
        }
        _ => git::command::run(dir, &["checkout", &short]),
    };

    if !out.ok() {
        return res(
            repo,
            Status::Failed,
            format!("checkout failed: {}", out.err_reason()),
        );
    }
    res(repo, Status::Switched, format!("Switched to {short}"))
}
