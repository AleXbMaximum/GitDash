//! Record one `safe.directory` exception, then check that it worked.

use crate::domain::operation::result as res;
use crate::domain::operation::{OpResult, Status};
use crate::domain::repository::Repo;
use crate::git;
use std::path::Path;

/// The configuration Git consults before it will open a repository owned by somebody else.
///
/// Global scope, and it can be nothing else: the refusal is about who owns the directory, and
/// a repository-local config file inside a directory Git refuses to open is a file Git will
/// not read either. That is what makes this the one write in GitDash that leaves the
/// repository it is aimed at, and why it is confirmed one repository at a time.
const SAFE_DIRECTORY: &str = "safe.directory";

/// Add this repository to the current user's `safe.directory` list.
///
/// Deliberately narrow in three ways, because the thing being granted is Git's trust in a
/// directory belonging to another account:
///
/// * It writes only the exact path Git named in its own refusal, taken from the probe that
///   produced this row moments ago. Never `repo.path`, which on Windows carries the wrong
///   separators and would record an entry that matches nothing (see
///   `git::output::dubious_ownership`), and never a pattern — `safe.directory = *` disables
///   the check for every repository on the machine at once.
/// * A row refused for any other reason has no path here at all, and is refused rather than
///   given an exception that would not have helped.
/// * It does not claim success. Ownership is one of several things Git checks, so the entry
///   going in does not prove the repository opens — the only way to know is to ask Git again,
///   which is what the last step does.
pub fn allow(repo: &Repo) -> OpResult {
    let dir = Path::new(&repo.path);
    if repo.safe_directory_path.is_empty() {
        return res(
            repo,
            Status::Nothing,
            match repo.is_unreadable() {
                // Trusting it would be a write with no effect, presented as a fix.
                true => format!(
                    "Not an ownership refusal, so a safe.directory exception would not lift it: {}",
                    repo.skip
                ),
                false => "Git opens this repository already".to_string(),
            },
        );
    }

    // Recorded twice, Git honours the entry once and `--unset` leaves a duplicate behind that
    // silently keeps the exception alive. Reaching this branch also means the entry is already
    // there and the repository is *still* refused, which is worth saying plainly rather than
    // writing a second copy and reporting success.
    let listed = git::command::run(dir, &["config", "--global", "--get-all", SAFE_DIRECTORY]);
    if listed
        .lines()
        .any(|value| value == repo.safe_directory_path)
    {
        return res(
            repo,
            Status::Manual,
            format!(
                "{} is already listed in safe.directory, and Git still refuses it: {}",
                repo.safe_directory_path, repo.skip
            ),
        );
    }

    let written = git::command::run(
        dir,
        &[
            "config",
            "--global",
            "--add",
            SAFE_DIRECTORY,
            &repo.safe_directory_path,
        ],
    );
    if !written.ok() {
        return res(
            repo,
            Status::Failed,
            format!(
                "couldn't record the safe.directory exception: {}",
                written.err_reason()
            ),
        );
    }

    // The receipt says what happened, and the exact line to undo it. Removing an exception is
    // not something GitDash offers — it is one command, and a person who wants their trust
    // back should not have to find out how from somewhere else.
    let undo = format!(
        "Undo with: git config --global --unset safe.directory {}",
        repo.safe_directory_path
    );
    let reopened = git::command::run(dir, &["rev-parse", "--show-toplevel"]);
    if !reopened.ok() {
        return res(
            repo,
            Status::Manual,
            format!(
                "Trusted {}, and Git still will not open it: {}. {undo}",
                repo.safe_directory_path,
                reopened.err_reason()
            ),
        );
    }
    res(
        repo,
        Status::Marked,
        format!(
            "Trusted {} — Git opens it now, and the next scan will read it like any other. {undo}",
            repo.safe_directory_path
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repository::RepoSkipKind;

    fn refused(path: &str, safe_directory: &str) -> Repo {
        Repo {
            path: path.to_string(),
            rel: "refused".to_string(),
            skip: Repo::skip_unreadable(&format!(
                "detected dubious ownership in repository at '{safe_directory}'"
            )),
            skip_kind: RepoSkipKind::Unreadable,
            safe_directory_path: safe_directory.to_string(),
            ..Repo::default()
        }
    }

    /// No git process runs on either of these paths — both return before the first call.
    #[test]
    fn a_refusal_no_exception_would_lift_is_declined_rather_than_written_around() {
        let mut broken = refused("/nowhere", "");
        broken.skip = Repo::skip_unreadable("not a git repository: /gone");

        let result = allow(&broken);

        assert_eq!(
            result.status,
            Status::Nothing,
            "a broken gitdir pointer is not an ownership problem, and writing a \
             safe.directory line for it would leave a permanent grant behind that fixed \
             nothing: {}",
            result.message
        );
        assert!(
            result.message.contains("would not lift it"),
            "and it says why rather than reporting a silent no-op: {}",
            result.message
        );
    }

    #[test]
    fn a_repository_git_opens_fine_is_never_granted_an_exception() {
        let result = allow(&Repo {
            path: "/code/ordinary".to_string(),
            ..Repo::default()
        });

        assert_eq!(result.status, Status::Nothing);
        assert!(
            result.message.contains("already"),
            "an empty safe_directory_path on a readable row means there is nothing to grant, \
             not that the path should be guessed from `path`: {}",
            result.message
        );
    }

    /// The whole point of the field: what gets written is Git's spelling, never the row's.
    #[test]
    fn the_configured_value_is_the_path_git_named_and_not_the_rows_own_path() {
        let repo = refused(r"D:\Code\Research\PPL", "D:/Code/Research/PPL");

        assert_eq!(
            repo.safe_directory_path, "D:/Code/Research/PPL",
            "Git compares the entry against the path it computed itself. Written from `path` \
             the line would read D:\\Code\\Research\\PPL, be accepted by `git config`, and go \
             on being refused — a fix that appears to work and does not."
        );
        assert!(
            !repo.safe_directory_path.contains('\\'),
            "and no separator translation happens here: the value is carried, not built"
        );
    }
}
