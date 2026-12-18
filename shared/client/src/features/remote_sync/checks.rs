//! Checking in the background whether the remotes have something new.
//!
//! A check only asks. What it finds is downloaded once the window is visible, so nothing is fetched
//! for a list nobody looks at.

use super::Step;
use crate::api::patch::PlatformEffect;
use crate::api::remote_sync::RemoteChecksView;
use crate::features::repository_catalog::is_blocked;
use crate::operations::gate;
use crate::settings::{self, Settings};
use crate::store::{Ctx, State};
use gitdash_core::{Command, DirtyTree, RemoteCheck, Repo};
use gitdash_rules::operation::BusyKind;
use gitdash_rules::remote_sync::checks::{announcement, first_check_in};
use gitdash_rules::remote_sync::checks::{CheckSettings, DEFAULT_INTERVAL};
use gitdash_rules::repository::identity::folder_name;
use gitdash_rules::repository::state::can_update;
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Checks {
    /// In seconds. 0 turns the checks off.
    interval: u32,
    /// Pull what is new instead of only fetching it.
    pulls: bool,
    /// When the last one started, in seconds since 1970. 0 is never.
    last: i64,
    /// Names the running timer. A timer with an earlier number has been replaced and ends itself.
    timer: u32,
    /// Found to have something new that has not been fetched yet.
    flagged: HashSet<String>,
    /// Already counted or announced, so it is not news again.
    announced: HashSet<String>,
    window_hidden: bool,
    changed: bool,
    told_badge: u32,
}

impl Checks {
    pub(super) fn restore(settings: &Settings) -> Self {
        // The TypeScript app saved a fraction of a second too.
        let last: f64 = settings.get("lastCheck").unwrap_or_default();
        Self {
            interval: settings.get("checkInterval").unwrap_or(DEFAULT_INTERVAL),
            pulls: settings.get("autoPull").unwrap_or_default(),
            last: last as i64,
            changed: true,
            ..Self::default()
        }
    }

    pub(crate) fn touch(&mut self) {
        self.changed = true;
    }

    fn behind<'a>(&'a self, repos: &'a [Arc<Repo>]) -> impl Iterator<Item = &'a Arc<Repo>> {
        let is_behind =
            |repo: &&Arc<Repo>| repo.behind > 0 || self.flagged.contains(repo.path.as_str());
        repos
            .iter()
            .filter(|repo| can_update(repo))
            .filter(is_behind)
    }

    pub(crate) fn take_view(&mut self, repos: &[Arc<Repo>]) -> Option<RemoteChecksView> {
        let badge = match self.interval {
            0 => 0,
            _ => self.behind(repos).count() as u32,
        };
        let changed = std::mem::take(&mut self.changed) || badge != self.told_badge;
        self.told_badge = badge;
        changed.then(|| RemoteChecksView {
            settings: CheckSettings::of(self.interval, self.pulls),
            badge,
        })
    }
}

pub(crate) fn set_interval(ctx: &Ctx, seconds: u32) {
    ctx.update(|state| {
        state.remote_sync.checks.interval = seconds;
        state.remote_sync.checks.changed = true;
    });
    settings::save(ctx, [("checkInterval", json!(seconds))]);
    restart(ctx);
}

pub(crate) fn set_pulls(ctx: &Ctx, on: bool) {
    ctx.update(|state| {
        state.remote_sync.checks.pulls = on;
        state.remote_sync.checks.changed = true;
    });
    settings::save(ctx, [("autoPull", json!(on))]);
}

/// Start the timer over. What is behind at this moment is on the screen already, so only what
/// comes after it is news.
pub(crate) fn restart(ctx: &Ctx) {
    let now = now(ctx);
    let timer = ctx.update(|state| {
        let checks = &state.remote_sync.checks;
        let behind = paths(checks.behind(state.catalog.repos()));
        let checks = &mut state.remote_sync.checks;
        checks.timer += 1;
        checks.announced = behind;
        let first = first_check_in(checks.interval, checks.last, now);
        (checks.interval != 0).then_some((checks.timer, first))
    });
    if let Some((timer, first)) = timer {
        ctx.spawn(keep_checking(ctx.clone(), timer, first));
    }
}

async fn keep_checking(ctx: Ctx, timer: u32, first: u32) {
    let current = || {
        ctx.read(|state| {
            let checks = &state.remote_sync.checks;
            (checks.timer == timer).then_some(checks.interval)
        })
    };
    let mut wait = first;
    loop {
        ctx.sleep(Duration::from_secs(wait.into())).await;
        if current().is_none() {
            return;
        }
        check(&ctx).await;
        match current() {
            Some(interval) => wait = interval,
            None => return,
        }
    }
}

async fn check(ctx: &Ctx) {
    let started = now(ctx);
    let request = ctx.update(|state| {
        let targets = state.catalog.repos().iter().filter(|repo| can_update(repo));
        let targets: Vec<String> = paths(targets);
        if targets.is_empty() || is_blocked(state, None) {
            return None;
        }
        state.remote_sync.checks.last = started;
        Some(state.catalog.request(Command::RemoteCheck).on(targets))
    });
    let Some(request) = request else {
        return;
    };
    settings::save(ctx, [("lastCheck", json!(started))]);
    // Being offline is ordinary, and the next check comes by itself.
    let Ok(answer) = gate::read::<Vec<RemoteCheck>>(ctx, &request).await else {
        return;
    };
    ctx.update(|state| {
        let remote_sync = &mut state.remote_sync;
        for check in answer.unwrap_or_default() {
            if check.behind {
                remote_sync.checks.flagged.insert(check.path);
            } else if check.message.is_empty() {
                // As of the start, because the remote may have moved on while others were asked.
                remote_sync.up_to_date_at.insert(check.path, started);
                remote_sync.changed = true;
            }
        }
    });
    announce(ctx);
    if ctx.read(|state| !state.remote_sync.checks.window_hidden) {
        get_flagged(ctx).await;
    }
}

/// The window was put away, or is back with a list that has been read again.
pub(crate) async fn set_window_visible(ctx: &Ctx, visible: bool) {
    ctx.update(|state| state.remote_sync.checks.window_hidden = !visible);
    if visible {
        get_flagged(ctx).await;
    }
}

/// Download what the checks have found.
async fn get_flagged(ctx: &Ctx) {
    let step = ctx.update(|state| {
        if state.remote_sync.checks.flagged.is_empty() || is_blocked(state, None) {
            return None;
        }
        let flagged = std::mem::take(&mut state.remote_sync.checks.flagged);
        let targets = state.catalog.repos().iter();
        let targets = targets.filter(|repo| can_update(repo) && flagged.contains(&repo.path));
        let targets: Vec<String> = paths(targets);
        (!targets.is_empty()).then(|| step(state, targets))
    });
    let Some(step) = step else {
        return;
    };
    if step.run_and_read_again(ctx, None).await.is_ok() {
        announce(ctx);
    }
}

fn step(state: &State, targets: Vec<String>) -> Step {
    let pulls = state.remote_sync.checks.pulls;
    let (kind, command) = if pulls {
        (BusyKind::Pulling, Command::Pull(Vec::new()))
    } else {
        (BusyKind::Fetching, Command::Fetch)
    };
    let mut request = state.catalog.request(command);
    // Whatever auto stash says: that is for pulls the user asks for.
    request.dirty_tree = DirtyTree::Protect;
    let mut step = Step::new(kind, request, targets);
    // Nobody asked for a fetch, so nobody is told how it went. A pull changes files.
    step.keep_receipts = pulls;
    step
}

/// Tell the user about repositories that were not behind when this was last called.
fn announce(ctx: &Ctx) {
    let news = ctx.update(|state| {
        let checks = &state.remote_sync.checks;
        let behind: Vec<&Arc<Repo>> = checks.behind(state.catalog.repos()).collect();
        let news = behind
            .iter()
            .filter(|repo| !checks.announced.contains(&repo.path));
        let news: Vec<&str> = news.map(|repo| folder_name(repo)).collect();
        let news = announcement(&news);
        let behind = paths(behind.into_iter());
        state.remote_sync.checks.announced = behind;
        news
    });
    if let Some(news) = news {
        ctx.effect(PlatformEffect::Announce {
            title: news.title,
            body: news.body,
        });
    }
}

fn paths<'a, C: FromIterator<String>>(repos: impl Iterator<Item = &'a Arc<Repo>>) -> C {
    repos.map(|repo| repo.path.clone()).collect()
}

fn now(ctx: &Ctx) -> i64 {
    ctx.ports().clock.wall_millis() / 1000
}
