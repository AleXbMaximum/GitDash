//! Staging, committing and discarding in the repository open in Details.
//!
//! Every action names the repository Details has open when it runs, never one an interface sends,
//! and an action on no paths is not sent at all: the engine reads a discard, stage or unstage of
//! nothing as a plain pull.

pub(crate) mod actions;
pub(crate) mod discard;
pub(crate) mod preview;
#[cfg(test)]
mod tests;

use crate::api::window::DialogKind;
use crate::api::working_tree::{CommitScope, WorkingTreeView};
use crate::engine::Call;
use crate::features::repository_catalog::scan;
use crate::operations::gate::Failure;
use crate::operations::run::{self, CommandRun, Lease, Subject};
use crate::operations::{Holding, LeaseId};
use crate::store::router::{self, FollowUp};
use crate::store::{Ctx, State};
use gitdash_core::{
    Command, CommitOpts, HistoryOp, HistoryOpts, OpResult, Repo, ResetMode, StageOpts, Status,
};
use gitdash_rules::operation::receipt::{Receipt, Tone};
use gitdash_rules::working_tree::discard as rules;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct WorkingTree {
    /// Sticky across repositories and commits: it describes how this person commits. Not saved.
    signoff: bool,
    /// Goes up each time a commit from Details succeeds, so the message box empties.
    committed: u32,
    discard: discard::Discard,
    pub(crate) previews: preview::Previews,
    changed: bool,
}

impl WorkingTree {
    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    /// A discard, Undo or Forget is being planned or carried out.
    pub(crate) fn is_busy(&self) -> bool {
        self.discard.is_busy()
    }

    pub(crate) fn take_view(&mut self) -> Option<WorkingTreeView> {
        std::mem::take(&mut self.changed).then(|| WorkingTreeView {
            signoff: self.signoff,
            committed: self.committed,
            busy: self.discard.is_busy(),
            recoveries: self.discard.recoveries_view(),
        })
    }
}

/// The repository open in Details, as an action finds it.
#[derive(Clone)]
pub(crate) struct Target {
    pub(crate) number: u32,
    pub(crate) repo: Arc<Repo>,
}

impl Target {
    fn subject(&self) -> Subject {
        Subject {
            path: self.repo.path.clone(),
            rel: self.repo.rel.clone(),
        }
    }
}

pub(crate) fn target(state: &State) -> Option<Target> {
    let (number, repo) = state.details.opened()?;
    Some(Target {
        number,
        repo: repo.clone(),
    })
}

/// Details opened another repository or closed: nothing planned for the last one may go on.
pub(crate) fn details_replaced(state: &mut State) {
    cancel_rewrite(state);
    discard::details_replaced(state);
}

pub(crate) fn set_signoff(ctx: &Ctx, on: bool) {
    ctx.update(|state| {
        if on != state.working_tree.signoff {
            cancel_rewrite(state);
        }
        state.working_tree.signoff = on;
        state.working_tree.touch();
    });
}

pub(crate) async fn stage(ctx: Ctx, paths: Vec<String>) {
    if !paths.is_empty() {
        let options = StageOpts {
            stage: paths,
            ..StageOpts::default()
        };
        run(&ctx, Command::Stage { options }).await;
    }
}

pub(crate) async fn unstage(ctx: Ctx, paths: Vec<String>) {
    if !paths.is_empty() {
        let options = StageOpts {
            unstage: paths,
            ..StageOpts::default()
        };
        run(&ctx, Command::Stage { options }).await;
    }
}

pub(crate) fn cancel_rewrite(state: &mut State) {
    state.dialogs.close_kind(DialogKind::AmendCommit);
    state.dialogs.close_kind(DialogKind::UndoCommit);
}

pub(crate) enum Rewrite {
    Amend(String),
    Undo(String),
}

#[derive(PartialEq)]
struct Review {
    opening: u32,
    head: String,
    index: String,
    branch: String,
    signoff: bool,
    words: gitdash_rules::change::commit::Confirm,
}

impl Rewrite {
    fn review(&self, state: &State) -> Option<Review> {
        if state.working_tree.is_busy() || !crate::dialogs::is_free(state) {
            return None;
        }
        let (opening, repo) = state.details.opened()?;
        let detail = state.details.opened_detail()?;
        let head = detail
            .head
            .as_ref()
            .or_else(|| detail.commits.iter().find(|c| c.head))?;
        if head.sha.is_empty()
            || repo.branch != detail.branch
            || repo.branch.is_empty()
            || (matches!(self, Self::Amend(_)) && detail.index_identity.is_empty())
        {
            return None;
        }
        let facts = gitdash_rules::change::list::change_list(repo, detail).commit;
        let words = match self {
            Self::Amend(message) if message.trim().is_empty() => facts.amend?.keeps_message,
            Self::Amend(_) => facts.amend?.replaces_message,
            Self::Undo(parent) => facts.undo.filter(|undo| undo.parent == *parent)?.confirm,
        };
        Some(Review {
            opening,
            head: head.sha.clone(),
            index: detail.index_identity.clone(),
            branch: repo.branch.clone(),
            signoff: state.working_tree.signoff,
            words,
        })
    }
}

pub(crate) fn ask_rewrite(ctx: &Ctx, request: Rewrite) {
    crate::dialogs::ask(ctx, |s| {
        if crate::dialogs::has_modal(s) {
            return None;
        }
        let review = request.review(s)?;
        let kind = match request {
            Rewrite::Amend(_) => DialogKind::AmendCommit,
            Rewrite::Undo(_) => DialogKind::UndoCommit,
        };
        let words = &review.words;
        let question = gitdash_rules::dialog::Confirmation::one(
            words.title.clone(),
            words.message.clone(),
            &words.label,
            words.danger,
        );
        Some(
            crate::dialogs::Dialog::confirm(kind, question, move |ctx| {
                if !ctx.read(|s| request.review(s).as_ref() == Some(&review)) {
                    return;
                }
                match request {
                    Rewrite::Amend(message) => ctx.spawn(commit(
                        ctx.clone(),
                        message,
                        CommitScope::Staged,
                        Some(CommitOpts {
                            amend: true,
                            signoff: review.signoff,
                            expected_head: Some(review.head),
                            expected_branch: Some(review.branch),
                            expected_index: Some(review.index),
                        }),
                    )),
                    Rewrite::Undo(parent) => ctx.spawn(undo_last_commit(
                        ctx.clone(),
                        review.branch,
                        review.head,
                        parent,
                    )),
                }
            })
            .when_free(),
        )
    });
}

pub(crate) async fn commit(
    ctx: Ctx,
    message: String,
    scope: CommitScope,
    reviewed: Option<CommitOpts>,
) {
    let amend = reviewed.is_some();
    let message = message.trim().to_string();
    // An amend may keep the old message; every other commit needs one.
    if !amend
        && (message.is_empty()
            || !ctx.read(|s| {
                s.details.actions.can_commit
                    && !s.working_tree.is_busy()
                    && crate::dialogs::is_free(s)
                    && !crate::dialogs::has_modal(s)
            }))
    {
        return;
    }
    let (number, signoff) = ctx.read(|state| {
        let number = target(state).map(|target| target.number);
        (number, state.working_tree.signoff)
    });
    let stage = StageOpts {
        all: scope == CommitScope::All,
        // Decided beside the write from the live index, never from a picture of it: an
        // outside `git add` in between must not widen the commit.
        all_if_empty: scope == CommitScope::StagedElseAll,
        ..StageOpts::default()
    };
    let how = reviewed.unwrap_or(CommitOpts {
        signoff,
        ..CommitOpts::default()
    });
    let ran = run(
        &ctx,
        Command::Commit {
            message,
            stage,
            how,
        },
    )
    .await;
    if ran.is_some_and(|ran| ran.receipt.tone == Tone::Ok) {
        ctx.update(|state| {
            state.working_tree.committed += 1;
            state.working_tree.touch();
        });
        if let Some(number) = number {
            router::step_after_commit(&ctx, number);
        }
    }
}

/// A soft reset to the parent: the commit's changes return to the index, and the commit stays
/// reachable through ORIG_HEAD. Nothing in the working tree moves.
async fn undo_last_commit(ctx: Ctx, branch: String, head: String, parent: String) {
    let options = HistoryOpts {
        at: None,
        to: None,
        checkout: false,
        message: None,
        out: None,
        expected_branch: Some(branch),
        expected_upstream: None,
        // A commit made elsewhere since this reading would go with the one being undone.
        expected_head: Some(head),
        expected_target: None,
        expected_operation: None,
        force: false,
        mode: ResetMode::Soft,
    };
    let operation = HistoryOp::Reset(parent);
    run(&ctx, Command::History { operation, options }).await;
}

/// Run one command on the open repository and read it again, all under one lease.
async fn run(ctx: &Ctx, command: Command) -> Option<CommandRun> {
    let asked = ctx.read(|state| {
        if state.catalog.is_scanning() || state.working_tree.is_busy() {
            return None;
        }
        let target = target(state)?;
        let request = state
            .catalog
            .request(command)
            .on([target.repo.path.clone()]);
        Some((target, Call::of(&request)))
    });
    let (target, call) = asked?;
    let lease = Lease::take(ctx, None, Holding::Transaction).ok()?;
    let ran = run::command(ctx, target.subject(), call, Some(lease.id())).await;
    let ran = match ran {
        Ok(ran) => ran,
        Err(refusal) => {
            let refusal = Failure::Refused(refusal);
            let message = format!("The working-tree operation did not finish: {refusal}");
            let receipt = failed_receipt(&target, message, None);
            router::follow(ctx, FollowUp::DetailsReceipt(Box::new(receipt))).await;
            return None;
        }
    };
    router::follow(ctx, FollowUp::DetailsReceipt(Box::new(ran.receipt.clone()))).await;
    let failures = refresh(ctx, &target, lease.id()).await;
    if !failures.is_empty() {
        let refresh = format!(
            "Repository state refresh incomplete: {}.",
            failures.join("; ")
        );
        let message = match ran.result.as_ref().map(|result| &result.message) {
            Some(said) if !said.is_empty() => format!("{said} — {refresh}"),
            _ => refresh,
        };
        let receipt = failed_receipt(&target, message, ran.result.as_ref());
        router::follow(ctx, FollowUp::DetailsReceipt(Box::new(receipt))).await;
    }
    Some(ran)
}

/// Read the repository again inside the lease, since the watcher stays quiet while it is held.
/// Both reads are tried, so one failing cannot hide the other.
pub(crate) async fn refresh(ctx: &Ctx, target: &Target, lease: LeaseId) -> Vec<String> {
    let mut failures = Vec::new();
    if let Some(error) = router::refresh_details(ctx, target.number).await {
        failures.push(rules::detail_refresh_failed(&error));
    }
    match scan::reprobe_saying_why(ctx, vec![target.repo.path.clone()], Some(lease)).await {
        Ok(true) => {}
        Ok(false) => failures.push(rules::catalog_refresh_failed(None)),
        Err(error) => failures.push(rules::catalog_refresh_failed(Some(&error))),
    }
    failures
}

fn failed_receipt(target: &Target, message: String, said: Option<&OpResult>) -> Receipt {
    let mut result = OpResult::new(&target.repo.path, &target.repo.rel, Status::Failed, message);
    if let Some(said) = said {
        result.count = said.count;
        result.head_oid = said.head_oid.clone();
        result.git_says = said.git_says.clone();
    }
    Receipt::from(&result)
}
