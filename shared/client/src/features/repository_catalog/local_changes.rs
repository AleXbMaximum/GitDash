//! Noticing what other programs change in the repositories.

use super::scan;
use crate::operations::gate;
use crate::ports::watcher::{Change, ChangeSink, WatchTarget};
use crate::store::router::{self, FollowUp};
use crate::store::{Ctx, Reporter};
use futures_channel::oneshot;
use gitdash_core::{Command, IgnoreList};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Watch {
    /// The user wants local changes noticed.
    on: bool,
    window_hidden: bool,
    /// What the watcher should do may have changed since it was last told.
    stale: bool,
    /// Who waits for the watcher to be told. `None` while nobody is telling it.
    telling: Option<Vec<oneshot::Sender<()>>>,
}

impl Watch {
    pub(super) fn is_on(&self) -> bool {
        self.on
    }

    pub(super) fn set_on(&mut self, on: bool) {
        self.on = on;
    }
}

pub(crate) fn set_on(ctx: &Ctx, on: bool) {
    ctx.update(|state| {
        state.catalog.watch.on = on;
        state.catalog.changed = true;
    });
    super::save(ctx);
    ctx.spawn(follow(ctx.clone()));
}

/// Nobody sees the list of a hidden window, so nothing is watched for it.
pub(crate) async fn set_window_visible(ctx: &Ctx, visible: bool) {
    ctx.update(|state| state.catalog.watch.window_hidden = !visible);
    follow(ctx.clone()).await;
}

/// Make the watcher do what the list, the window and the user now ask for. The watcher is told one
/// thing at a time and always the newest, so a stop can never be overtaken by an older start.
pub(super) async fn follow(ctx: Ctx) {
    let told = ctx.update(|state| {
        let watch = &mut state.catalog.watch;
        watch.stale = true;
        let Some(waiting) = &mut watch.telling else {
            watch.telling = Some(Vec::new());
            return None;
        };
        let (done, told) = oneshot::channel();
        waiting.push(done);
        Some(told)
    });
    if let Some(told) = told {
        let _ = told.await;
        return;
    }
    while ctx.update(|state| std::mem::take(&mut state.catalog.watch.stale)) {
        tell(&ctx).await;
    }
    let waiting = ctx.update(|state| state.catalog.watch.telling.take());
    for done in waiting.into_iter().flatten() {
        let _ = done.send(());
    }
}

async fn tell(ctx: &Ctx) {
    let wanted = ctx.read(|state| {
        let catalog = &state.catalog;
        let watch = &catalog.watch;
        let paths: Vec<String> = catalog.repos.iter().map(|repo| repo.path.clone()).collect();
        (watch.on && !watch.window_hidden && !paths.is_empty()).then(|| {
            (
                catalog.request(Command::IgnorePaths).on(paths.clone()),
                paths,
            )
        })
    });
    let Some((request, paths)) = wanted else {
        // The list works without a watcher, so one that will not start or stop is not reported.
        let _ = ctx.blocking(|ports| ports.watcher.stop()).await;
        return;
    };
    // Only Git knows what it ignores. Without its answer everything is watched: that is noisy, but
    // guessing by folder name would hide real changes.
    let ignored = gate::read::<Vec<IgnoreList>>(ctx, &request).await;
    let ignored = ignored.ok().flatten().unwrap_or_default();
    if ctx.read(|state| state.catalog.watch.stale) {
        return;
    }
    let mut ignored: HashMap<String, Vec<String>> = ignored
        .into_iter()
        .map(|list| (list.path, list.ignored))
        .collect();
    let targets = paths
        .into_iter()
        .map(|path| WatchTarget {
            ignored: ignored.remove(&path).unwrap_or_default(),
            path,
        })
        .collect();
    let sink = Arc::new(Noticed(ctx.reporter()));
    let _ = ctx
        .blocking(move |ports| ports.watcher.start(targets, sink))
        .await;
}

struct Noticed(Reporter);

impl ChangeSink for Noticed {
    fn send(&self, change: Change) {
        self.0
            .report(|ctx| ctx.spawn(read_again(ctx.clone(), change)));
    }
}

async fn read_again(ctx: Ctx, change: Change) {
    let read = scan::reprobe(&ctx, change.repos.clone(), None).await;
    if !change.rules_changed.is_empty() {
        follow(ctx.clone()).await;
    }
    if read {
        router::follow(&ctx, FollowUp::ChangedOutside(change.repos)).await;
    }
}
