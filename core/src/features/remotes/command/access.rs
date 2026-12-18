//! Establish and record whether a remote accepts pushes. This module is the sole writer of
//! `PushAccess::config_key` and the only remover of `PushAccess::LEGACY_CONFIG_KEY`;
//! repository probing reads them back.

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

/// Ask through `push --dry-run`, which performs permission checks without sending updates.
/// Connectivity and credential failures remain Unknown so one bad network moment cannot
/// permanently remove a writable repository from batch pushes.
pub fn probe(dir: &Path, remote: &str, remote_ref: &str, timeout: u64) -> PushAccess {
    let refspec = format!("HEAD:{remote_ref}");
    // Disable mirror expansion so the probe asks only about the exact branch update.
    let args = [
        "push",
        "--dry-run",
        "--no-follow-tags",
        "--recurse-submodules=no",
        "--",
        remote,
        &refspec,
    ];
    let out = if remote == "." {
        git::command::run_timeout(dir, &args, timeout)
    } else {
        let mirror_key = format!("remote.{remote}.mirror");
        git::command::run_timeout_with_config(
            dir,
            &[(mirror_key.as_str(), "false")],
            &args,
            timeout,
        )
    };
    if out.ok() {
        return PushAccess::Writable;
    }
    if permission_refused(&out) {
        return PushAccess::Readonly;
    }
    PushAccess::Unknown
}

/// Recognize only unambiguous server refusals. Authentication, connectivity, and
/// non-fast-forward failures are recoverable states and must not become Readonly.
pub fn permission_refused(out: &git::output::Out) -> bool {
    const PHRASES: [&str; 5] = [
        "not allowed to push",
        "not allowed to write",
        "write access to repository not granted",
        "returned error: 403",
        "403 forbidden",
    ];
    let text = format!("{}\n{}", out.stdout, out.stderr).to_lowercase();
    // Every rule here is line-scoped, for one reason: a push prints the server's whole
    // conversation, so unrelated sentences share this text and reading it as one blob
    // combines statements that were never about each other.
    //
    // A protected branch is a refusal about **this ref**, not about this person — the same
    // account usually pushes every other branch of the same repository. GitLab spells it
    // "You are not allowed to push code to protected branches on this project", which
    // contains the first phrase below word for word, so a refusal line naming a protected
    // branch is not evidence about the clone. Scoped to that line, because a genuine
    // repository-wide refusal often arrives with a hint about protected branches further
    // down, and swallowing it would leave the clone unmarked — the opposite mistake, and
    // just as silent.
    //
    // "protected branch" also covers GitLab's plural and both of GitHub's GH006 lines,
    // which reach no phrase below on their own and are pinned as negatives so they stay
    // that way.
    text.lines().any(|line| {
        !line.contains("protected branch")
            && (PHRASES.iter().any(|p| line.contains(p))
                // Both halves on one line, so an unrelated hook or proxy message cannot
                // supply the second one.
                || (line.contains("permission to") && line.contains("denied")))
    })
}

/// Persist a changed answer about `remote`; write failures simply leave it eligible for the
/// next probe.
///
/// `repo.push_access` is the verdict of the upstream's remote only, so it can say "nothing
/// changed" for that remote alone. An answer about any other remote is written regardless:
/// skipping it on the strength of a different remote's verdict is exactly the confusion the
/// per-remote record exists to end.
pub fn remember(dir: &Path, repo: &Repo, remote: &str, found: PushAccess) {
    if !PushAccess::recordable(remote)
        || (remote == repo.upstream_remote && found == repo.push_access)
    {
        return;
    }
    write(dir, remote, found);
}

/// Record or clear a manual mark for the remote the current branch tracks — the one a batch
/// push would target, and the one the row's `push_access` reports.
pub fn set(repo: &Repo, access: PushAccess) -> OpResult {
    if !PushAccess::recordable(&repo.upstream_remote) {
        return res(
            repo,
            Status::Manual,
            format!(
                "{} tracks no remote branch, so there is no push destination to record access for — set an upstream first",
                repo.branch
            ),
        );
    }
    let out = write(Path::new(&repo.path), &repo.upstream_remote, access);
    // --unset-all exits 5 when the key was not there to begin with. For "make it absent"
    // that is the desired state already, not a failure.
    if !out.ok() && !(access == PushAccess::Unknown && out.code == 5) {
        return res(
            repo,
            Status::Failed,
            format!("couldn't record push access: {}", out.err_reason()),
        );
    }
    res(
        repo,
        Status::Marked,
        match access {
            PushAccess::Readonly => "Marked read-only — batch pushes will leave it alone",
            PushAccess::Writable => "Marked writable — batch pushes include it",
            PushAccess::Unknown => "Push access cleared — the next fetch will settle it",
        },
    )
}

/// Replace or remove every value so hand-edited duplicate keys cannot survive. `remote` must
/// be `PushAccess::recordable`.
///
/// The per-clone record of earlier versions goes too: left in place in a one-remote clone it
/// would speak for this remote again the moment its own record was cleared.
fn write(dir: &Path, remote: &str, access: PushAccess) -> git::output::Out {
    let key = PushAccess::config_key(remote);
    let out = match access {
        // Unknown is represented by an absent key.
        PushAccess::Unknown => git::command::run(dir, &["config", "--local", "--unset-all", &key]),
        _ => git::command::run(
            dir,
            &["config", "--local", "--replace-all", &key, access.as_str()],
        ),
    };
    if out.ok() || (access == PushAccess::Unknown && out.code == 5) {
        // Exit 5 again means it was already absent, which is the goal.
        let _ = git::command::run(
            dir,
            &[
                "config",
                "--local",
                "--unset-all",
                PushAccess::LEGACY_CONFIG_KEY,
            ],
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(stderr: &str) -> git::output::Out {
        git::output::Out {
            code: 1,
            stdout: String::new(),
            stderr: stderr.to_string(),
            timed_out: false,
        }
    }

    /// A real clone to write config into, named after the calling test so two tests in one
    /// run cannot share a tree.
    fn scratch_clone(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("gitdash-access-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(git::command::run(&d, &["init", "-q"]).ok(), "git init");
        d
    }

    /// What a push would do with this output: classify, then record if refused. These two
    /// lines are `transfer::push`'s, and running them here is what lets the tests below
    /// assert about the clone rather than about the predicate.
    fn record_as_push_would(dir: &Path, out: &git::output::Out) {
        if permission_refused(out) {
            remember(
                dir,
                &tracking(dir, "origin"),
                "origin",
                PushAccess::Readonly,
            );
        }
    }

    /// The scanned row of a clone whose current branch tracks `remote`, with nothing recorded.
    fn tracking(dir: &Path, remote: &str) -> Repo {
        Repo {
            path: dir.display().to_string(),
            branch: "main".to_string(),
            upstream_remote: remote.to_string(),
            ..Repo::default()
        }
    }

    fn config(dir: &Path, key: &str) -> Option<String> {
        let out = git::command::run(dir, &["config", "--local", "--get", key]);
        out.ok().then(|| out.stdout.trim().to_string())
    }

    fn recorded(dir: &Path) -> Option<String> {
        config(dir, &PushAccess::config_key("origin"))
    }

    #[test]
    fn recognizes_supported_permission_refusals_from_either_stream() {
        for message in [
            "remote: Permission to owner/repo.git denied to user.",
            "ERROR: Permission to owner/repo.git denied to user.",
            "remote: You are not allowed to push code to this project.",
            "remote: You are not allowed to write to this repository.",
            "remote: Write access to repository not granted.",
            "remote: The requested URL returned error: 403",
            "remote: 403 Forbidden",
        ] {
            assert!(permission_refused(&failed(message)), "{message}");
        }
        let out = git::output::Out {
            code: 1,
            stdout: "remote: You are not allowed to push code to this project.".into(),
            stderr: String::new(),
            timed_out: false,
        };
        assert!(permission_refused(&out));
    }

    #[test]
    fn recoverable_and_unrelated_failures_do_not_become_readonly() {
        for message in [
            "fatal: Authentication failed for 'https://github.com/owner/repo.git/'",
            "git@github.com: Permission denied (publickey).",
            "fatal: unable to access '...': Could not resolve host: github.com",
            "ssh: connect to host github.com port 22: Operation timed out",
            "",
            " ! [rejected] main -> main (fetch first)",
            "remote: permission to publish is granted\nremote: request denied by branch protection",
        ] {
            assert!(!permission_refused(&failed(message)), "{message}");
        }
    }

    /// The exact sentences the servers send, not paraphrases of them.
    ///
    /// The negative case above was written from memory and reads "request denied by branch
    /// protection", which happens to trip none of the phrases. GitLab's real wording does:
    /// it contains "not allowed to push" verbatim. A branch nobody may push is not a
    /// repository nobody may push, and recording one as the other is permanent.
    #[test]
    fn a_protected_branch_refusal_is_about_the_ref_and_never_marks_the_clone_readonly() {
        // Through the write, not only the predicate: the name promises something about the
        // clone, and the clone is what a wrong answer here damages permanently.
        let dir = scratch_clone("protected");
        for message in [
            // GitLab, verbatim
            "remote: GitLab: You are not allowed to push code to protected branches on this project.",
            // GitHub, verbatim
            "remote: error: GH006: Protected branch update failed for refs/heads/main.\nremote: error: Cannot force-push to a protected branch",
            // Bitbucket's wording for the same situation
            "remote: You are not allowed to write to protected branch 'main'.",
        ] {
            record_as_push_would(&dir, &failed(message));
            assert_eq!(
                recorded(&dir),
                None,
                "a protected branch must leave the clone unmarked: {message}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_repository_wide_refusal_does_mark_the_clone_and_the_value_is_the_wire_spelling() {
        // The other half of the pair above. Without it, a recognizer that answered `false`
        // to everything would pass every protected-branch case.
        let dir = scratch_clone("refused");
        record_as_push_would(
            &dir,
            &failed("remote: You are not allowed to push code to this project."),
        );
        assert_eq!(
            recorded(&dir).as_deref(),
            Some(PushAccess::Readonly.as_str())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The guard must not become a way to talk the engine out of a real refusal.
    ///
    /// A push prints the server's whole conversation, and a repository-wide refusal often
    /// arrives with a hint about protected branches somewhere below it. Read as one blob,
    /// that hint cancelled the refusal and the clone was never marked — the opposite of the
    /// mistake the guard exists to prevent, and just as permanent, since nothing revisits a
    /// clone that has no answer on record.
    #[test]
    fn a_hint_about_protected_branches_does_not_cancel_a_repository_wide_refusal() {
        assert!(
            permission_refused(&failed(
                "remote: You are not allowed to push code to this project."
            )),
            "an ordinary refusal is unchanged by the guard"
        );
        assert!(
            permission_refused(&failed(
                "remote: Permission to owner/repo.git denied to user.\nremote: hint: main is a protected branch"
            )),
            "the refusal line decides; a hint on another line is about a different subject"
        );
    }

    /// A verdict belongs to the remote it was learned from, and the per-clone record of
    /// earlier versions is retired by the first per-remote write rather than left to shadow it.
    #[test]
    fn a_verdict_is_recorded_against_its_own_remote_and_retires_the_legacy_record() {
        let dir = scratch_clone("per-remote");
        assert!(git::command::run(
            &dir,
            &[
                "config",
                "--local",
                PushAccess::LEGACY_CONFIG_KEY,
                "readonly"
            ]
        )
        .ok());
        let row = tracking(&dir, "origin");

        remember(&dir, &row, "team/ro", PushAccess::Readonly);

        assert_eq!(
            config(&dir, &PushAccess::config_key("team/ro")).as_deref(),
            Some("readonly")
        );
        assert_eq!(
            recorded(&dir),
            None,
            "origin was not the remote that answered"
        );
        assert_eq!(config(&dir, PushAccess::LEGACY_CONFIG_KEY), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An unchanged answer is skipped only for the remote the row's verdict is about.
    #[test]
    fn another_remotes_verdict_never_stands_in_for_this_ones() {
        let dir = scratch_clone("other-remote-verdict");
        let mut row = tracking(&dir, "origin");
        row.push_access = PushAccess::Readonly;

        remember(&dir, &row, "fork", PushAccess::Readonly);
        remember(&dir, &row, "origin", PushAccess::Readonly);

        assert_eq!(
            config(&dir, &PushAccess::config_key("fork")).as_deref(),
            Some("readonly")
        );
        assert_eq!(
            recorded(&dir),
            None,
            "origin's answer was already on record"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clearing_by_hand_also_clears_the_legacy_record_it_would_otherwise_fall_back_to() {
        let dir = scratch_clone("clear-legacy");
        assert!(git::command::run(
            &dir,
            &[
                "config",
                "--local",
                PushAccess::LEGACY_CONFIG_KEY,
                "readonly"
            ]
        )
        .ok());

        let result = set(&tracking(&dir, "origin"), PushAccess::Unknown);

        assert_eq!(result.status, Status::Marked, "{}", result.message);
        assert_eq!(config(&dir, PushAccess::LEGACY_CONFIG_KEY), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_branch_without_a_remote_upstream_has_no_destination_to_mark() {
        let dir = scratch_clone("no-upstream-mark");
        for remote in ["", "."] {
            let result = set(&tracking(&dir, remote), PushAccess::Readonly);

            assert_eq!(result.status, Status::Manual, "{remote:?}");
            assert!(result.message.contains("tracks no remote branch"));
        }
        assert_eq!(config(&dir, PushAccess::LEGACY_CONFIG_KEY), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
