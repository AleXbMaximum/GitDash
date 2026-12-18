//! The actions on a commit, a branch or a tag in the graph: what each menu offers, and the question
//! each one asks before it runs.
//!
//! Every action that changes the repository acts on exactly one repository and asks first; the
//! question names the exact commit or branch, and its message is the only evidence the user has
//! before the press.

use super::graph::{short_sha, DrawnRow, RefBadge, RefKind};
use crate::dialog::{Choice, Confirmation, Field, Prompt, PromptAction};
use crate::repository::branches;
use gitdash_core::{Repo, ResetMode};
use serde::{Deserialize, Serialize};
use specta::Type;

/// One line of a menu, finished.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct MenuItem {
    /// Which action this is, whatever its label says.
    pub action: MenuAction,
    pub label: String,
    /// Said on hover.
    pub title: Option<String>,
    pub enabled: bool,
    pub danger: bool,
    /// A divider is drawn above it.
    pub divider: bool,
    pub effect: MenuEffect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum MenuAction {
    Toggle,
    Branch,
    Tag,
    Checkout,
    CherryPick,
    Revert,
    Merge,
    Rebase,
    Reset,
    Rename,
    Publish,
    Delete,
    DeleteRemote,
    Archive,
    CopyName,
    CopyHash,
    CopySubject,
}

/// What choosing an item does in the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MenuEffect {
    /// The client is told which item, by its place in the menu.
    Choose,
    /// Copied by the window; nothing else happens.
    Copy { text: String },
    /// The window asks where to write it, then sends that path. The save dialog is the
    /// confirmation: nothing in the repository changes.
    Archive {
        path: String,
        reference: String,
        suggested: String,
    },
}

/// What the client does for an item whose effect is `Choose`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Expand the commit, or collapse it.
    Toggle(String),
    /// Switch to the branch, the way the branch chip does.
    Checkout(String),
    Ask(Ask),
}

/// A question about one commit, branch or tag. Each names what the request will carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Branch {
        sha: String,
    },
    Tag {
        sha: String,
    },
    /// A commit or a tag name.
    CheckoutCommit {
        target: String,
    },
    DeleteTag {
        name: String,
    },
    Pick {
        sha: String,
    },
    Revert {
        sha: String,
    },
    Merge {
        target: String,
        label: String,
    },
    Rebase {
        target: String,
        label: String,
    },
    Reset {
        sha: String,
    },
    Rename {
        name: String,
    },
    Publish {
        name: String,
        oid: String,
    },
    DeleteRemote {
        name: String,
        oid: String,
    },
    Delete {
        name: String,
    },
}

/// A menu's items, each with what choosing it does; `None` for one the window handles alone.
pub type Items = Vec<(MenuItem, Option<Act>)>;

struct Menu(Items);

impl Menu {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn item(
        &mut self,
        action: MenuAction,
        label: String,
        enabled: bool,
        act: Act,
    ) -> &mut MenuItem {
        self.0.push((
            MenuItem {
                action,
                label,
                title: None,
                enabled,
                danger: false,
                divider: false,
                effect: MenuEffect::Choose,
            },
            Some(act),
        ));
        &mut self.0.last_mut().expect("just pushed").0
    }

    fn effect(
        &mut self,
        action: MenuAction,
        label: String,
        enabled: bool,
        effect: MenuEffect,
    ) -> &mut MenuItem {
        self.0.push((
            MenuItem {
                action,
                label,
                title: None,
                enabled,
                danger: false,
                divider: false,
                effect,
            },
            None,
        ));
        &mut self.0.last_mut().expect("just pushed").0
    }

    fn divider(&mut self) {
        if let Some((item, _)) = self.0.last_mut() {
            item.divider = true;
        }
    }

    fn finish(self) -> Items {
        // A divider is kept on the item before it while building; it is drawn above the next one.
        let mut items = self.0;
        let mut above = false;
        for (item, _) in &mut items {
            std::mem::swap(&mut item.divider, &mut above);
        }
        items
    }
}

trait Titled {
    fn titled(&mut self, title: impl Into<String>) -> &mut Self;
    fn danger(&mut self) -> &mut Self;
}

impl Titled for MenuItem {
    fn titled(&mut self, title: impl Into<String>) -> &mut Self {
        self.title = Some(title.into());
        self
    }

    fn danger(&mut self) -> &mut Self {
        self.danger = true;
        self
    }
}

/// A filename the archive save dialog starts from: the repository's leaf and the ref, with the
/// separators a branch name may carry flattened out of filename territory.
pub fn archive_name(repo: &Repo, ref_like: &str) -> String {
    let leaf = repo
        .rel
        .rsplit('/')
        .next()
        .filter(|leaf| !leaf.is_empty())
        .unwrap_or("repository");
    let mut flat = String::new();
    let mut in_run = false;
    for character in ref_like.chars() {
        if character == '/' || character == ':' || character.is_whitespace() {
            if !in_run {
                flat.push('-');
            }
            in_run = true;
        } else {
            flat.push(character);
            in_run = false;
        }
    }
    format!("{leaf}-{flat}.zip")
}

fn archive(repo: &Repo, reference: &str, named: &str) -> MenuEffect {
    MenuEffect::Archive {
        path: repo.path.clone(),
        reference: reference.to_string(),
        suggested: archive_name(repo, named),
    }
}

/// The menu of a commit row.
pub fn commit_menu(repo: &Repo, row: &DrawnRow, idle: bool, expanded: bool) -> Items {
    let (sha, short, branch) = (&row.sha, &row.short, &repo.branch);
    let ask = |ask: Ask| Act::Ask(ask);
    let mut menu = Menu::new();
    let toggle = if expanded {
        "Collapse"
    } else {
        "Show what changed"
    };
    menu.item(
        MenuAction::Toggle,
        toggle.to_string(),
        true,
        Act::Toggle(sha.clone()),
    );
    menu.divider();
    let at = || sha.clone();
    menu.item(
        MenuAction::Branch,
        format!("Create branch at {short}…"),
        idle,
        ask(Ask::Branch { sha: at() }),
    );
    menu.item(
        MenuAction::Tag,
        format!("Tag {short}…"),
        idle,
        ask(Ask::Tag { sha: at() }),
    );
    menu.item(
        MenuAction::Checkout,
        format!("Checkout {short} (detached)…"),
        idle,
        ask(Ask::CheckoutCommit { target: at() }),
    )
    .titled("Detached HEAD at this commit — no branch moves");
    menu.divider();
    // Picking the commit HEAD sits on onto itself only makes an empty duplicate.
    menu.item(
        MenuAction::CherryPick,
        format!("Cherry-pick onto {branch}…"),
        !row.head && idle,
        ask(Ask::Pick { sha: at() }),
    );
    menu.item(
        MenuAction::Revert,
        format!("Revert {short}…"),
        idle,
        ask(Ask::Revert { sha: at() }),
    );
    menu.divider();
    let label = short.clone();
    menu.item(
        MenuAction::Merge,
        format!("Merge {short} into {branch}…"),
        !row.head && idle,
        ask(Ask::Merge {
            target: at(),
            label: label.clone(),
        }),
    );
    menu.item(
        MenuAction::Rebase,
        format!("Rebase {branch} onto {short}…"),
        !row.head && idle,
        ask(Ask::Rebase {
            target: at(),
            label,
        }),
    );
    menu.item(
        MenuAction::Reset,
        format!("Reset {branch} to {short}…"),
        idle,
        ask(Ask::Reset { sha: at() }),
    )
    .danger();
    menu.divider();
    menu.effect(
        MenuAction::Archive,
        format!("Archive {short}…"),
        idle,
        archive(repo, sha, short),
    )
    .titled("Write the tracked files at this commit into a zip or tar file");
    menu.effect(
        MenuAction::CopyHash,
        "Copy commit hash".to_string(),
        true,
        MenuEffect::Copy { text: sha.clone() },
    );
    menu.effect(
        MenuAction::CopySubject,
        "Copy commit subject".to_string(),
        true,
        MenuEffect::Copy {
            text: row.subject.clone(),
        },
    );
    menu.finish()
}

/// The menu of a branch badge. `oid` is the commit the badge sits on; `head` is whether HEAD is
/// there too.
pub fn branch_menu(repo: &Repo, badge: &RefBadge, oid: &str, head: bool, idle: bool) -> Items {
    let (name, label, branch) = (&badge.name, &badge.label, &repo.branch);
    let local = badge.kind != RefKind::Remote;
    let current = badge.current;
    // The badge spells a remote ref `origin/x`, which no work tree can hold; the busy list names
    // local branches, so the leaf is what is compared.
    let busy = local && branches::is_busy(repo, label);
    let ask = |ask: Ask| Act::Ask(ask);
    let mut menu = Menu::new();
    let checkout = menu.item(
        MenuAction::Checkout,
        format!("Checkout {label}"),
        !current && !busy && idle,
        Act::Checkout(name.clone()),
    );
    if busy {
        checkout.titled(branches::busy_help(label));
    } else if !local {
        checkout.titled("Switching to a remote branch creates a local branch tracking it");
    }
    menu.divider();
    // Merging the branch HEAD already sits on into itself only says "up to date".
    menu.item(
        MenuAction::Merge,
        format!("Merge {label} into {branch}…"),
        !current && !head && idle,
        ask(Ask::Merge {
            target: name.clone(),
            label: label.clone(),
        }),
    );
    menu.item(
        MenuAction::Rebase,
        format!("Rebase {branch} onto {label}…"),
        !current && idle,
        ask(Ask::Rebase {
            target: name.clone(),
            label: label.clone(),
        }),
    );
    menu.divider();
    if local {
        menu.item(
            MenuAction::Rename,
            format!("Rename {label}…"),
            idle,
            ask(Ask::Rename { name: name.clone() }),
        )
        .titled("git branch -m — history and upstream configuration ride along");
        menu.item(
            MenuAction::Publish,
            format!("Publish {label}…"),
            idle,
            ask(Ask::Publish {
                name: name.clone(),
                oid: oid.to_string(),
            }),
        )
        .titled(
            "First push of this branch: git push -u sets it to track the new remote branch. \
             Refused if it already tracks one.",
        );
        let delete = menu.item(
            MenuAction::Delete,
            format!("Delete {label}…"),
            !current && idle,
            ask(Ask::Delete { name: name.clone() }),
        );
        delete.danger();
        if current {
            delete.titled("The checked-out branch cannot be deleted");
        }
    } else {
        menu.item(
            MenuAction::DeleteRemote,
            format!("Delete {label} from the remote…"),
            idle,
            ask(Ask::DeleteRemote {
                name: name.clone(),
                oid: oid.to_string(),
            }),
        )
        .danger()
        .titled("git push --delete on the remote itself — local branches are untouched");
    }
    menu.divider();
    menu.effect(
        MenuAction::Archive,
        format!("Archive {label}…"),
        idle,
        archive(repo, name, label),
    )
    .titled("Write the tracked files at this branch's tip into a zip or tar file");
    menu.effect(
        MenuAction::CopyName,
        "Copy branch name".to_string(),
        true,
        MenuEffect::Copy { text: name.clone() },
    );
    menu.finish()
}

/// The menu of a tag badge: look at it, archive it, delete it, copy it. Pushing a tag stays out:
/// push is `--no-follow-tags` everywhere, and a tag that must reach the remote is a deliberate
/// terminal moment, not a badge click.
pub fn tag_menu(repo: &Repo, badge: &RefBadge, idle: bool) -> Items {
    let label = &badge.label;
    let mut menu = Menu::new();
    menu.item(
        MenuAction::Checkout,
        format!("Checkout {label} (detached)…"),
        idle,
        Act::Ask(Ask::CheckoutCommit {
            target: label.clone(),
        }),
    )
    .titled("Detached HEAD at the tagged commit — no branch moves");
    menu.effect(
        MenuAction::Archive,
        format!("Archive {label}…"),
        idle,
        archive(repo, label, label),
    )
    .titled("Write the tracked files at the tagged commit into a zip or tar file");
    menu.divider();
    menu.item(
        MenuAction::Delete,
        format!("Delete {label}…"),
        idle,
        Act::Ask(Ask::DeleteTag {
            name: label.clone(),
        }),
    )
    .danger()
    .titled("Local only — a tag already pushed stays on the remote");
    menu.divider();
    menu.effect(
        MenuAction::CopyName,
        "Copy tag name".to_string(),
        true,
        MenuEffect::Copy {
            text: label.clone(),
        },
    );
    menu.finish()
}

/// The menu of a badge, by its kind.
pub fn ref_menu(repo: &Repo, badge: &RefBadge, oid: &str, head: bool, idle: bool) -> Items {
    match badge.kind {
        RefKind::Tag => tag_menu(repo, badge, idle),
        RefKind::Local | RefKind::Remote => branch_menu(repo, badge, oid, head, idle),
    }
}

/// A Create and a Create-and-switch, in the order drawn. The last is the default.
pub const CREATE_AND_SWITCH: u32 = 0;

fn create_actions() -> Vec<PromptAction> {
    vec![
        PromptAction::new("Create and switch"),
        PromptAction::new("Create branch"),
    ]
}

pub fn branch_at(sha: &str) -> Prompt {
    Prompt {
        title: format!("Create a branch at {}?", short_sha(sha)),
        message: "The branch is created at this commit. Create leaves your checkout alone; Create \
                  and switch checks the new branch out (git refuses if uncommitted work is in the \
                  way)."
            .to_string(),
        fields: vec![Field::required("branch name", "")],
        actions: create_actions(),
    }
}

/// A branch at the repository's current commit, from the chip that owns switching.
pub fn new_branch(repo: &Repo) -> Prompt {
    Prompt {
        title: format!("Create a branch on {}?", repo.rel),
        message: format!(
            "The branch starts at {}'s current commit. Create leaves your checkout alone; Create \
             and switch checks it out (git refuses if uncommitted work is in the way).",
            repo.branch
        ),
        fields: vec![Field::required("branch name", "")],
        actions: create_actions(),
    }
}

/// Name, then an optional message, which decides whether the tag becomes an annotated object.
pub fn tag(sha: &str) -> Prompt {
    Prompt {
        title: format!("Tag {}?", short_sha(sha)),
        message: "A tag at this commit. With a message it becomes an annotated tag object (author \
                  and date included); left empty it stays a lightweight ref. Either stays local \
                  until pushed."
            .to_string(),
        fields: vec![
            Field {
                label: Some("Tag name".to_string()),
                ..Field::required("tag name", "")
            },
            Field {
                label: Some("Tag message (optional)".to_string()),
                placeholder: "Message (optional — makes the tag annotated)".to_string(),
                initial: String::new(),
                required: false,
            },
        ],
        actions: vec![PromptAction::new("Create tag")],
    }
}

pub fn checkout_commit(target: &str) -> Confirmation {
    Confirmation::one(
        format!("Check out {} (detached)?", short_sha(target)),
        "HEAD detaches at this commit so you can look around and build — no branch moves, and git \
         still refuses to overwrite uncommitted work.\n\nSwitch to any branch to leave. Commits \
         made while detached survive only in the reflog once you do, so create a branch first if \
         they are to keep."
            .to_string(),
        "Detach here",
        false,
    )
}

pub fn delete_tag(name: &str) -> Confirmation {
    Confirmation::one(
        format!("Delete tag {name}?"),
        "Deletes the local tag only — a tag already pushed stays on the remote. The commit it \
         pointed at is untouched."
            .to_string(),
        "Delete tag",
        true,
    )
}

pub fn pick(sha: &str, branch: &str) -> Confirmation {
    Confirmation::one(
        format!("Cherry-pick {}?", short_sha(sha)),
        format!(
            "Applies that commit's changes as a new commit on {branch}. A conflict stops the \
             operation with the files left for you to resolve and the way out spelled out in the \
             result."
        ),
        "Cherry-pick",
        false,
    )
}

pub fn revert(sha: &str, branch: &str) -> Confirmation {
    let short = short_sha(sha);
    Confirmation::one(
        format!("Revert {short}?"),
        format!(
            "Adds a new commit on {branch} that undoes {short}. Nothing already pushed is \
             rewritten. A conflict stops with the files left for you and the way out in the result."
        ),
        "Revert",
        false,
    )
}

pub fn merge(label: &str, branch: &str) -> Confirmation {
    Confirmation::one(
        format!("Merge {label} into {branch}?"),
        "May create a merge commit; --force is never used and the remote is not touched. A \
         conflict stops with the files left for you — resolve and commit, or git merge --abort."
            .to_string(),
        "Merge",
        false,
    )
}

pub fn rebase(label: &str, branch: &str) -> Confirmation {
    Confirmation::one(
        format!("Rebase {branch} onto {label}?"),
        format!(
            "Replays {branch}'s commits on top of {label}. This rewrites {branch}'s local history \
             — commits already pushed get new shas, and the next push may be refused. A conflict \
             stops with git rebase --continue / --abort as the ways out."
        ),
        "Rebase",
        false,
    )
}

/// The modes in the order drawn; an answer names one by its place.
pub const RESET_MODES: [ResetMode; 3] = [ResetMode::Soft, ResetMode::Mixed, ResetMode::Hard];

pub fn reset(sha: &str, branch: &str) -> Confirmation {
    let choice = |label: &str, danger| Choice {
        label: label.to_string(),
        danger,
    };
    Confirmation {
        title: format!("Reset {branch} to {}?", short_sha(sha)),
        message: "Moves the branch pointer; the previous position is kept as ORIG_HEAD.\n\nSoft — \
                  keep the index and every file as it is\nMixed — keep the files, unstage \
                  everything (git's default)\nHard — make the working tree match the commit, \
                  discarding uncommitted changes for good"
            .to_string(),
        actions: vec![
            choice("Soft", false),
            choice("Mixed", false),
            choice("Hard (discard changes)", true),
        ],
        no_default: false,
        dismiss: "Cancel".to_string(),
    }
}

pub fn rename(name: &str) -> Prompt {
    Prompt::one(
        format!("Rename branch {name}?"),
        "The branch keeps its history and its upstream configuration. A remote branch, if any, \
         keeps its old name — publishing the new name is a separate push."
            .to_string(),
        "new name",
        "Rename",
        name,
    )
}

/// Where a first publication may go: the remote, `None` with only one to choose from, and the
/// remote branch's tip as the repository last read it, `None` when there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub remote: Option<String>,
    pub expected: Option<String>,
}

/// The confirmation shared by every door to a branch's first publication, and the destination
/// each of its actions stands for. With several remotes it offers one per destination, so the
/// engine's refusal to guess becomes a question rather than a dead end.
pub fn publish(repo: &Repo, branch: &str, local_oid: &str) -> (Confirmation, Vec<Destination>) {
    let tip = |remote: &str| {
        let name = format!("{remote}/{branch}");
        repo.remote_branch_tips
            .iter()
            .find(|tip| tip.name == name)
            .map(|tip| tip.oid.clone())
            .filter(|oid| !oid.is_empty())
    };
    let expectation = |oid: &Option<String>| match oid {
        Some(oid) => format!("at {oid}"),
        None => "absent".to_string(),
    };
    let several = repo.remotes.len() > 1;
    let mut message = format!(
        "Publishes local commit {local_oid} as {branch} and, after the exact push is verified, \
         sets its upstream.\n\n"
    );
    let (actions, destinations) = if several {
        message.push_str("Choose the reviewed destination:");
        let mut actions = Vec::new();
        let mut destinations = Vec::new();
        for remote in &repo.remotes {
            let expected = tip(remote);
            message.push_str(&format!(
                "\n• {remote}/{branch} — {}",
                expectation(&expected)
            ));
            actions.push(Choice {
                label: format!("Publish branch to {remote}"),
                danger: false,
            });
            destinations.push(Destination {
                remote: Some(remote.clone()),
                expected,
            });
        }
        (actions, destinations)
    } else {
        let only = repo.remotes.first();
        let expected = only.and_then(|remote| tip(remote));
        let shown = only.map_or("the configured remote", String::as_str);
        message.push_str(&format!(
            "The destination {shown}/{branch} is expected to be {}.",
            expectation(&expected)
        ));
        let action = Choice {
            label: "Publish branch".to_string(),
            danger: false,
        };
        // One remote is named by nothing: the engine takes the only one there is.
        (
            vec![action],
            vec![Destination {
                remote: None,
                expected,
            }],
        )
    };
    message.push_str(
        "\n\nGitDash re-reads the server and uses an exact expected-old lease. A moved or newly \
         created remote branch is retained and the publish stops.",
    );
    let confirmation = Confirmation {
        title: format!("Publish branch {branch}?"),
        message,
        actions,
        // Peer destinations have no implicit Enter choice; the single destination does.
        no_default: several,
        dismiss: "Cancel".to_string(),
    };
    (confirmation, destinations)
}

pub fn delete_remote(name: &str, oid: &str) -> Confirmation {
    Confirmation::one(
        format!("Delete {name} at {} from the remote?", short_sha(oid)),
        format!(
            "Deletes only the remote branch while it still points at {oid}. Local branches are \
             untouched. GitDash re-reads the server and uses an exact expected-old lease, so a \
             branch moved after this confirmation is retained."
        ),
        "Delete remote branch",
        true,
    )
}

/// Delete, then the separate, spelled-out Force delete.
pub const FORCE_DELETE: u32 = 1;

pub fn delete_branch(name: &str) -> Confirmation {
    Confirmation {
        title: format!("Delete branch {name}?"),
        message: format!(
            "Delete refuses if {name} still has commits merged nowhere else. Force delete uses -D \
             and loses those commits for good."
        ),
        actions: vec![
            Choice {
                label: "Delete".to_string(),
                danger: false,
            },
            Choice {
                label: "Force delete".to_string(),
                danger: true,
            },
        ],
        no_default: false,
        dismiss: "Cancel".to_string(),
    }
}

/// The three ways out of a stopped merge, rebase, cherry-pick, revert or `git am`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ResumeStep {
    Continue,
    Skip,
    Abort,
}

impl ResumeStep {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Continue => "continue",
            Self::Skip => "skip",
            Self::Abort => "abort",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Continue => "Continue",
            Self::Skip => "Skip this step",
            Self::Abort => "Abort",
        }
    }
}

/// A merge is one step, so git offers it no `--skip`.
fn can_skip(operation: &str) -> bool {
    operation != "merge"
}

/// How the operation reads in a sentence. `am` is the one whose git spelling needs both an article
/// fix and a word of explanation: nobody meets "am" outside git's own manual.
fn phrase(operation: &str) -> String {
    if operation == "am" {
        "an am (applying patches)".to_string()
    } else {
        format!("a {operation}")
    }
}

/// The banner above Details while an operation is stopped part-way through.
///
/// It names the operation, says how many files are still conflicted, and spells out the exact git
/// command each button runs. Continue stays disabled while anything is unresolved; Abort is the
/// danger button because it throws away the work of the operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Recovery {
    /// Said first, in bold.
    pub headline: String,
    pub detail: String,
    pub buttons: Vec<RecoveryButton>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RecoveryButton {
    pub step: ResumeStep,
    pub label: String,
    pub title: String,
    pub enabled: bool,
    pub primary: bool,
    pub danger: bool,
}

pub fn recovery(repo: &Repo, idle: bool) -> Option<Recovery> {
    let operation = repo.sequencer.as_str();
    if operation.is_empty() {
        return None;
    }
    let conflicts = repo.conflicts.len();
    let resolved = conflicts == 0;
    let detail = if resolved {
        "Nothing is conflicted — continue it, or abort to go back to where it began.".to_string()
    } else {
        format!(
            "{conflicts} file(s) still conflict. Resolve each one and stage it in Changes, then \
             continue."
        )
    };
    let mut buttons = vec![RecoveryButton {
        step: ResumeStep::Continue,
        label: "Continue".to_string(),
        title: if resolved {
            format!("git {operation} --continue")
        } else {
            "Stage every conflicted file first — staging one marks it resolved".to_string()
        },
        enabled: idle && resolved,
        primary: true,
        danger: false,
    }];
    if can_skip(operation) {
        buttons.push(RecoveryButton {
            step: ResumeStep::Skip,
            label: "Skip".to_string(),
            title: format!("git {operation} --skip"),
            enabled: idle,
            primary: false,
            danger: false,
        });
    }
    buttons.push(RecoveryButton {
        step: ResumeStep::Abort,
        label: "Abort".to_string(),
        title: format!("git {operation} --abort"),
        enabled: idle,
        primary: false,
        danger: true,
    });
    Some(Recovery {
        headline: format!("There is {} in progress.", phrase(operation)),
        detail,
        buttons,
    })
}

/// The confirmation before a step, or none when the operation offers no such step.
pub fn resume(operation: &str, step: ResumeStep, conflicts: usize) -> Option<Confirmation> {
    if step == ResumeStep::Skip && !can_skip(operation) {
        return None;
    }
    let command = format!("git {operation} --{}", step.word());
    let message = match step {
        ResumeStep::Continue => format!(
            "Runs {command}. Every conflict is resolved and staged, so the operation carries on \
             from here. If a later step conflicts in its turn it stops again and this banner \
             comes back."
        ),
        ResumeStep::Skip => format!(
            "Runs {command}. The commit being applied right now is dropped — its changes do not \
             land — and the operation moves to the next one.{}",
            if conflicts > 0 {
                format!(" The {conflicts} conflicted file(s) go with it.")
            } else {
                String::new()
            }
        ),
        ResumeStep::Abort => format!(
            "Runs {command}. The repository goes back to where it was before the {operation} \
             started: every commit it had applied is undone, and the conflict resolutions you \
             have made are lost."
        ),
    };
    Some(Confirmation::one(
        format!("{} the {operation}?", step.title()),
        message,
        step.title(),
        step != ResumeStep::Continue,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitdash_core::RemoteBranchTip;

    fn repo() -> Repo {
        Repo {
            path: "/code/a".to_string(),
            rel: "work/a".to_string(),
            branch: "main".to_string(),
            branches: vec!["main".to_string(), "topic".to_string()],
            remotes: vec!["origin".to_string()],
            busy_branches: vec!["topic".to_string()],
            ..Repo::default()
        }
    }

    fn row(head: bool) -> DrawnRow {
        DrawnRow {
            sha: "0123456789012345678901234567890123456789".to_string(),
            short: "0123456".to_string(),
            subject: "subject".to_string(),
            author: String::new(),
            time: String::new(),
            time_hint: String::new(),
            head,
            lane: super::super::graph::Line { lane: 0, color: 0 },
            through: Vec::new(),
            froms: Vec::new(),
            tos: Vec::new(),
            refs: Vec::new(),
            more_refs: Vec::new(),
            more_hint: String::new(),
        }
    }

    fn badge(name: &str, kind: RefKind, current: bool) -> RefBadge {
        RefBadge {
            name: name.to_string(),
            label: name.trim_start_matches("tag: ").to_string(),
            kind,
            current,
        }
    }

    /// Each item as `label`, `!` when disabled, `x` when danger, `|` before it when a divider is.
    fn drawn(items: &[(MenuItem, Option<Act>)]) -> Vec<String> {
        items
            .iter()
            .map(|(item, _)| {
                format!(
                    "{}{}{}{}",
                    if item.divider { "|" } else { "" },
                    item.label,
                    if item.enabled { "" } else { "!" },
                    if item.danger { "x" } else { "" },
                )
            })
            .collect()
    }

    #[test]
    fn menus_keep_their_items_order_and_states() {
        let repo = repo();
        let cases: [(&str, Items, &[&str]); 5] = [
            (
                "a commit off HEAD",
                commit_menu(&repo, &row(false), true, false),
                &[
                    "Show what changed",
                    "|Create branch at 0123456…",
                    "Tag 0123456…",
                    "Checkout 0123456 (detached)…",
                    "|Cherry-pick onto main…",
                    "Revert 0123456…",
                    "|Merge 0123456 into main…",
                    "Rebase main onto 0123456…",
                    "Reset main to 0123456…x",
                    "|Archive 0123456…",
                    "Copy commit hash",
                    "Copy commit subject",
                ],
            ),
            (
                "HEAD's own commit while something runs",
                commit_menu(&repo, &row(true), false, true),
                &[
                    "Collapse",
                    "|Create branch at 0123456…!",
                    "Tag 0123456…!",
                    "Checkout 0123456 (detached)…!",
                    "|Cherry-pick onto main…!",
                    "Revert 0123456…!",
                    "|Merge 0123456 into main…!",
                    "Rebase main onto 0123456…!",
                    "Reset main to 0123456…!x",
                    "|Archive 0123456…!",
                    "Copy commit hash",
                    "Copy commit subject",
                ],
            ),
            (
                "the checked-out branch",
                branch_menu(
                    &repo,
                    &badge("main", RefKind::Local, true),
                    "c0",
                    true,
                    true,
                ),
                &[
                    "Checkout main!",
                    "|Merge main into main…!",
                    "Rebase main onto main…!",
                    "|Rename main…",
                    "Publish main…",
                    "Delete main…!x",
                    "|Archive main…",
                    "Copy branch name",
                ],
            ),
            (
                "a remote branch",
                branch_menu(
                    &repo,
                    &badge("origin/x", RefKind::Remote, false),
                    "c1",
                    false,
                    true,
                ),
                &[
                    "Checkout origin/x",
                    "|Merge origin/x into main…",
                    "Rebase main onto origin/x…",
                    "|Delete origin/x from the remote…x",
                    "|Archive origin/x…",
                    "Copy branch name",
                ],
            ),
            (
                "a tag",
                tag_menu(&repo, &badge("tag: v1", RefKind::Tag, false), true),
                &[
                    "Checkout v1 (detached)…",
                    "Archive v1…",
                    "|Delete v1…x",
                    "|Copy tag name",
                ],
            ),
        ];
        for (name, items, expected) in cases {
            assert_eq!(drawn(&items), expected, "{name}");
        }
    }

    #[test]
    fn a_branch_another_work_tree_holds_says_why_it_cannot_be_checked_out() {
        let items = branch_menu(
            &repo(),
            &badge("topic", RefKind::Local, false),
            "c1",
            false,
            true,
        );
        let (checkout, _) = &items[0];
        assert!(!checkout.enabled);
        assert_eq!(
            checkout.title.as_deref(),
            Some("Another work tree of this repository has topic checked out")
        );
        let remote = branch_menu(
            &repo(),
            &badge("origin/topic", RefKind::Remote, false),
            "c1",
            false,
            true,
        );
        assert!(
            remote[0].0.enabled,
            "a remote ref is never held by a work tree"
        );
    }

    #[test]
    fn archive_names_stay_out_of_filename_territory() {
        let cases = [
            ("work/a", "feature/x y:z", "a-feature-x-y-z.zip"),
            ("a", "a//b", "a-a-b.zip"),
            ("", "HEAD", "repository-HEAD.zip"),
        ];
        for (rel, reference, expected) in cases {
            let repo = Repo {
                rel: rel.to_string(),
                ..Repo::default()
            };
            assert_eq!(
                archive_name(&repo, reference),
                expected,
                "{rel} {reference}"
            );
        }
    }

    #[test]
    fn the_banner_and_its_questions_name_the_operation() {
        let stopped = |operation: &str, conflicts: usize| Repo {
            sequencer: operation.to_string(),
            conflicts: (0..conflicts).map(|n| format!("f{n}")).collect(),
            ..Repo::default()
        };
        let cases = [
            ("am", 0, "There is an am (applying patches) in progress.", "Nothing is conflicted — continue it, or abort to go back to where it began."),
            ("rebase", 2, "There is a rebase in progress.", "2 file(s) still conflict. Resolve each one and stage it in Changes, then continue."),
        ];
        for (operation, conflicts, headline, detail) in cases {
            let banner = recovery(&stopped(operation, conflicts), true).unwrap();
            assert_eq!(
                (banner.headline.as_str(), banner.detail.as_str()),
                (headline, detail)
            );
        }
        assert!(recovery(&stopped("", 0), true).is_none());
        assert!(
            resume("merge", ResumeStep::Skip, 0).is_none(),
            "a merge is one step"
        );
        let skip = resume("rebase", ResumeStep::Skip, 2).unwrap();
        assert_eq!(skip.title, "Skip this step the rebase?");
        assert!(skip
            .message
            .ends_with(" The 2 conflicted file(s) go with it."));
        assert!(skip.actions[0].danger);
        assert!(!resume("rebase", ResumeStep::Continue, 0).unwrap().actions[0].danger);
    }

    #[test]
    fn publishing_names_the_destination_and_what_it_expects_there() {
        let mut repo = repo();
        repo.remote_branch_tips = vec![RemoteBranchTip {
            name: "origin/topic".to_string(),
            oid: "r1".to_string(),
        }];
        let (one, destinations) = publish(&repo, "topic", "l1");
        assert!(one
            .message
            .contains("The destination origin/topic is expected to be at r1."));
        assert!(!one.no_default);
        assert_eq!(
            destinations,
            [Destination {
                remote: None,
                expected: Some("r1".to_string())
            }]
        );

        repo.remotes.clear();
        let (none, _) = publish(&repo, "main", "l1");
        assert!(none
            .message
            .contains("The destination the configured remote/main is expected to be absent."));
    }
}
