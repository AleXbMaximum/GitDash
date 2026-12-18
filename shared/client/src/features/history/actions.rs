//! What the graph's menus and the stopped-operation banner do: each action on a commit, a branch
//! or a tag asks first, and its answer runs the request the question was written about.
//!
//! The request is built from what the dialog showed and carries the same pins it always has. A
//! repository that changed in between is the engine's to refuse, and its receipt says so.

#[cfg(test)]
mod tests;

use super::OpenMenu;
use crate::api::history::HistoryMenu;
use crate::api::window::DialogKind;
use crate::dialogs::{self, Dialog};
use crate::engine::Call;
use crate::features::repository_catalog::checkout;
use crate::features::repository_catalog::scan;
use crate::operations::run::{self, Subject};
use crate::store::router::{self, FollowUp};
use crate::store::{Ctx, State};
use gitdash_core::{
    Command, HistoryOp, HistoryOpts, HistoryResume, RemoteRefExpectation, Repo, ResetMode,
};
use gitdash_rules::dialog::{Confirmation, Prompt};
use gitdash_rules::history::actions::{self as rules, Act, Ask, Destination, ResumeStep};
use std::path::PathBuf;

fn options() -> HistoryOpts {
    HistoryOpts {
        at: None,
        to: None,
        checkout: false,
        message: None,
        out: None,
        expected_branch: None,
        expected_upstream: None,
        expected_head: None,
        expected_target: None,
        expected_operation: None,
        force: false,
        mode: ResetMode::default(),
    }
}

fn history(operation: HistoryOp, options: HistoryOpts) -> Command {
    Command::History { operation, options }
}

fn subject(repo: &Repo) -> Subject {
    Subject {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
    }
}

/// The checkout a question was written about. The engine stops an operation that would land
/// anywhere else.
#[derive(Clone)]
struct Checkout {
    /// `None` while HEAD is detached.
    branch: Option<String>,
    head: Option<String>,
}

impl Checkout {
    fn of(repo: &Repo, head: &str) -> Self {
        let given = |text: &str| Some(text.to_string()).filter(|text| !text.is_empty());
        Self {
            branch: given(&repo.branch).filter(|branch| branch != "HEAD"),
            head: given(head),
        }
    }

    /// For what lands on the branch, wherever its tip is by now. A detached HEAD has only its
    /// commit to be known by.
    fn branch_or_head(self) -> HistoryOpts {
        HistoryOpts {
            expected_head: self.head.filter(|_| self.branch.is_none()),
            expected_branch: self.branch,
            ..options()
        }
    }

    /// For what would take a commit made since along with it.
    fn exact(self) -> HistoryOpts {
        HistoryOpts {
            expected_branch: self.branch,
            expected_head: self.head,
            ..options()
        }
    }
}

/// The menu as it is drawn now, with what each of its items does.
pub(super) fn menu(state: &State, open: &OpenMenu) -> Option<(HistoryMenu, Vec<Option<Act>>)> {
    let (_, repo) = state.details.opened()?;
    let history = &state.history;
    let row = history
        .sent
        .iter()
        .chain(&history.sent_pinned)
        .find(|row| row.sha == open.sha)?;
    let free = dialogs::is_free(state);
    let entries = match &open.reference {
        None => {
            let expanded = history.expanded.as_ref() == Some(&row.sha);
            rules::commit_menu(repo, row, free, expanded)
        }
        Some(name) => {
            let badge = row
                .refs
                .iter()
                .chain(&row.more_refs)
                .find(|badge| &badge.name == name)?;
            rules::ref_menu(repo, badge, &row.sha, row.head, free)
        }
    };
    let (items, acts) = entries.into_iter().unzip();
    let menu = HistoryMenu {
        sha: open.sha.clone(),
        reference: open.reference.clone(),
        items,
    };
    Some((menu, acts))
}

pub(crate) fn open_menu(ctx: &Ctx, sha: String, reference: Option<String>) {
    ctx.update(|state| {
        state.history.menu = Some(OpenMenu { sha, reference });
        state.history.changed = true;
    });
}

pub(crate) fn close_menu(ctx: &Ctx, sha: String, reference: Option<String>) {
    ctx.update(|state| {
        let history = &mut state.history;
        let this = history
            .menu
            .as_ref()
            .is_some_and(|open| open.sha == sha && open.reference == reference);
        if this {
            history.menu = None;
            history.changed = true;
        }
    });
}

/// Choose an item of the open menu by its place, if it can be chosen now.
pub(crate) fn choose(ctx: &Ctx, index: u32) {
    let chosen = ctx.update(|state| {
        let open = state.history.menu.take()?;
        state.history.changed = true;
        let (menu, acts) = menu(state, &open)?;
        let index = usize::try_from(index).ok()?;
        let enabled = menu.items.get(index).is_some_and(|item| item.enabled);
        let act = acts.into_iter().nth(index).flatten()?;
        let path = state.details.opened()?.1.path.clone();
        enabled.then_some((path, act))
    });
    let Some((path, act)) = chosen else {
        return;
    };
    match act {
        Act::Toggle(sha) => ctx.spawn(super::toggle(ctx.clone(), sha)),
        Act::Checkout(branch) => ctx.spawn(checkout::checkout(ctx.clone(), path, branch)),
        Act::Ask(ask) => ask_about(ctx, ask),
    }
}

fn ask_about(ctx: &Ctx, ask: Ask) {
    dialogs::ask(ctx, |state| {
        let (_, repo) = state.details.opened()?;
        // The HEAD the graph showed, which is the one the question is about.
        let head = state
            .details
            .opened_detail()
            .and_then(|detail| detail.head.as_ref())
            .map_or_else(|| repo.head_oid.clone(), |head| head.sha.clone());
        Some(question(repo, &head, ask))
    });
}

/// The dialog for one action on this repository, and what its answer runs.
fn question(repo: &Repo, head: &str, ask: Ask) -> Dialog {
    let branch = repo.branch.as_str();
    let dialog = match &ask {
        Ask::Publish { name, oid } => return publish(repo, name.clone(), oid.clone()),
        Ask::Branch { sha } => Asked::Prompt(DialogKind::Branch, rules::branch_at(sha)),
        Ask::Tag { sha } => Asked::Prompt(DialogKind::Tag, rules::tag(sha)),
        Ask::Rename { name } => Asked::Prompt(DialogKind::RenameBranch, rules::rename(name)),
        Ask::CheckoutCommit { target } => {
            Asked::Confirm(DialogKind::CheckoutCommit, rules::checkout_commit(target))
        }
        Ask::DeleteTag { name } => Asked::Confirm(DialogKind::DeleteTag, rules::delete_tag(name)),
        Ask::Pick { sha } => Asked::Confirm(DialogKind::CherryPick, rules::pick(sha, branch)),
        Ask::Revert { sha } => Asked::Confirm(DialogKind::Revert, rules::revert(sha, branch)),
        Ask::Merge { label, .. } => Asked::Confirm(DialogKind::Merge, rules::merge(label, branch)),
        Ask::Rebase { label, .. } => {
            Asked::Confirm(DialogKind::Rebase, rules::rebase(label, branch))
        }
        Ask::Reset { sha } => Asked::Confirm(DialogKind::Reset, rules::reset(sha, branch)),
        Ask::DeleteRemote { name, oid } => Asked::Confirm(
            DialogKind::DeleteRemoteBranch,
            rules::delete_remote(name, oid),
        ),
        Ask::Delete { name } => {
            Asked::Confirm(DialogKind::DeleteBranch, rules::delete_branch(name))
        }
    };
    let on = subject(repo);
    let checkout = Checkout::of(repo, head);
    let run = move |ctx: &Ctx, texts: Vec<String>, choice: u32| {
        if let Some(command) = command(ask, texts, choice, checkout) {
            ctx.spawn(change(ctx.clone(), on, command, true));
        }
    };
    let dialog = match dialog {
        Asked::Prompt(kind, prompt) => Dialog::prompt(kind, prompt, run),
        Asked::Confirm(kind, confirmation) => {
            Dialog::choose(kind, confirmation, move |ctx, choice| {
                run(ctx, Vec::new(), choice)
            })
        }
    };
    dialog.when_free()
}

enum Asked {
    Prompt(DialogKind, Prompt),
    Confirm(DialogKind, Confirmation),
}

/// What the answer to the question about `ask` runs: the texts typed and the action pressed.
/// `checkout` is the one the question was asked from.
fn command(ask: Ask, texts: Vec<String>, choice: u32, checkout: Checkout) -> Option<Command> {
    let mut texts = texts.into_iter();
    let (operation, options) = match ask {
        Ask::Branch { sha } => return Some(create_branch(texts.collect(), Some(sha), choice)),
        Ask::Tag { sha } => {
            let name = texts.next()?;
            let message = texts.next().filter(|message| !message.is_empty());
            let options = HistoryOpts {
                at: Some(sha),
                message,
                ..options()
            };
            (HistoryOp::Tag(name), options)
        }
        Ask::CheckoutCommit { target } => (HistoryOp::CheckoutCommit(target), options()),
        Ask::DeleteTag { name } => (HistoryOp::DeleteTag(name), options()),
        Ask::Pick { sha } => (HistoryOp::CherryPick(sha), checkout.branch_or_head()),
        Ask::Revert { sha } => (HistoryOp::Revert(sha), checkout.branch_or_head()),
        Ask::Merge { target, .. } => (HistoryOp::Merge(target), checkout.branch_or_head()),
        Ask::Rebase { target, .. } => (HistoryOp::Rebase(target), checkout.branch_or_head()),
        Ask::Reset { sha } => {
            let options = HistoryOpts {
                mode: *rules::RESET_MODES.get(choice as usize)?,
                ..checkout.exact()
            };
            (HistoryOp::Reset(sha), options)
        }
        Ask::Rename { name } => {
            let options = HistoryOpts {
                to: Some(texts.next()?),
                ..options()
            };
            (HistoryOp::RenameBranch(name), options)
        }
        Ask::Delete { name } => {
            let options = HistoryOpts {
                force: choice == rules::FORCE_DELETE,
                ..options()
            };
            (HistoryOp::DeleteBranch(name), options)
        }
        Ask::DeleteRemote { name, oid } => {
            return Some(Command::DeleteRemoteBranch {
                name,
                expected_remote_oid: oid,
            })
        }
        Ask::Publish { .. } => return None,
    };
    Some(history(operation, options))
}

fn create_branch(texts: Vec<String>, at: Option<String>, choice: u32) -> Command {
    let name = texts.into_iter().next().unwrap_or_default();
    let options = HistoryOpts {
        at,
        checkout: choice == rules::CREATE_AND_SWITCH,
        ..options()
    };
    history(HistoryOp::CreateBranch(name), options)
}

/// One confirmation for every door to a branch's first publication. Each of its actions stands
/// for the destination and the remote tip it showed.
fn publish(repo: &Repo, name: String, local_oid: String) -> Dialog {
    let on = subject(repo);
    let (question, destinations) = rules::publish(repo, &name, &local_oid);
    Dialog::choose(DialogKind::Publish, question, move |ctx, choice| {
        let Some(destination) = destinations.into_iter().nth(choice as usize) else {
            return;
        };
        let command = publish_command(name, local_oid, destination);
        ctx.spawn(change(ctx.clone(), on, command, true));
    })
}

fn publish_command(name: String, local_oid: String, destination: Destination) -> Command {
    let expected_remote = match destination.expected {
        Some(oid) => RemoteRefExpectation::Exact(oid),
        None => RemoteRefExpectation::Absent,
    };
    Command::PublishBranch {
        name,
        remote: destination.remote,
        expected_local_oid: local_oid,
        expected_remote,
    }
}

/// The row's door to publishing its checked-out branch at the commit the row shows.
pub(crate) fn ask_publish(ctx: &Ctx, path: String) {
    dialogs::ask(ctx, |state| {
        let repo = state.catalog.repo(&path)?;
        let dialog = publish(repo, repo.branch.clone(), repo.head_oid.clone());
        Some(dialog.when_free())
    });
}

/// A branch at the repository's current commit, from the chip that owns switching.
pub(crate) fn ask_new_branch(ctx: &Ctx, path: String) {
    dialogs::ask(ctx, |state| {
        let repo = state.catalog.repo(&path)?;
        let on = subject(repo);
        let prompt = rules::new_branch(repo);
        let dialog = Dialog::prompt(DialogKind::NewBranch, prompt, move |ctx, texts, choice| {
            let command = create_branch(texts, None, choice);
            ctx.spawn(change(ctx.clone(), on, command, true));
        });
        Some(dialog.when_free())
    });
}

/// The banner's buttons. The operation the question names goes along as a pin: a dialog left
/// open while the repository moved to another operation, or to none, is refused.
pub(crate) fn ask_resume(ctx: &Ctx, step: ResumeStep) {
    dialogs::ask(ctx, |state| {
        let (_, repo) = state.details.opened()?;
        let offered = rules::recovery(repo, true)?
            .buttons
            .iter()
            .any(|button| button.step == step && button.enabled);
        if !offered {
            return None;
        }
        let operation = repo.sequencer.clone();
        let question = rules::resume(&operation, step, repo.conflicts.len())?;
        let on = subject(repo);
        let dialog = Dialog::confirm(DialogKind::Resume, question, move |ctx| {
            let command = resume_command(step, operation);
            ctx.spawn(change(ctx.clone(), on, command, true));
        });
        Some(dialog.when_free())
    });
}

fn resume_command(step: ResumeStep, operation: String) -> Command {
    let resume = match step {
        ResumeStep::Continue => HistoryResume::Continue,
        ResumeStep::Skip => HistoryResume::Skip,
        ResumeStep::Abort => HistoryResume::Abort,
    };
    let options = HistoryOpts {
        expected_operation: Some(operation),
        ..options()
    };
    history(HistoryOp::Resume(resume), options)
}

/// The save dialog that chose `out` was the confirmation: nothing in the repository changes.
pub(crate) fn archive(ctx: &Ctx, path: &str, reference: String, out: String) {
    let Some(on) = ctx.read(|state| state.catalog.repo(path).map(|repo| subject(repo))) else {
        return;
    };
    ctx.spawn(change(
        ctx.clone(),
        on,
        archive_command(reference, out),
        false,
    ));
}

fn archive_command(reference: String, out: String) -> Command {
    let options = HistoryOpts {
        out: Some(PathBuf::from(out)),
        ..options()
    };
    history(HistoryOp::Archive(reference), options)
}

/// Run one action and hand its receipt to Details. An action that may have changed the repository
/// reads it again, Details included when it still shows it.
async fn change(ctx: Ctx, on: Subject, command: Command, reread: bool) {
    let path = on.path.clone();
    let call = ctx.read(|state| {
        (!state.catalog.is_scanning()).then(|| {
            let request = state.catalog.request(command);
            Call::of(&request.on([path.clone()]))
        })
    });
    if let Some(call) = call {
        if let Ok(run) = run::command(&ctx, on, call, None).await {
            router::follow(&ctx, FollowUp::DetailsReceipt(Box::new(run.receipt))).await;
        }
    }
    if reread {
        router::follow(&ctx, FollowUp::RefreshDetailsOf(vec![path.clone()])).await;
        scan::reprobe(&ctx, vec![path], None).await;
    }
}
