//! The work trees of the repository open in Details, and adding, removing and pruning them.
//!
//! Each change ends by looking through every folder again under the same lease, so a new tree
//! joins the list and a removed one leaves it before anything else can run.

#[cfg(test)]
mod tests;

use crate::api::patch::Change;
use crate::api::window::DialogKind;
use crate::api::worktrees::WorktreesView;
use crate::dialogs::{self, Dialog};
use crate::engine::Call;
use crate::features::repository_catalog::scan::{self, Others};
use crate::operations::run::{self, Lease, Subject};
use crate::operations::{gate, Holding};
use crate::store::router::{self, FollowUp};
use crate::store::{Ctx, State};
use gitdash_core::{Command, Repo, Status, Worktree, WorktreeList, WorktreeOp, WorktreeOpts};
use gitdash_rules::worktrees::{self as rules, FORCE};

#[derive(Default)]
pub(crate) struct Worktrees {
    /// The opening of Details this belongs to. Another opening starts empty.
    opening: u32,
    entries: Vec<Worktree>,
    loaded: bool,
    loading: bool,
    /// Counts the reads, so an answer overtaken by a newer one is dropped.
    read: u32,
    /// Why the last read failed. An empty list says "one work tree", which the pane must not say
    /// when it could not look.
    error: Option<String>,
    changed: bool,
}

impl Worktrees {
    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    fn follow(&mut self, opening: Option<u32>) {
        let opening = opening.unwrap_or_default();
        if opening != self.opening {
            *self = Self {
                opening,
                read: self.read,
                changed: true,
                ..Self::default()
            };
        }
    }
}

pub(crate) fn take_change(state: &mut State) -> Option<Change> {
    let opened = state.details.opened_with_stash();
    let opening = opened.map(|(number, _, _)| number);
    let here = opened
        .map(|(_, repo, _)| repo.path.clone())
        .unwrap_or_default();
    let folders = state.catalog.folders();
    let trees = &mut state.worktrees;
    trees.follow(opening);
    if !std::mem::take(&mut trees.changed) {
        return None;
    }
    let view = opening.map(|opening| WorktreesView {
        opening,
        rows: trees
            .entries
            .iter()
            .map(|tree| rules::row(tree, &here, folders))
            .collect(),
        loaded: trees.loaded,
        loading: trees.loading,
        error: trees.error.clone(),
        words: rules::words(&trees.entries),
    });
    Some(Change::Worktrees { view })
}

fn target(state: &State) -> Option<(u32, Subject)> {
    let (opening, repo, _) = state.details.opened_with_stash()?;
    Some((opening, subject(repo)))
}

fn subject(repo: &Repo) -> Subject {
    Subject {
        path: repo.path.clone(),
        rel: repo.rel.clone(),
    }
}

pub(crate) async fn load(ctx: Ctx) {
    let asked = ctx.update(|state| {
        let (opening, subject) = target(state)?;
        state.worktrees.follow(Some(opening));
        state.worktrees.loading = true;
        state.worktrees.read += 1;
        state.worktrees.changed = true;
        let request = state
            .catalog
            .request(Command::Worktrees { path: subject.path });
        Some((state.worktrees.read, request))
    });
    let Some((read, request)) = asked else {
        return;
    };
    let answer = gate::read::<WorktreeList>(&ctx, &request).await;
    ctx.update(|state| {
        let trees = &mut state.worktrees;
        // A newer read is on its way, or the answer belongs to an opening that is gone.
        if trees.read != read || !trees.loading {
            return;
        }
        trees.loading = false;
        trees.changed = true;
        match answer {
            Ok(Some(list)) => {
                trees.entries = list.entries;
                trees.loaded = true;
                trees.error = None;
            }
            Ok(None) => trees.error = Some(rules::NO_LIST.to_string()),
            Err(error) => trees.error = Some(error),
        }
    });
}

/// Another program changed the open repository. A list that was read is read again.
pub(crate) async fn reload_if_in(ctx: &Ctx, paths: &[String]) {
    let again = ctx.read(|state| {
        let open = state.details.opened_with_stash();
        state.worktrees.loaded && open.is_some_and(|(_, repo, _)| paths.contains(&repo.path))
    });
    if again {
        load(ctx.clone()).await;
    }
}

pub(crate) fn ask_add(ctx: &Ctx) {
    dialogs::ask(ctx, |state| {
        let (_, repo, _) = state.details.opened_with_stash()?;
        let on = subject(repo);
        let prompt = rules::add(&on.path);
        let dialog = Dialog::prompt(DialogKind::WorktreeAdd, prompt, move |ctx, texts, _| {
            // Typed names go to the engine as typed: whether one already names a branch only the
            // repository can say.
            let mut texts = texts.into_iter().map(|text| text.trim().to_string());
            let path = texts.next().unwrap_or_default();
            let given = |text: Option<String>| text.filter(|text| !text.is_empty());
            let options = WorktreeOpts {
                branch: given(texts.next()),
                from: given(texts.next()),
                ..WorktreeOpts::default()
            };
            ctx.spawn(change(ctx.clone(), on, WorktreeOp::Add(path), options));
        });
        Some(dialog.when_free())
    });
}

pub(crate) fn ask_remove(ctx: &Ctx, path: String) {
    dialogs::ask(ctx, |state| {
        let (_, repo, _) = state.details.opened_with_stash()?;
        let on = subject(repo);
        let tree = state
            .worktrees
            .entries
            .iter()
            .find(|tree| tree.path == path && !tree.main)?;
        let question = rules::remove(tree);
        let dialog = Dialog::choose(DialogKind::WorktreeRemove, question, move |ctx, choice| {
            let options = WorktreeOpts {
                force: choice == FORCE,
                ..WorktreeOpts::default()
            };
            ctx.spawn(change(ctx.clone(), on, WorktreeOp::Remove(path), options));
        });
        Some(dialog.when_free())
    });
}

pub(crate) fn prune(ctx: &Ctx) {
    let Some((_, on)) = ctx.read(target) else {
        return;
    };
    let options = WorktreeOpts {
        apply: true,
        ..WorktreeOpts::default()
    };
    ctx.spawn(change(ctx.clone(), on, WorktreeOp::Prune, options));
}

/// Change the work trees of the repository that was asked about, whatever Details shows by now.
async fn change(ctx: Ctx, on: Subject, operation: WorktreeOp, options: WorktreeOpts) {
    let path = on.path.clone();
    let call = ctx.read(|state| {
        (!state.catalog.is_scanning()).then(|| {
            let request = state
                .catalog
                .request(Command::Worktree { operation, options });
            Call::of(&request.on([path.clone()]))
        })
    });
    let Some(call) = call else {
        return;
    };
    // Held through the scan that follows: a scan refused because something else started would
    // leave a tree on disk but missing from the list, with nothing to say why.
    let Ok(lease) = Lease::take(&ctx, None, Holding::Transaction) else {
        return;
    };
    let Ok(run) = run::command(&ctx, on, call, Some(lease.id())).await else {
        return;
    };
    router::follow(&ctx, FollowUp::DetailsReceipt(Box::new(run.receipt))).await;
    if ctx.read(|state| target(state).is_some_and(|(_, shown)| shown.path == path)) {
        load(ctx.clone()).await;
    }
    let changed = run
        .result
        .is_some_and(|result| !matches!(result.status, Status::Manual | Status::Failed));
    if changed {
        scan::rescan(&ctx, Others::Forget, Some(lease.id())).await;
    }
}
