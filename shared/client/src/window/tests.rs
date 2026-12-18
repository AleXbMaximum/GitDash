use super::details;
use crate::api::details::DetailsIntent;
use crate::api::repository_catalog::CatalogIntent;
use crate::api::repository_filter::FilterIntent;
use crate::api::window::WindowIntent;
use crate::store::testing::{list, repo, Rig};
use gitdash_core::{FileDiff, GraphCommit, Repo, RepoDetail, RepoDiff};
use gitdash_rules::details::{DockTab, Source, Tab};
use gitdash_rules::repository_filter::choices::StatusFilter;
use serde_json::{json, Value};

const A: &str = "/code/a";
const B: &str = "/code/b";
const C: &str = "/code/c";

fn open(path: &str) -> DetailsIntent {
    DetailsIntent::OpenDetails {
        path: path.to_string(),
    }
}

fn detail(path: &str, commits: usize) -> String {
    let commit = |number: usize| GraphCommit {
        sha: format!("{number:040}"),
        ..GraphCommit::default()
    };
    let detail = RepoDetail {
        path: path.to_string(),
        commits: (0..commits).map(commit).collect(),
        ..RepoDetail::default()
    };
    serde_json::to_string(&detail).unwrap()
}

fn diff(files: &[&str]) -> String {
    let file = |name: &&str| FileDiff {
        file: name.to_string(),
        ..FileDiff::default()
    };
    let diff = RepoDiff {
        files: files.iter().map(file).collect(),
        ..RepoDiff::default()
    };
    serde_json::to_string(&diff).unwrap()
}

/// The answers behind one reading of an open repository, in the order they are asked for.
fn answer_read(rig: &Rig, path: &str, commits: usize) {
    rig.engine.prints(&diff(&["staged.txt"]));
    rig.engine.prints(&diff(&["changed.txt"]));
    rig.engine.prints(&detail(path, commits));
}

/// Details open on `a`, with this many commits in its first page.
fn opened(commits: usize) -> Rig {
    let rig = Rig::with_repos(&[repo("a"), repo("b"), repo("c")]);
    answer_read(&rig, A, commits);
    rig.run(open(A));
    rig.engine.calls.lock().unwrap().clear();
    rig
}

fn files(rig: &Rig) -> Option<Vec<String>> {
    let seen = rig.seen();
    let files = seen.diffs.as_ref()?.iter();
    Some(files.map(|entry| entry.file.clone()).collect())
}

#[test]
fn opening_reads_the_repository_and_its_changes() {
    let rig = opened(3);
    assert_eq!(files(&rig).unwrap(), ["staged.txt", "changed.txt"]);
    let seen = rig.seen();
    let staged: Vec<bool> = seen
        .diffs
        .iter()
        .flatten()
        .map(|file| file.staged)
        .collect();
    assert_eq!(staged, [true, false]);
    assert_eq!(seen.details().path, A);
    assert!(!seen.details().loading && !seen.details().diffs.loading);
    assert!(seen.changes.is_some());
}

#[test]
fn an_answer_about_the_repository_before_is_not_shown() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    answer_read(&rig, A, 1);
    rig.send(open(A));
    rig.send(open(B));
    answer_read(&rig, B, 2);
    for _ in 0..3 {
        rig.work();
    }
    assert!(rig.seen().changes.is_none(), "that was about a");
    assert!(rig.seen().details().loading);
    rig.finish_work();
    assert!(rig.seen().changes.is_some());
    assert_eq!(rig.seen().details().path, B);
}

#[test]
fn half_a_diff_is_no_diff() {
    type Answers = fn(&Rig);
    let cases: [(&str, Answers, &str); 3] = [
        (
            "no staged half",
            |rig| {
                rig.engine.prints("");
                rig.engine.prints(&diff(&["x"]));
            },
            "The engine returned no diff.",
        ),
        (
            "no other half",
            |rig| {
                rig.engine.prints(&diff(&["x"]));
                rig.engine.prints("");
            },
            "The engine returned no diff.",
        ),
        (
            "a half that failed",
            |rig| {
                rig.engine.answer(&[], Err("diff failed".to_string()));
                rig.engine.prints(&diff(&["x"]));
            },
            "diff failed",
        ),
    ];
    for (name, answer, error) in cases {
        let rig = opened(1);
        answer(&rig);
        rig.run(DetailsIntent::ReloadDiffs);
        assert_eq!(files(&rig), None, "{name}");
        let shown = rig.seen().details().diffs.error.clone();
        assert_eq!(shown.as_deref(), Some(error), "{name}");

        rig.engine.prints(&diff(&[]));
        rig.engine.prints(&diff(&[]));
        rig.run(DetailsIntent::ReloadDiffs);
        assert_eq!(files(&rig), Some(Vec::new()), "{name}");
        assert_eq!(rig.seen().details().diffs.error, None, "{name}");
    }
}

#[test]
fn a_stash_shows_its_own_files_until_it_is_left() {
    let rig = opened(1);
    rig.send(DetailsIntent::ShowSource {
        source: Source::Stash,
    });
    rig.engine.prints(&diff(&["stashed.txt"]));
    rig.run(DetailsIntent::ShowStash {
        sha: Some("sha1".to_string()),
    });
    assert_eq!(rig.engine.asked(&["--diff-rev", "sha1"]), 1);
    assert_eq!(files(&rig).unwrap(), ["stashed.txt"]);

    // Applying an entry keeps it, so the pane beside the list must not change to other files.
    rig.engine.prints(&detail(A, 1));
    rig.run(DetailsIntent::ReloadDetails);
    assert_eq!(files(&rig).unwrap(), ["stashed.txt"]);

    rig.engine.prints(&diff(&["staged.txt"]));
    rig.engine.prints(&diff(&[]));
    rig.run(DetailsIntent::ShowSource {
        source: Source::Changes,
    });
    assert_eq!(files(&rig).unwrap(), ["staged.txt"]);
    assert_eq!(rig.seen().details().stash, None);
}

#[test]
fn the_graph_knows_whether_it_shows_everything() {
    let complete = |rig: &Rig| rig.seen().details().graph.complete;
    assert!(complete(&opened(37)), "a short page is the end");
    // Worth one more read when the history is exactly one page long. The alternative hides commits.
    let rig = opened(100);
    assert!(!complete(&rig));

    rig.send(DetailsIntent::GrowGraph { all: false });
    rig.send(DetailsIntent::GrowGraph { all: false });
    assert!(rig.seen().details().graph.growing);
    assert!(!complete(&rig), "the rows on screen are still the same 100");
    rig.engine.prints(&detail(A, 150));
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--detail"]), 1, "one press at a time");
    assert_eq!(rig.engine.asked(&["--graph-limit", "400"]), 1);
    assert!(complete(&rig) && !rig.seen().details().graph.growing);

    answer_read(&rig, A, 150);
    rig.run(DetailsIntent::ReloadDetails);
    assert_eq!(rig.engine.asked(&["--graph-limit", "400"]), 2);

    let whole = opened(100);
    whole.engine.prints(&detail(A, 100));
    whole.run(DetailsIntent::GrowGraph { all: true });
    assert_eq!(whole.engine.asked(&["--graph-limit", "0"]), 1);
    assert!(
        complete(&whole),
        "nothing was held back, however long it is"
    );
}

#[test]
fn stepping_follows_the_list_even_after_the_repository_left_it() {
    let steps = |rig: &Rig| {
        let seen = rig.seen();
        let details = seen.details();
        (details.previous.path.clone(), details.next.path.clone())
    };
    let path = |path: &str| Some(path.to_string());

    let rig = Rig::with_repos(&[repo("a"), repo("b"), repo("c")]);
    answer_read(&rig, B, 1);
    rig.run(open(B));
    assert_eq!(steps(&rig), (path(A), path(C)));
    rig.send(FilterIntent::Hide {
        path: B.to_string(),
        on: true,
    });
    assert_eq!(steps(&rig), (path(A), path(C)), "from where it stood");
    rig.send(FilterIntent::Hide {
        path: A.to_string(),
        on: true,
    });
    assert_eq!(steps(&rig), (None, path(C)));
}

#[test]
fn the_last_uncommitted_repository_says_the_list_is_done() {
    let dirty = Repo {
        unstaged: 1,
        ..repo("a")
    };
    let rig = Rig::with_repos(&[dirty, repo("b")]);
    // A clean pin stays visible without counting as another repository to edit.
    rig.send(FilterIntent::Pin {
        path: B.to_string(),
        on: true,
    });
    rig.send(FilterIntent::ToggleStatus {
        additive: false,
        status: StatusFilter::Dirty,
    });
    answer_read(&rig, A, 1);
    rig.run(open(A));
    assert_eq!(rig.seen().details().nothing_left, None);

    rig.engine.prints(&list(&[repo("a"), repo("b")]));
    rig.engine.prints("[]");
    rig.run(CatalogIntent::Rescan);
    assert!(rig.seen().details().nothing_left.is_some());
}

#[test]
fn a_receipt_belongs_to_the_repository_that_is_open() {
    let rig = opened(1);
    let receipt = |path: &str| {
        gitdash_rules::operation::receipt::Receipt::from(&gitdash_core::OpResult::new(
            path,
            "a",
            gitdash_core::Status::Committed,
            "Committed",
        ))
    };
    let (other, own) = (receipt(B), receipt(A));
    rig.turn(move |ctx| details::set_receipt(ctx, other));
    assert_eq!(rig.seen().details().receipt, None);
    rig.turn(move |ctx| details::set_receipt(ctx, own));
    assert!(rig.seen().details().receipt.is_some());
    rig.turn(|ctx| details::forget_receipt(ctx, &[A.to_string()]));
    assert_eq!(rig.seen().details().receipt, None);
}

#[test]
fn the_dock_comes_back_as_it_was_left() {
    let rig = opened(1);
    rig.send(DetailsIntent::PickDock { tab: DockTab::Term });
    rig.send(DetailsIntent::SetDockHeight { height: 300 });
    rig.send(DetailsIntent::ShowTab { tab: Tab::Graph });
    let saved = rig.saved();
    assert_eq!(
        (&saved["dockOpen"], &saved["dockTab"], &saved["dockHeight"]),
        (&json!(true), &json!("term"), &json!(300))
    );
    assert_eq!(rig.seen().details().tab, Tab::Graph);

    rig.send(DetailsIntent::PickDock { tab: DockTab::Term });
    assert!(!rig.seen().details().dock.open, "the same tab closes it");
}

#[test]
fn a_shortcut_that_another_app_holds_stays_wanted() {
    let rig = Rig::new();
    rig.send(WindowIntent::ReportGlobalShortcut {
        error: Some("occupied".to_string()),
    });
    let shortcut = rig.seen().window.as_ref().unwrap().shortcut.clone();
    assert!(shortcut.on);
    let error = shortcut.error.unwrap();
    assert!(error.contains(&shortcut.keys) && error.contains("(occupied)"));
    assert_eq!(rig.saved(), Value::Null);

    rig.send(WindowIntent::SetGlobalShortcut { on: false });
    assert_eq!(rig.seen().window.as_ref().unwrap().shortcut.error, None);
    assert_eq!(rig.saved()["globalHotkey"], json!(false));
}
