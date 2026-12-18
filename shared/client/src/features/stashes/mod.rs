//! The stash of the repository open in Details, and the changes made to it.
//!
//! Read only when the stash pane asks, because every entry costs the engine a `stash show`. Which
//! entry is shown belongs to Details.

#[cfg(test)]
mod tests;

use crate::api::patch::Change;
use crate::api::stashes::{StashMove, StashesView};
use crate::api::window::DialogKind;
use crate::dialogs::{self, Dialog};
use crate::engine::Call;
use crate::features::repository_catalog::scan;
use crate::operations::gate;
use crate::operations::run::{self, Subject};
use crate::store::router::{self, FollowUp};
use crate::store::{Ctx, State};
use gitdash_core::{Command, Repo, StashAction, StashEntry, StashList, StashOpts};
use gitdash_rules::repository::state::is_dirty;
use gitdash_rules::stashes::{self as rules, INCLUDE_NEW, STAGED_ONLY};
use gitdash_rules::time::Now;

#[derive(Default)]
pub(crate) struct Stashes {
    /// The opening of Details this belongs to. Another opening starts empty.
    opening: u32,
    entries: Vec<StashEntry>,
    loaded: bool,
    loading: bool,
    /// Counts the reads, so an answer overtaken by a newer one is dropped.
    read: u32,
    /// Why the last read failed. An empty list says "nothing stashed", which the pane must not
    /// say when it could not look.
    error: Option<String>,
    changed: bool,
}

impl Stashes {
    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    /// Forget everything once Details shows another opening, or none.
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

pub(crate) fn take_change(state: &mut State, now: &Now) -> Option<Change> {
    let opened = state.details.opened_with_stash();
    let opening = opened.map(|(number, _, _)| number);
    let dirty = opened.is_some_and(|(_, repo, _)| is_dirty(repo));
    let stashes = &mut state.stashes;
    stashes.follow(opening);
    if !std::mem::take(&mut stashes.changed) {
        return None;
    }
    let view = opening.map(|opening| StashesView {
        opening,
        rows: stashes
            .entries
            .iter()
            .map(|entry| rules::row(entry, now.millis))
            .collect(),
        loaded: stashes.loaded,
        loading: stashes.loading,
        error: stashes.error.clone(),
        can_push: dirty,
        words: rules::words(dirty),
    });
    Some(Change::Stashes { view })
}

/// The opening, and the repository it shows.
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
        state.stashes.follow(Some(opening));
        state.stashes.loading = true;
        state.stashes.read += 1;
        state.stashes.changed = true;
        let request = state.catalog.request(Command::Stash {
            options: options(StashAction::List),
        });
        Some((state.stashes.read, request.on([subject.path])))
    });
    let Some((read, request)) = asked else {
        return;
    };
    let answer = gate::read::<StashList>(&ctx, &request).await;
    let shown = ctx.update(|state| {
        let stashes = &mut state.stashes;
        // A newer read is on its way, or the answer belongs to an opening that is gone.
        if stashes.read != read || !stashes.loading {
            return None;
        }
        stashes.loading = false;
        stashes.changed = true;
        match answer {
            Ok(Some(list)) => {
                stashes.entries = list.stashes;
                stashes.loaded = true;
                stashes.error = None;
            }
            Ok(None) => stashes.error = Some(rules::NO_LIST.to_string()),
            // The previous list is kept.
            Err(error) => stashes.error = Some(error),
        }
        let (_, _, shown) = state.details.opened_with_stash()?;
        let entries = &state.stashes.entries;
        let gone = shown.is_some_and(|shown| !entries.iter().any(|entry| entry.sha == shown));
        gone.then_some(())
    });
    if shown.is_some() {
        router::follow(&ctx, FollowUp::ShowStash(None)).await;
    }
}

/// Another program changed the open repository. A list that was read is read again.
pub(crate) async fn reload_if_in(ctx: &Ctx, paths: &[String]) {
    let again = ctx.read(|state| {
        let open = state.details.opened_with_stash();
        state.stashes.loaded && open.is_some_and(|(_, repo, _)| paths.contains(&repo.path))
    });
    if again {
        load(ctx.clone()).await;
    }
}

pub(crate) fn ask_push(ctx: &Ctx) {
    dialogs::ask(ctx, |state| {
        let (_, repo, _) = state.details.opened_with_stash()?;
        let on = subject(repo);
        let prompt = rules::push(repo);
        let dialog = Dialog::prompt(DialogKind::StashPush, prompt, move |ctx, texts, choice| {
            let message = texts.into_iter().next().filter(|text| !text.is_empty());
            let options = StashOpts {
                message,
                include_untracked: choice == INCLUDE_NEW,
                staged: choice == STAGED_ONLY,
                ..options(StashAction::Push)
            };
            ctx.spawn(change(ctx.clone(), on, options));
        });
        Some(dialog.when_free())
    });
}

pub(crate) fn act(ctx: &Ctx, action: StashMove, sha: String) {
    let found = ctx.read(|state| {
        let (_, repo, _) = state.details.opened_with_stash()?;
        let entry = state
            .stashes
            .entries
            .iter()
            .find(|entry| entry.sha == sha)?;
        Some((subject(repo), pinned(entry)))
    });
    let Some((on, pinned)) = found else {
        return;
    };
    let action = match action {
        StashMove::Apply => StashAction::Apply,
        StashMove::Pop => StashAction::Pop,
    };
    ctx.spawn(change(ctx.clone(), on, pinned(action)));
}

pub(crate) fn ask_drop(ctx: &Ctx, sha: String) {
    dialogs::ask(ctx, |state| {
        let (_, repo, _) = state.details.opened_with_stash()?;
        let on = subject(repo);
        let entry = state
            .stashes
            .entries
            .iter()
            .find(|entry| entry.sha == sha)?;
        let pinned = pinned(entry);
        let dialog = Dialog::confirm(DialogKind::StashDrop, rules::drop(entry), move |ctx| {
            ctx.spawn(change(ctx.clone(), on, pinned(StashAction::Drop)));
        });
        Some(dialog.when_free())
    });
}

pub(crate) fn ask_drop_all(ctx: &Ctx) {
    dialogs::ask(ctx, |state| {
        let (_, repo, _) = state.details.opened_with_stash()?;
        let on = subject(repo);
        let entries = &state.stashes.entries;
        if entries.is_empty() || state.stashes.error.is_some() {
            return None;
        }
        // The engine drops nothing unless the stack is still exactly what was read out.
        let reviewed = entries.iter().map(|entry| entry.sha.clone()).collect();
        let options = StashOpts {
            expected: Some(reviewed),
            ..options(StashAction::Clear)
        };
        let question = rules::drop_all(entries);
        let dialog = Dialog::confirm(DialogKind::StashDropAll, question, move |ctx| {
            ctx.spawn(change(ctx.clone(), on, options));
        });
        Some(dialog.when_free())
    });
}

/// Change the stash of the repository that was asked about, whatever Details shows by now, then
/// read again what shows it.
async fn change(ctx: Ctx, on: Subject, options: StashOpts) {
    let path = on.path.clone();
    let call = ctx.read(|state| {
        (!state.catalog.is_scanning()).then(|| {
            let request = state.catalog.request(Command::Stash { options });
            Call::of(&request.on([path.clone()]))
        })
    });
    let Some(call) = call else {
        return;
    };
    if let Ok(run) = run::command(&ctx, on, call, None).await {
        router::follow(&ctx, FollowUp::DetailsReceipt(Box::new(run.receipt))).await;
    }
    if ctx.read(|state| target(state).is_some_and(|(_, shown)| shown.path == path)) {
        load(ctx.clone()).await;
    }
    router::follow(&ctx, FollowUp::RefreshDetailsOf(vec![path.clone()])).await;
    scan::reprobe(&ctx, vec![path], None).await;
}

fn options(action: StashAction) -> StashOpts {
    StashOpts {
        action,
        index: None,
        sha: None,
        message: None,
        include_untracked: false,
        staged: false,
        expected: None,
    }
}

/// The entry by its place and its sha: once the stack changes a place names another entry, and
/// the engine relocates it by the sha.
fn pinned(entry: &StashEntry) -> impl Fn(StashAction) -> StashOpts {
    let index = usize::try_from(entry.index).ok();
    let sha = entry.sha.clone();
    move |action| StashOpts {
        index,
        sha: Some(sha.clone()).filter(|sha| !sha.is_empty()),
        ..options(action)
    }
}
