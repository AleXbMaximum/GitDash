//! Branch cleanup (the acting side). The **decision** about which branches may be deleted
//! lives in the sibling query module.
//!
//! Safety rests entirely on one thing: **only ever `git branch -d`, never `-D`**. `-d`
//! refuses on its own while a branch still has unmerged commits, so even if the decision
//! logic were wrong it would delete too few, never delete commits away. The decision only
//! proposes candidates; git is the final gate. For the other three protections (current
//! branch, default branch, and main/master/develop/trunk left alone), see `query`.

use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::features::branches::{model::Cleanup, query as cleanup};
use crate::git;
use crate::support::json::{self, Obj};
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneOpts {
    /// false = only report what would be deleted (the default); true = actually delete
    pub apply: bool,
    /// Also run `git remote prune` to clear tracking branches that no longer exist remotely
    pub remote: bool,
    pub timeout: u64,
}

pub fn prune(repo: &Repo, opts: &PruneOpts) -> OpResult {
    let dir = Path::new(&repo.path);
    let target = cleanup::default_branch(dir);
    let Cleanup {
        candidates,
        held_back,
    } = cleanup::survey(dir, &repo.branch, &target);

    let remote_name = &repo.upstream_remote;
    let mut pruned_remote: Vec<String> = Vec::new();
    let mut remote_err: Option<String> = None;
    if opts.remote && !remote_name.is_empty() {
        let mut args = vec!["remote", "prune", remote_name.as_str()];
        if !opts.apply {
            args.push("--dry-run");
        }
        let out = git::command::run_timeout(dir, &args, opts.timeout);
        if out.ok() {
            // A real delete prints " * [pruned] origin/feature-x", --dry-run prints
            // " * [would prune] …" — both have to be recognised, or the remote list in
            // report mode is always empty, and a user who saw "0 to clean up" and pressed
            // apply would watch a whole string of them disappear.
            pruned_remote = out
                .lines()
                .filter_map(|l| {
                    let t = l.trim();
                    t.strip_prefix("* [pruned] ")
                        .or_else(|| t.strip_prefix("* [would prune] "))
                        .map(|s| s.trim().to_string())
                })
                .collect();
        } else {
            remote_err = Some(out.err_reason());
        }
    }

    let mut deleted: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();
    if opts.apply && !candidates.is_empty() {
        // Chunked: several hundred branch names at once would hit the command-line length
        // limit. Within one call git reports each failure separately and still deletes the
        // successes, so parsing "Deleted branch X" tells us exactly which ones went.
        for chunk in candidates.chunks(100) {
            let mut args: Vec<&str> = vec!["branch", "-d"];
            args.extend(chunk.iter().map(|c| c.name.as_str()));
            let out = git::command::run(dir, &args);
            for line in out.stdout.lines() {
                if let Some(rest) = line.trim().strip_prefix("Deleted branch ") {
                    let name = rest.split_whitespace().next().unwrap_or("").to_string();
                    if !name.is_empty() {
                        deleted.push(name);
                    }
                }
            }
        }
        let done: HashSet<&String> = deleted.iter().collect();
        refused = candidates
            .iter()
            .filter(|c| !done.contains(&c.name))
            .map(|c| c.name.clone())
            .collect();
    }

    let payload: Vec<String> = candidates
        .iter()
        .map(|c| {
            Obj::new()
                .s("name", &c.name)
                .s("reason", c.reason)
                .b("deleted", deleted.contains(&c.name))
                .done()
        })
        .collect();
    let extra = Obj::new()
        .raw("candidates", &json::raw_array(&payload))
        .arr("heldBack", &held_back)
        .arr("remotePruned", &pruned_remote)
        .arr("refused", &refused)
        .s("defaultBranch", &target)
        .done();

    let n_local = if opts.apply {
        deleted.len()
    } else {
        candidates.len()
    };
    let n_remote = pruned_remote.len();

    let mut parts: Vec<String> = Vec::new();
    if opts.apply {
        if n_local > 0 {
            parts.push(format!("deleted {n_local} merged branch(es)"));
        }
        if n_remote > 0 {
            parts.push(format!("pruned {n_remote} stale remote-tracking ref(s)"));
        }
    } else {
        if n_local > 0 {
            parts.push(format!("{n_local} merged branch(es) can be deleted"));
        }
        if n_remote > 0 {
            parts.push(format!(
                "{n_remote} stale remote-tracking ref(s) can be pruned"
            ));
        }
    }
    if !held_back.is_empty() {
        parts.push(format!(
            "{} gone but unmerged (left alone)",
            held_back.len()
        ));
    }
    if !refused.is_empty() {
        parts.push(format!("{} refused by git", refused.len()));
    }
    if let Some(e) = &remote_err {
        parts.push(format!("remote prune failed: {e}"));
    }

    let status = if remote_err.is_some() && n_local == 0 {
        Status::Failed
    } else if n_local == 0 && n_remote == 0 {
        Status::Nothing
    } else if opts.apply {
        Status::Pruned
    } else {
        Status::Manual // Reported but not applied: the GUI shows a yellow "needs your confirmation", which is exactly right
    };

    let message = if parts.is_empty() {
        "Nothing to clean up".to_string()
    } else {
        let mut m = parts.join(", ");
        // This hint is added only when rerunning would actually do something. held_back
        // does not count — --prune-apply will not touch those branches either, and
        // pointing the user at a rerun that does nothing only causes confusion.
        if !opts.apply && (n_local > 0 || n_remote > 0) {
            m.push_str(" — rerun with --prune-apply to do it");
        }
        m
    };

    OpResult::new(&repo.path, &repo.rel, status, message)
        .count((n_local + n_remote) as i64)
        .extra("cleanup", extra)
}
