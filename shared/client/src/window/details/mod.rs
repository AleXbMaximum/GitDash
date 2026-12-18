//! The repository that is open in Details: what is shown of it, and the reads behind that.
//!
//! Every read has a number, and an answer counts only while its number is the newest. Opening
//! another repository, or asking the same thing again, makes the answer on its way an old one.

pub(crate) mod dock;

use crate::api::details::{DetailsView, DiffsView, FileDiffEntry, GraphView};
use crate::api::patch::Change;
use crate::operations::gate;
use crate::ports::desktop::DesktopEnvironment;
use crate::settings::Settings;
use crate::store::router;
use crate::store::{Ctx, State};
use dock::Dock;
use gitdash_core::{Command, DiffOpts, FileDiff, Repo, RepoDetail, RepoDiff};
use gitdash_rules::details::{step_target, Direction, Frame, Source, Step, Tab};
use gitdash_rules::change::diff::total_churn;
use gitdash_rules::change::list::{change_list, same_list};
use gitdash_rules::details::{NOTHING_LEFT, NO_DIFF};
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::repository::{freshness, state::is_dirty};
use gitdash_rules::repository_filter::choices::StatusFilter;
use std::sync::Arc;

/// How many commits the graph starts with.
const GRAPH_PAGE: u32 = 100;
/// Asks the engine for all of them.
const WHOLE_GRAPH: u32 = 0;

/// An opening, its repository, and the newest reading of its detail.
pub(crate) type Reading<'a> = (u32, &'a Arc<Repo>, Option<&'a Arc<RepoDetail>>);

#[derive(Default)]
pub(crate) struct Details {
    pub(crate) actions: crate::features::working_tree::actions::Actions,
    open: Option<Open>,
    dock: Dock,
    openings: u32,
    last_read: u32,
    changed: bool,
    /// The repository or the reading of it changed, and with them perhaps the change list.
    list_is_old: bool,
    diffs_changed: bool,
    /// The readings the change list that was sent last is made from.
    listed: Option<(Arc<Repo>, Arc<RepoDetail>)>,
    resend_list: bool,
}

struct Open {
    number: u32,
    /// The newest reading of it. It can leave the list while it is open.
    repo: Arc<Repo>,
    source: Source,
    tab: Tab,
    stash: Option<String>,
    receipt: Option<Receipt>,

    detail: Option<Arc<RepoDetail>>,
    detail_read: u32,
    loading: bool,
    error: Option<String>,

    /// One set for every source, so leaving the stash has to fill it again.
    diffs: Option<Vec<FileDiffEntry>>,
    diffs_read: u32,
    diffs_view: DiffsView,

    graph_asked: u32,
    /// How deep the graph in hand goes. Until a deeper one arrives, `graph_asked` is only a wish.
    graph_landed: u32,
    graph_growing: bool,

    /// The last order of the list that still had this repository in it.
    remembered: Vec<String>,
    outside_changes: u32,
}

impl Details {
    pub(super) fn restore(&mut self, settings: &Settings) {
        self.dock = Dock::restore(settings);
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Which opening this is, of which repository, and the stash entry it shows.
    pub(crate) fn opened_with_stash(&self) -> Option<(u32, &Arc<Repo>, Option<&str>)> {
        let open = self.open.as_ref()?;
        Some((open.number, &open.repo, open.stash.as_deref()))
    }

    /// The same, with the newest reading of its detail.
    pub(crate) fn reading(&self) -> Option<Reading<'_>> {
        let open = self.open.as_ref()?;
        Some((open.number, &open.repo, open.detail.as_ref()))
    }

    pub(crate) fn touch_all(&mut self) {
        self.changed = true;
        self.list_is_old = true;
        self.diffs_changed = true;
        self.resend_list = true;
    }

    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The repository that is open.
    pub(crate) fn shown(&self) -> Option<&Repo> {
        self.open.as_ref().map(|open| open.repo.as_ref())
    }

    /// The number of this opening and the repository, for an action on it.
    pub(crate) fn opened(&self) -> Option<(u32, &Arc<Repo>)> {
        self.open.as_ref().map(|open| (open.number, &open.repo))
    }

    pub(crate) fn opened_detail(&self) -> Option<&RepoDetail> {
        self.open.as_ref()?.detail.as_deref()
    }

    /// Why the last reading of this opening failed.
    pub(crate) fn error_of(&self, number: u32) -> Option<String> {
        let open = self.open.as_ref().filter(|open| open.number == number)?;
        open.error.clone()
    }

    /// Where Details goes once a commit has left this opening with nothing uncommitted: the next
    /// repository in the list, else the one before. Only under the Edits filter, only after
    /// a commit the engine reported, and only while this is still the one open.
    /// `fresh` is the list's newest reading, which Details adopts only when the turn ends.
    pub(crate) fn after_commit(
        &self,
        number: u32,
        fresh: Option<&Repo>,
        order: &[String],
    ) -> Option<String> {
        let open = self.open.as_ref().filter(|open| open.number == number)?;
        let committed = open.receipt.as_ref()?.status == "committed";
        if !committed || is_dirty(fresh.unwrap_or(&open.repo)) {
            return None;
        }
        let path = &open.repo.path;
        step_target(order, &open.remembered, path, Direction::Next)
            .or_else(|| step_target(order, &open.remembered, path, Direction::Previous))
            .map(str::to_string)
    }

    fn shows(&self, path: &str) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| open.repo.path == path)
    }

    /// The open repository as it is shown, if this is it.
    pub(crate) fn repo(&self, path: &str) -> Option<Repo> {
        let open = self.open.as_ref().filter(|open| open.repo.path == path)?;
        Some(open.with_newest_counts())
    }

    fn change_open(&mut self, change: impl FnOnce(&mut Open)) {
        if let Some(open) = &mut self.open {
            change(open);
            self.changed = true;
        }
    }

    fn next_read(&mut self) -> u32 {
        self.last_read += 1;
        self.last_read
    }

    /// The list has been read again.
    pub(crate) fn adopt(&mut self, repos: &[Arc<Repo>]) {
        let Some(open) = &mut self.open else {
            return;
        };
        let fresh = repos.iter().find(|repo| repo.path == open.repo.path);
        if let Some(fresh) = fresh.filter(|fresh| !Arc::ptr_eq(fresh, &open.repo)) {
            open.repo = fresh.clone();
            self.list_is_old = true;
        }
    }

    pub(crate) fn remember(&mut self, order: &[String]) {
        if let Some(open) = &mut self.open {
            if order.contains(&open.repo.path) {
                open.remembered = order.to_vec();
            }
        }
    }

    /// The larger pieces, each only when it has changed.
    pub(crate) fn take_records(&mut self) -> Vec<Change> {
        let open = self.open.as_ref();
        let mut records = Vec::new();
        if std::mem::take(&mut self.list_is_old) {
            let read = open.and_then(|open| Some((open.repo.clone(), open.detail.clone()?)));
            let same = match (&self.listed, &read) {
                (Some(before), Some(now)) => same_list((&before.0, &before.1), (&now.0, &now.1)),
                (None, None) => true,
                _ => false,
            };
            if std::mem::take(&mut self.resend_list) || !same {
                let mut list = read
                    .as_ref()
                    .map(|(repo, detail)| change_list(repo, detail));
                self.actions.bind(list.as_mut());
                records.push(Change::OpenChanges { list });
            }
            self.listed = read;
        }
        if std::mem::take(&mut self.diffs_changed) {
            records.push(Change::OpenDiffs {
                files: open.and_then(|open| open.diffs.clone()),
            });
        }
        records
    }
}

/// `order` is the list as it is drawn.
pub(crate) fn view(state: &State, order: &[String], now_millis: i64) -> Option<DetailsView> {
    let open = state.details.open.as_ref()?;
    let platform = DesktopEnvironment::current().platform;
    let path = &open.repo.path;

    let checked = state.remote_sync.up_to_date_at.get(path);
    let checked_at = freshness::checked_at(&open.repo, checked.copied().unwrap_or_default());
    let repo = open.with_newest_counts();
    let frame = Frame::of(
        &repo,
        checked_at,
        state.remote_sync.auto_stash,
        now_millis,
        platform,
    );

    let step = |direction| {
        let target = step_target(order, &open.remembered, path, direction);
        let target = target.and_then(|path| state.catalog.repo(path));
        Step::of(direction, target.map(AsRef::as_ref), platform)
    };
    let last_here = order
        .iter()
        .all(|other| other == path || !state.matches_status(other));
    let nothing_left =
        state.filter.statuses == [StatusFilter::Dirty] && last_here && !is_dirty(&open.repo);
    Some(DetailsView {
        transfer_generation: state.transfer_generation(path),
        number: open.number,
        path: path.clone(),
        frame,
        previous: step(Direction::Previous),
        next: step(Direction::Next),
        source: open.source,
        tab: open.tab,
        stash: open.stash.clone(),
        receipt: open.receipt.clone(),
        loading: open.loading,
        error: open.error.clone(),
        diffs: open.diffs_view.clone(),
        graph: GraphView {
            growing: open.graph_growing,
            complete: open.has_whole_graph(),
        },
        nothing_left: nothing_left.then(|| NOTHING_LEFT.to_string()),
        outside_changes: open.outside_changes,
        dock: state.details.dock.view(),
    })
}

impl Open {
    fn new(number: u32, repo: Arc<Repo>) -> Self {
        Self {
            number,
            repo,
            source: Source::default(),
            tab: Tab::default(),
            stash: None,
            receipt: None,
            detail: None,
            detail_read: 0,
            loading: false,
            error: None,
            diffs: None,
            diffs_read: 0,
            diffs_view: DiffsView::default(),
            graph_asked: GRAPH_PAGE,
            graph_landed: GRAPH_PAGE,
            graph_growing: false,
            remembered: Vec::new(),
            outside_changes: 0,
        }
    }

    /// The detail read compares the branch with its upstream again, so its counts can be newer.
    fn with_newest_counts(&self) -> Repo {
        let mut repo = Repo::clone(&self.repo);
        if let Some(detail) = &self.detail {
            repo.ahead = detail.ahead;
            repo.behind = detail.behind;
        }
        repo
    }

    fn shown_stash(&self) -> Option<&String> {
        self.stash.as_ref().filter(|_| self.source == Source::Stash)
    }

    /// A page that came back short is the end of the history. A full one may be, and counts as
    /// more to come; that costs one more read when it is wrong.
    fn has_whole_graph(&self) -> bool {
        let commits = self.detail.as_ref().map(|detail| detail.commits.len());
        commits.is_none_or(|commits| {
            self.graph_landed == WHOLE_GRAPH || commits < self.graph_landed as usize
        })
    }
}

pub(crate) fn open(ctx: &Ctx, path: &str) {
    let opened = ctx.update(|state| {
        let Some(repo) = state.catalog.repo(path).cloned() else {
            return false;
        };
        state.details.openings += 1;
        state.details.open = Some(Open::new(state.details.openings, repo));
        // The list has not changed, but the place in it has.
        state.details.touch_all();
        state.dialogs.forget_plans();
        router::details_replaced(state);
        true
    });
    if opened {
        ctx.spawn(refresh(ctx.clone()));
    }
}

pub(crate) fn close(ctx: &Ctx) {
    ctx.update(|state| {
        state.details.open = None;
        state.details.touch_all();
        state.dialogs.forget_plans();
        router::details_replaced(state);
    });
}

pub(crate) fn show_source(ctx: &Ctx, source: Source) {
    let left_stash = ctx.update(|state| {
        let mut left = false;
        state.details.change_open(|open| {
            left = open.source == Source::Stash && source != Source::Stash;
            open.source = source;
            if left {
                open.stash = None;
            }
        });
        left
    });
    // Whatever comes after the stash: its files beside a list of other ones could be read as the
    // user's own changes.
    if left_stash {
        ctx.spawn(load_diffs(ctx.clone()));
    }
}

pub(crate) fn show_tab(ctx: &Ctx, tab: Tab) {
    ctx.update(|state| state.details.change_open(|open| open.tab = tab));
}

/// Show what one stash entry holds. With none, the user has to pick one.
pub(crate) fn show_stash(ctx: &Ctx, sha: Option<String>) {
    let some = sha.is_some();
    ctx.update(|state| state.details.change_open(|open| open.stash = sha));
    if some {
        ctx.spawn(load_diffs(ctx.clone()));
    }
}

pub(crate) fn focus_diff(ctx: &Ctx, key: String) {
    ctx.update(|state| {
        state.details.change_open(|open| {
            open.diffs_view.target = Some(key);
            open.diffs_view.focus_stamp += 1;
        });
    });
}

pub(crate) fn set_receipt(ctx: &Ctx, receipt: Receipt) {
    ctx.update(|state| {
        if state.details.shows(&receipt.path) {
            state
                .details
                .change_open(|open| open.receipt = Some(receipt));
        }
    });
}

/// An operation on these repositories is starting, so what the last one said is old.
pub(crate) fn forget_receipt(ctx: &Ctx, paths: &[String]) {
    ctx.update(|state| {
        if paths.iter().any(|path| state.details.shows(path)) {
            state.details.change_open(|open| open.receipt = None);
        }
    });
}

pub(crate) fn set_error(ctx: &Ctx, error: String) {
    ctx.update(|state| state.details.change_open(|open| open.error = Some(error)));
}

/// Something outside this window changed the open repository, or may have.
pub(crate) async fn changed_outside(ctx: &Ctx) {
    refresh(ctx.clone()).await;
    ctx.update(|state| state.details.change_open(|open| open.outside_changes += 1));
}

pub(crate) async fn changed_outside_if_in(ctx: &Ctx, paths: &[String]) {
    if ctx.read(|state| paths.iter().any(|path| state.details.shows(path))) {
        changed_outside(ctx).await;
    }
}

/// Open the repository with its terminal in view.
pub(crate) fn show_terminal(ctx: &Ctx, path: &str) {
    if !ctx.read(|state| state.details.shows(path)) {
        open(ctx, path);
    }
    dock::open_terminal(ctx);
}

/// Read the open repository again. A stash that is being looked at cannot have changed.
pub(crate) async fn refresh(ctx: Ctx) {
    let showing_stash = ctx.read(|state| {
        let open = state.details.open.as_ref();
        open.is_some_and(|open| open.shown_stash().is_some())
    });
    let diffs = (!showing_stash).then(|| ctx.alongside(load_diffs(ctx.clone())));
    load_detail(&ctx).await;
    if let Some(diffs) = diffs {
        let _ = diffs.await;
    }
}

pub(crate) async fn refresh_if_in(ctx: &Ctx, paths: &[String]) {
    if ctx.read(|state| paths.iter().any(|path| state.details.shows(path))) {
        refresh(ctx.clone()).await;
    }
}

/// Read further back into the history.
pub(crate) fn grow_graph(ctx: &Ctx, all: bool) {
    let growing = ctx.update(|state| {
        let mut growing = false;
        state.details.change_open(|open| {
            if open.graph_growing || open.has_whole_graph() {
                return;
            }
            let depth = open.graph_asked;
            open.graph_asked = if all {
                WHOLE_GRAPH
            } else {
                (depth * 4).max(depth + 200)
            };
            open.graph_growing = true;
            growing = true;
        });
        growing
    });
    if growing {
        let ctx = ctx.clone();
        ctx.clone().spawn(async move { load_detail(&ctx).await });
    }
}

async fn load_detail(ctx: &Ctx) {
    let asked = ctx.update(|state| {
        let read = state.details.next_read();
        let open = state.details.open.as_mut()?;
        open.detail_read = read;
        open.loading = true;
        open.error = None;
        let depth = open.graph_asked;
        let detail = Command::Detail {
            path: open.repo.path.clone(),
            graph_limit: depth as usize,
        };
        state.details.changed = true;
        Some((read, depth, state.catalog.request(detail)))
    });
    let Some((read, depth, request)) = asked else {
        return;
    };
    let answer = gate::read::<RepoDetail>(ctx, &request).await;
    ctx.update(|state| {
        let details = &mut state.details;
        let Some(open) = details.open.as_mut() else {
            return;
        };
        if open.detail_read != read {
            return;
        }
        open.loading = false;
        open.graph_growing = false;
        match answer {
            Ok(detail) => {
                // The same detail read again is not sent again: it holds the whole graph.
                if detail.as_ref() != open.detail.as_deref() {
                    open.detail = detail.map(Arc::new);
                    details.list_is_old = true;
                }
                open.graph_landed = depth;
            }
            Err(error) => {
                details.list_is_old |= open.detail.take().is_some();
                open.error = Some(error);
            }
        }
        details.changed = true;
    });
}

/// Read the files behind what is shown: one stash entry, or else the working tree.
pub(crate) async fn load_diffs(ctx: Ctx) {
    let asked = ctx.update(|state| {
        let read = state.details.next_read();
        let open = state.details.open.as_mut()?;
        open.diffs_read = read;
        open.diffs_view.loading = true;
        open.diffs_view.error = None;
        state.details.changed = true;
        let path = open.repo.path.clone();
        let stash = open.shown_stash().cloned();
        if stash.is_some() {
            open.diffs = None;
            state.details.diffs_changed = true;
        }
        let diff = |staged, rev| {
            let options = DiffOpts {
                staged,
                rev,
                ..DiffOpts::default()
            };
            let path = path.clone();
            state.catalog.request(Command::Diff { path, options })
        };
        let requests = match stash {
            Some(sha) => vec![(false, diff(false, Some(sha)))],
            None => vec![(true, diff(true, None)), (false, diff(false, None))],
        };
        Some((read, requests))
    });
    let Some((read, requests)) = asked else {
        return;
    };
    let reads: Vec<_> = requests
        .into_iter()
        .map(|(staged, request)| {
            let here = ctx.clone();
            let read = async move { gate::read::<RepoDiff>(&here, &request).await };
            (staged, ctx.alongside(read))
        })
        .collect();
    let mut answer = Ok(Vec::new());
    for (staged, read) in reads {
        let Ok(half) = read.await else {
            return;
        };
        let half = half.and_then(|diff| diff.ok_or_else(|| NO_DIFF.to_string()));
        answer = answer.and_then(|mut files: Vec<(bool, FileDiff)>| {
            files.extend(half?.files.into_iter().map(|diff| (staged, diff)));
            Ok(files)
        });
    }
    ctx.update(|state| {
        let details = &mut state.details;
        let Some(open) = details.open.as_mut() else {
            return;
        };
        if open.diffs_read != read {
            return;
        }
        open.diffs_view.loading = false;
        open.diffs_view.error = answer.as_ref().err().cloned();
        open.diffs_view.churn = answer.as_ref().map_or_else(
            |_| String::new(),
            |files| total_churn(files.iter().map(|(_, diff)| diff)),
        );
        // Every refresh reads the diff again, and most find it as it was. A diff can be megabytes,
        // so an equal one is not sent again.
        let diffs = answer.ok().map(|files| {
            let entries = files.into_iter();
            entries
                .map(|(staged, diff)| FileDiffEntry::new(staged, diff))
                .collect()
        });
        if diffs != open.diffs {
            open.diffs = diffs;
            details.diffs_changed = true;
        }
        details.changed = true;
    });
}
