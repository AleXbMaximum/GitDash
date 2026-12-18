use crate::api::details::DetailsIntent;
use crate::api::history::HistoryIntent;
use crate::store::router::{self, FollowUp};
use crate::store::testing::{repo, Rig};
use gitdash_core::{CommitDetail, GraphCommit, RepoDetail, RepoDiff};

const A: &str = "/code/a";

fn commit(sha: &str, parent: Option<&str>, head: bool) -> GraphCommit {
    GraphCommit {
        sha: sha.to_string(),
        parents: parent.into_iter().map(str::to_string).collect(),
        head,
        ..GraphCommit::default()
    }
}

/// A linear history of `depth` commits, newest first.
fn detail(depth: usize) -> String {
    let shas: Vec<String> = (0..=depth).map(|n| format!("c{n}")).collect();
    let commits = (0..depth)
        .map(|n| commit(&shas[n], Some(&shas[n + 1]), n == 0))
        .collect();
    let detail = RepoDetail {
        path: A.to_string(),
        commits,
        head: Some(commit("c0", Some("c1"), true)),
        ..RepoDetail::default()
    };
    serde_json::to_string(&detail).unwrap()
}

fn opened(depth: usize) -> Rig {
    let rig = Rig::with_repos(&[repo("a")]);
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.engine.prints(&detail(depth));
    rig.run(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    rig
}

#[test]
fn a_deeper_page_sends_only_the_rows_it_adds() {
    let rig = opened(3);
    assert_eq!(rig.seen().graph.len(), 3);
    rig.seen().pages.clear();

    // A deeper reading of the same history.
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.engine.prints(&detail(5));
    rig.start(|ctx| async move { router::follow(&ctx, FollowUp::RefreshDetails).await });
    rig.finish_work();
    let seen = rig.seen();
    let page = seen.pages.last().expect("a page");
    assert_eq!((page.keep, page.rows.len()), (3, 2));
    assert_eq!(seen.graph.len(), 5);
    assert_eq!(seen.graph[0].lane.color, 0);
    assert!(page.pinned.is_none(), "HEAD is in the window");
}

#[test]
fn a_commit_expands_collapses_and_is_forgotten_after_history_moves() {
    let rig = opened(2);
    let shown = CommitDetail {
        sha: "c0".to_string(),
        subject: "s".to_string(),
        body: "b".to_string(),
        ..CommitDetail::default()
    };
    rig.engine.prints(&serde_json::to_string(&shown).unwrap());
    rig.run_here(HistoryIntent::ToggleCommit {
        sha: "c0".to_string(),
    });
    let view = rig.seen().history.clone().unwrap();
    assert_eq!(view.expanded.as_deref(), Some("c0"));
    assert_eq!(view.commit.unwrap().message, "s\n\nb");

    rig.run_here(HistoryIntent::ToggleCommit {
        sha: "c0".to_string(),
    });
    assert_eq!(rig.seen().history.as_ref().unwrap().expanded, None);

    rig.engine.answer(&[], Err("gone".to_string()));
    rig.run_here(HistoryIntent::ToggleCommit {
        sha: "c1".to_string(),
    });
    let view = rig.seen().history.clone().unwrap();
    assert!(
        view.commit.is_none() && !view.loading,
        "an unreadable commit says so"
    );

    rig.start(|ctx| async move {
        router::follow(&ctx, FollowUp::HistoryRewritten("/code/other".to_string())).await
    });
    rig.finish_work();
    assert!(rig.seen().history.as_ref().unwrap().expanded.is_some());
    rig.start(|ctx| async move {
        router::follow(&ctx, FollowUp::HistoryRewritten(A.to_string())).await
    });
    rig.finish_work();
    assert_eq!(rig.seen().history.as_ref().unwrap().expanded, None);
}

fn expand(rig: &Rig, sha: &str) {
    rig.here(HistoryIntent::ToggleCommit {
        sha: sha.to_string(),
    });
}

fn read_commit(sha: &str) -> String {
    let detail = CommitDetail {
        sha: sha.to_string(),
        subject: sha.to_string(),
        ..CommitDetail::default()
    };
    serde_json::to_string(&detail).unwrap()
}

#[test]
fn a_commit_answer_counts_only_for_the_commit_still_expanded() {
    let rig = opened(3);
    expand(&rig, "c0");
    expand(&rig, "c1");
    rig.engine.prints(&read_commit("c1"));
    rig.work_newest();
    rig.engine.prints(&read_commit("c0"));
    rig.finish_work();
    let view = rig.seen().history.clone().unwrap();
    assert_eq!(view.expanded.as_deref(), Some("c1"));
    assert_eq!(view.commit.unwrap().message, "c1");

    expand(&rig, "c2");
    expand(&rig, "c2");
    let view = rig.seen().history.clone().unwrap();
    assert!(
        view.expanded.is_none() && !view.loading,
        "collapsed while it was read"
    );
    rig.engine.prints(&read_commit("c2"));
    rig.finish_work();
    assert!(rig.seen().history.as_ref().unwrap().commit.is_none());
}

#[test]
fn the_expanded_commit_goes_when_head_moves_even_past_a_failed_read() {
    let rig = opened(2);
    rig.engine.prints(&read_commit("c1"));
    expand(&rig, "c1");
    rig.finish_work();
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    let refresh = |rig: &Rig| {
        rig.start(|ctx| async move { router::follow(&ctx, FollowUp::RefreshDetails).await });
        rig.finish_work();
    };

    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.engine.answer(&[], Err("locked".to_string()));
    refresh(&rig);
    assert!(rig.seen().history.as_ref().unwrap().expanded.is_some());

    let moved = RepoDetail {
        path: A.to_string(),
        commits: vec![commit("c9", Some("c0"), true)],
        head: Some(commit("c9", Some("c0"), true)),
        ..RepoDetail::default()
    };
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.engine.prints(&serde_json::to_string(&moved).unwrap());
    refresh(&rig);
    assert_eq!(rig.seen().history.as_ref().unwrap().expanded, None);
}
