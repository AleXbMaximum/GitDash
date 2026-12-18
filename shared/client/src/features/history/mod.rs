//! The commit graph of the repository open in Details, drawn here, and the commit it expands.
//!
//! A deeper page repeats every row of the one before it, so only the rows that differ from what
//! was sent for this opening are sent again.

pub(crate) mod actions;
#[cfg(test)]
mod tests;

use crate::api::history::{GraphPage, HistoryMenu, HistoryView};
use crate::api::patch::Change;
use crate::dialogs;
use crate::operations::gate;
use crate::store::{Ctx, State};
use gitdash_core::{Command, CommitDetail, Repo, RepoDetail};
use gitdash_rules::history::actions::{recovery, Recovery};
use gitdash_rules::history::commit;
use gitdash_rules::history::graph::{self, DrawnRow, MAX_LANES};
use gitdash_rules::time::Now;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct History {
    /// The opening of Details this belongs to. Another opening starts empty.
    opening: u32,
    /// What the rows were drawn from, so an unchanged reading draws nothing.
    drawn_from: Option<(Arc<Repo>, Arc<RepoDetail>)>,
    /// The HEAD of the last reading there was. A failed one in between does not hide a move.
    head: Option<String>,
    sent: Vec<DrawnRow>,
    sent_lanes: u32,
    sent_pinned: Option<DrawnRow>,
    graph_changed: bool,

    expanded: Option<String>,
    commit: Option<CommitDetail>,
    loading: bool,
    read: u32,

    menu: Option<OpenMenu>,
    sent_menu: Option<HistoryMenu>,
    sent_recovery: Option<Recovery>,
    changed: bool,
}

/// The commit, or the ref on it, whose menu is open.
pub(crate) struct OpenMenu {
    sha: String,
    reference: Option<String>,
}

impl History {
    pub(crate) fn touch(&mut self) {
        self.changed = true;
        self.graph_changed = true;
        self.drawn_from = None;
        self.sent.clear();
    }

    fn follow(&mut self, opening: Option<u32>) {
        let opening = opening.unwrap_or_default();
        if opening != self.opening {
            *self = Self {
                opening,
                read: self.read,
                changed: true,
                graph_changed: true,
                ..Self::default()
            };
        }
    }

    fn forget_commit(&mut self) {
        if self.expanded.is_some() || self.loading {
            self.expanded = None;
            self.commit = None;
            self.loading = false;
            self.changed = true;
        }
    }
}

pub(crate) fn take_changes(state: &mut State, now: &Now) -> Vec<Change> {
    let opened = state.details.reading();
    let history = &mut state.history;
    history.follow(opened.map(|(number, _, _)| number));
    let mut changes = Vec::new();
    match opened {
        Some((opening, repo, Some(detail))) => {
            let same = history
                .drawn_from
                .as_ref()
                .is_some_and(|(drawn_repo, drawn)| {
                    Arc::ptr_eq(drawn_repo, repo) && Arc::ptr_eq(drawn, detail)
                });
            if !same {
                let head = detail.head.as_ref().map(|head| head.sha.clone());
                // HEAD moved under it: the commit may have left the graph.
                if history.head.is_some() && history.head != head {
                    history.forget_commit();
                }
                history.head = head;
                history.drawn_from = Some((repo.clone(), detail.clone()));
                changes.extend(draw(history, opening, repo, detail, now));
            }
        }
        _ => {
            if history.drawn_from.take().is_some() || history.graph_changed {
                history.sent.clear();
                history.graph_changed = false;
                changes.push(Change::Graph { page: None });
            }
        }
    }
    changes.extend(take_view(state, now));
    changes
}

/// The menu and the banner follow the repository and whether anything runs, so they are drawn
/// again each turn and sent when they differ.
fn take_view(state: &mut State, now: &Now) -> Option<Change> {
    let free = dialogs::is_free(state);
    let menu = state
        .history
        .menu
        .as_ref()
        .and_then(|open| actions::menu(state, open))
        .map(|(menu, _)| menu);
    let recovery = state
        .details
        .opened()
        .and_then(|(_, repo)| recovery(repo, free));
    let opening = state.details.opened().map(|(opening, _)| opening);
    let history = &mut state.history;
    if menu.is_none() {
        history.menu = None;
    }
    if menu != history.sent_menu || recovery != history.sent_recovery {
        history.changed = true;
        history.sent_menu = menu.clone();
        history.sent_recovery = recovery.clone();
    }
    if !std::mem::take(&mut history.changed) {
        return None;
    }
    let view = opening.map(|opening| HistoryView {
        opening,
        expanded: history.expanded.clone(),
        commit: history
            .commit
            .as_ref()
            .map(|detail| commit::view(detail, now.local)),
        loading: history.loading,
        loading_words: commit::LOADING.to_string(),
        unreadable: commit::UNREADABLE.to_string(),
        menu,
        recovery,
    });
    Some(Change::History { view })
}

/// The rows of this reading, and the page that brings what was sent up to them.
fn draw(
    history: &mut History,
    opening: u32,
    repo: &Repo,
    detail: &RepoDetail,
    now: &Now,
) -> Option<Change> {
    let rows = graph::rows(
        detail
            .commits
            .iter()
            .map(|commit| (commit.sha.as_str(), commit.parents.as_slice())),
    );
    let lanes = graph::lane_count(&rows).clamp(2, MAX_LANES);
    let drawn: Vec<DrawnRow> = detail
        .commits
        .iter()
        .zip(&rows)
        .map(|(commit, row)| graph::draw(repo, commit, row, now.local))
        .collect();
    // "Where am I" is the first question a graph answers. The window follows one line of
    // development at a time, so HEAD can sit past its end; the engine sends it either way.
    let pinned = detail
        .head
        .as_ref()
        .filter(|head| !detail.commits.iter().any(|commit| commit.sha == head.sha))
        .map(|head| {
            let row = graph::GraphRow {
                sha: head.sha.clone(),
                ..graph::GraphRow::default()
            };
            graph::draw(repo, head, &row, now.local)
        });
    let keep = history
        .sent
        .iter()
        .zip(&drawn)
        .take_while(|(sent, drawn)| sent == drawn)
        .count();
    let unchanged = keep == drawn.len()
        && keep == history.sent.len()
        && lanes == history.sent_lanes
        && pinned == history.sent_pinned
        && !history.graph_changed;
    if unchanged {
        return None;
    }
    history.graph_changed = false;
    history.sent_lanes = lanes;
    history.sent_pinned = pinned.clone();
    let rows = drawn[keep..].to_vec();
    history.sent = drawn;
    Some(Change::Graph {
        page: Some(GraphPage {
            opening,
            keep: keep as u32,
            rows,
            lanes,
            pinned,
            words: graph::words(&repo.branch),
        }),
    })
}

/// Expand a commit, or collapse the one that is.
pub(crate) async fn toggle(ctx: Ctx, sha: String) {
    let asked = ctx.update(|state| {
        let (opening, repo, _) = state.details.opened_with_stash()?;
        let path = repo.path.clone();
        let history = &mut state.history;
        history.follow(Some(opening));
        history.changed = true;
        if history.expanded.as_ref() == Some(&sha) {
            history.forget_commit();
            return None;
        }
        history.read += 1;
        history.expanded = Some(sha.clone());
        history.commit = None;
        history.loading = true;
        let request = state.catalog.request(Command::Show { path, sha });
        Some((opening, state.history.read, request))
    });
    let Some((opening, read, request)) = asked else {
        return;
    };
    let answer = gate::read::<CommitDetail>(&ctx, &request).await;
    ctx.update(|state| {
        let history = &mut state.history;
        if history.opening != opening || history.read != read || !history.loading {
            return;
        }
        history.loading = false;
        history.changed = true;
        // A commit that could not be read shows why it is empty; opening it again retries.
        history.commit = answer.ok().flatten();
    });
}

/// Forget the expanded commit of this repository, if it is the one open. After a merge or a
/// rebase it may no longer be in the graph, and its files may say something else.
pub(crate) fn forget_expanded_commit(ctx: &Ctx, path: &str) {
    ctx.update(|state| {
        let open = state.details.opened_with_stash();
        if open.is_some_and(|(_, repo, _)| repo.path == path) {
            state.history.forget_commit();
        }
    });
}
