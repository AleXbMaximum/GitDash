//! What the commit box says and which of its buttons can work, from the open repository.
//!
//! Amending and undoing rewrite the branch tip, so each is confirmed by naming the exact commit,
//! and the button turns dangerous when that commit is already on the upstream, because the
//! rewrite then makes the branch diverge.

use gitdash_core::{GraphCommit, Repo, RepoDetail};
use serde::Serialize;
use specta::Type;

const MESSAGE_FIRST: &str = "Write a commit message";
const NOTHING: &str = "Nothing to commit";
const ALL_HELP: &str = "git add -A first, then commit — every change, including New files";
const AMEND_HELP: &str = "Replace the last commit instead of adding a new one";
const SIGNOFF_HELP: &str = "Append a Signed-off-by trailer to every commit made here";
const MORE_HELP: &str = "More ways to commit";
const NO_COMMIT_YET: &str = "No commit to undo yet";
const FIRST_COMMIT: &str = "The first commit of a repository has nothing to go back to";
const UNDO_HELP: &str = "Move the branch back one commit; its changes return to the index";
const NOT_PUSHED: &str = "The commit has not been pushed, so only local history changes.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CommitFacts {
    /// Why no commit can be made whatever the message says: nothing is changed, or a conflict
    /// stands.
    pub blocked: Option<String>,
    /// Said of the Commit button while the message is empty.
    pub message_first: String,
    /// What Commit does when it can, in two pieces around the shortcut the interface names.
    pub ready_help: String,
    pub ready_note: String,
    pub more_help: String,
    pub all_help: String,
    pub amend_help: String,
    pub signoff_help: String,
    pub undo_help: String,
    /// Absent when there is no tip to replace.
    pub amend: Option<AmendWords>,
    /// Absent when the tip has no parent to go back to.
    pub undo: Option<UndoWords>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct AmendWords {
    /// What the dialog says when the commit box is empty, and when it holds a message that
    /// replaces the old one. The rest is the same.
    pub keeps_message: Confirm,
    pub replaces_message: Confirm,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct UndoWords {
    /// The commit the branch goes back to, which the intent carries.
    pub parent: String,
    pub confirm: Confirm,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Confirm {
    pub title: String,
    pub message: String,
    pub label: String,
    pub danger: bool,
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// The tip as the engine reports it, before the graph's own mark: the graph follows one line of
/// development at a time, so an old branch checked out beside a busy one can leave HEAD outside
/// the loaded history, and amending and undoing would be off for a reason nothing explains.
fn tip(detail: &RepoDetail) -> Option<&GraphCommit> {
    detail
        .head
        .as_ref()
        .or_else(|| detail.commits.iter().find(|commit| commit.head))
}

/// The inputs `same_list` must compare for this to be unchanged.
pub fn same_inputs(before: (&Repo, &RepoDetail), now: (&Repo, &RepoDetail)) -> bool {
    let (a, b) = (before.0, now.0);
    a.branch == b.branch
        && a.upstream == b.upstream
        && a.ahead == b.ahead
        && before.1.branch == now.1.branch
        && tip(before.1).map(|c| (&c.sha, &c.subject, &c.parents))
            == tip(now.1).map(|c| (&c.sha, &c.subject, &c.parents))
}

pub fn commit_facts(
    repo: &Repo,
    detail: &RepoDetail,
    staged: u32,
    nothing: bool,
    conflicted: u32,
    conflict_help: &str,
) -> CommitFacts {
    let branch = &repo.branch;
    // With an upstream and nothing ahead, the tip is on the remote already.
    let tip_pushed = !repo.upstream.is_empty() && repo.ahead == 0;
    let head = tip(detail)
        .filter(|tip| !tip.sha.is_empty() && !branch.is_empty() && branch == &detail.branch);
    let parent = head.and_then(|head| head.parents.first());
    // A conflicted path has unmerged index state: git refuses the commit, and Commit all would run
    // `git add -A`, which marks every conflict resolved and commits the markers.
    let blocked = if conflicted > 0 {
        Some(conflict_help.to_string())
    } else {
        nothing.then(|| NOTHING.to_string())
    };

    let amend = head.filter(|_| conflicted == 0 && !detail.index_identity.is_empty()).map(|head| {
        let build = |message: &str| Confirm {
            title: format!("Amend {} on {branch}?", short(&head.sha)),
            message: [
                format!(
                    "The last commit — \"{}\" — is replaced by a new commit with the same parent.",
                    head.subject
                ),
                message.to_string(),
                if staged > 0 {
                    format!("The {staged} staged file(s) join the amended commit.")
                } else {
                    "The index is empty, so only the commit itself is rewritten.".to_string()
                },
                if tip_pushed {
                    format!(
                        "This commit is already on {}. After amending, the branch diverges and an ordinary push will be refused.",
                        repo.upstream
                    )
                } else {
                    NOT_PUSHED.to_string()
                },
                "The old commit stays reachable in the reflog.".to_string(),
            ]
            .join("\n"),
            label: if tip_pushed { "Amend pushed commit" } else { "Amend" }.to_string(),
            danger: tip_pushed,
        };
        AmendWords {
            keeps_message: build("Its message is kept."),
            replaces_message: build("The text in the commit box becomes its new message."),
        }
    });

    let undo = head.zip(parent).filter(|_| conflicted == 0).map(|(head, parent)| UndoWords {
        parent: parent.clone(),
        confirm: Confirm {
            title: format!("Undo last commit on {branch}?"),
            message: [
                format!(
                    "{branch} moves back to {}, and the changes from \"{}\" return to the index.",
                    short(parent),
                    head.subject
                ),
                "Nothing in the working tree is touched, and the undone commit stays reachable as ORIG_HEAD."
                    .to_string(),
                if tip_pushed {
                    format!(
                        "This commit is already on {}. After undoing it, the branch falls behind and the next push will be refused.",
                        repo.upstream
                    )
                } else {
                    NOT_PUSHED.to_string()
                },
            ]
            .join("\n"),
            label: if tip_pushed { "Undo pushed commit" } else { "Undo commit" }.to_string(),
            danger: tip_pushed,
        },
    });

    CommitFacts {
        blocked,
        message_first: MESSAGE_FIRST.to_string(),
        ready_help: format!(
            "Commit staged changes on {branch} if there are any; otherwise stage and commit all changes"
        ),
        ready_note: "New files are included only when nothing is staged.".to_string(),
        more_help: MORE_HELP.to_string(),
        all_help: if conflicted > 0 { conflict_help } else { ALL_HELP }.to_string(),
        amend_help: AMEND_HELP.to_string(),
        signoff_help: SIGNOFF_HELP.to_string(),
        undo_help: match (head, parent) {
            (None, _) => NO_COMMIT_YET,
            (_, None) => FIRST_COMMIT,
            _ => UNDO_HELP,
        }
        .to_string(),
        amend,
        undo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str, parents: &[&str]) -> GraphCommit {
        GraphCommit {
            sha: sha.to_string(),
            parents: parents.iter().map(|p| p.to_string()).collect(),
            refs: Vec::new(),
            head: true,
            author: String::new(),
            time: 0,
            subject: "Fix the parser".to_string(),
        }
    }

    fn facts(upstream: &str, ahead: i64, head: Option<GraphCommit>) -> CommitFacts {
        let repo = Repo {
            branch: "main".into(),
            upstream: upstream.into(),
            ahead,
            changed_files: 2,
            ..Repo::default()
        };
        let detail = RepoDetail {
            branch: "main".into(),
            index_identity: "idx".into(),
            head,
            ..RepoDetail::default()
        };
        commit_facts(&repo, &detail, 1, false, 0, "")
    }

    #[test]
    fn a_pushed_tip_makes_both_rewrites_dangerous_and_names_the_upstream() {
        let pushed = facts(
            "origin/main",
            0,
            Some(commit("abcdef0123", &["1234567890"])),
        );
        let amend = pushed.amend.expect("a tip can be amended");
        assert!(amend.keeps_message.danger && amend.keeps_message.label == "Amend pushed commit");
        assert!(amend.keeps_message.title == "Amend abcdef0 on main?");
        assert!(amend
            .replaces_message
            .message
            .contains("already on origin/main"));
        let undo = pushed.undo.expect("a tip with a parent can be undone");
        assert!(undo.confirm.danger && undo.parent == "1234567890");

        let local = facts(
            "origin/main",
            1,
            Some(commit("abcdef0123", &["1234567890"])),
        );
        assert!(!local.amend.expect("amend").keeps_message.danger);
        assert!(!local.undo.expect("undo").confirm.danger);
    }

    #[test]
    fn a_first_commit_can_be_amended_but_not_undone_and_says_why() {
        let first = facts("", 0, Some(commit("abcdef0123", &[])));
        assert!(first.amend.is_some() && first.undo.is_none());
        assert_eq!(first.undo_help, FIRST_COMMIT);
        let none = facts("", 0, None);
        assert!(none.amend.is_none() && none.undo_help == NO_COMMIT_YET);
    }

    #[test]
    fn a_conflict_blocks_the_commit_and_commit_all_with_the_same_words() {
        let repo = Repo {
            changed_files: 3,
            ..Repo::default()
        };
        let blocked = commit_facts(&repo, &RepoDetail::default(), 0, false, 2, "Resolve first");
        assert_eq!(blocked.blocked.as_deref(), Some("Resolve first"));
        assert!(blocked.all_help == "Resolve first");
        let nothing = commit_facts(&repo, &RepoDetail::default(), 0, true, 0, "");
        assert_eq!(nothing.blocked.as_deref(), Some(NOTHING));
    }
}
