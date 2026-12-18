use super::checkout::checkout;
use super::scan::{self, Others};
use crate::api::details::DetailsIntent;
use crate::api::repository_catalog::CatalogIntent;
use crate::api::window::WindowIntent;
use crate::operations::run::Lease;
use crate::operations::Holding;
use crate::store::testing::{list, repo, result, Rig};
use gitdash_core::Repo;
use serde_json::json;

const PROBE: &str = "--probe";

fn at(path: &str) -> Repo {
    let name = path.rsplit('/').next().unwrap();
    Repo {
        path: path.to_string(),
        ..repo(name)
    }
}

fn moved(name: &str) -> Repo {
    Repo {
        head_oid: "f".repeat(40),
        ahead: 1,
        ..repo(name)
    }
}

/// Settings with these folders and remembered repositories, and a client that has read them.
fn opened(folders: &[&str], repos: &[Repo]) -> Rig {
    let known: Vec<&str> = repos.iter().map(|repo| repo.path.as_str()).collect();
    let settings = json!({ "roots": folders, "repoPaths": known }).to_string();
    let rig = Rig::with_settings(Some(&settings));
    rig.engine.prints(&list(repos));
    rig.engine.prints("[]");
    rig.start(scan::start);
    rig.finish_work();
    rig
}

#[test]
fn a_start_asks_about_the_known_repositories_and_looks_for_them_only_when_there_are_none() {
    let known = opened(&["/code"], &[repo("a")]);
    assert_eq!(known.engine.asked(&[PROBE]), 1);
    assert_eq!(known.seen().paths(), ["/code/a"]);

    let first = Rig::with_repos(&[repo("a")]);
    assert_eq!(first.seen().paths(), ["/code/a"]);
    assert_eq!(first.saved()["repoPaths"], json!(["/code/a"]));
}

#[test]
fn a_workflow_stops_when_its_repository_cannot_be_read_again() {
    let rig = Rig::with_repos(&[repo("a")]);
    let paths = || vec!["/code/a".to_string()];

    rig.engine.answer(&[], Err("engine exited 2".to_string()));
    let failed = rig.start(|ctx| async move { scan::probe_for_workflow(&ctx, paths()).await });
    rig.finish_work();
    assert_eq!(failed.take(), Some(None));
    assert_eq!(
        rig.seen().catalog().error.as_deref(),
        Some("engine exited 2")
    );
    assert_eq!(rig.seen().paths(), ["/code/a"]);

    rig.engine.prints(&list(&[moved("a")]));
    let read = rig.start(|ctx| async move { scan::probe_for_workflow(&ctx, paths()).await });
    rig.finish_work();
    assert_eq!(read.take(), Some(Some(vec![moved("a")])));
    assert!(!rig.seen().rows["/code/a"].badges.is_empty());
}

#[test]
fn an_ordinary_second_look_that_fails_says_nothing_and_changes_nothing() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.engine.answer(&[], Err("engine exited 2".to_string()));
    let read = rig
        .start(|ctx| async move { scan::reprobe(&ctx, vec!["/code/a".to_string()], None).await });
    rig.finish_work();
    assert_eq!(read.take(), Some(false));
    assert_eq!(rig.seen().catalog().error, None);
    assert_eq!(rig.seen().paths(), ["/code/a"]);
}

#[test]
fn nothing_is_read_again_before_the_first_scan_has_finished() {
    let rig = Rig::new();
    let read = rig
        .start(|ctx| async move { scan::reprobe(&ctx, vec!["/code/a".to_string()], None).await });
    assert_eq!(read.take(), Some(false));
    assert_eq!(rig.engine.call_count(), 0);
}

#[test]
fn removing_a_folder_keeps_what_the_others_still_cover() {
    type Paths = &'static [&'static str];
    let cases: [(&str, Paths, Paths, &str, Paths); 4] = [
        (
            "the others stay",
            &["/Users/x/Code", "/Users/x/Work"],
            &["/Users/x/Code/kept", "/Users/x/Work/dropped"],
            "/Users/x/Work",
            &["/Users/x/Code/kept"],
        ),
        (
            "a folder picker and Git spell the same folder differently",
            &["D:\\Code", "D:\\Work"],
            &["D:/Code/kept", "D:/Work/dropped"],
            "D:\\Work",
            &["D:/Code/kept"],
        ),
        (
            "a folder inside another one",
            &["/code", "/code/team"],
            &["/code/team/kept"],
            "/code/team",
            &["/code/team/kept"],
        ),
        (
            "a folder that was never added",
            &["/code"],
            &["/code/a"],
            "/elsewhere",
            &["/code/a"],
        ),
    ];
    for (name, folders, paths, removed, kept) in cases {
        let repos: Vec<Repo> = paths.iter().map(|path| at(path)).collect();
        let rig = opened(folders, &repos);
        rig.engine.prints("[]");
        rig.run(CatalogIntent::RemoveFolder {
            path: removed.to_string(),
        });
        assert_eq!(rig.seen().paths(), kept, "{name}");
        assert_eq!(rig.saved()["repoPaths"], json!(kept), "{name}");
    }
}

#[test]
fn an_answer_that_lands_after_its_folder_was_removed_does_not_bring_it_back() {
    for intent in [true, false] {
        let repos = [at("/code/kept"), at("/work/dropped")];
        let rig = opened(&["/code", "/work"], &repos);
        rig.engine.prints(&list(&repos));
        rig.engine.prints("[]");
        if intent {
            rig.send(CatalogIntent::Rescan);
        } else {
            rig.start(|ctx| async move { scan::refresh(&ctx, None).await });
        }
        assert!(rig.seen().catalog().scanning);
        rig.send(CatalogIntent::RemoveFolder {
            path: "/work".to_string(),
        });
        rig.engine.prints("[]");
        rig.finish_work();
        assert_eq!(rig.seen().paths(), ["/code/kept"]);
        assert_eq!(rig.seen().catalog().folders, ["/code"]);
    }
}

#[test]
fn a_checkout_an_agent_made_is_forgotten_even_when_it_was_known_before() {
    let agent = Repo {
        agent_checkout: true,
        ..at("/code/a/.claude/worktrees/x")
    };
    let rig = opened(&["/code"], &[repo("a"), agent]);
    assert_eq!(rig.seen().paths(), ["/code/a"]);
    assert_eq!(rig.saved()["repoPaths"], json!(["/code/a"]));
}

#[test]
fn adding_a_folder_looks_only_in_it_and_keeps_the_rest() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.engine.prints(&list(&[at("/work/b")]));
    rig.engine.prints("[]");
    rig.run(CatalogIntent::AddFolder {
        path: "/work".to_string(),
    });
    assert_eq!(rig.seen().paths(), ["/code/a", "/work/b"]);
    assert_eq!(rig.engine.asked(&["--root", "/code", "--json"]), 1);
    assert_eq!(rig.saved()["roots"], json!(["/code", "/work"]));
}

#[test]
fn a_failed_scan_says_why_and_keeps_the_list() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.engine.answer(&[], Err("no such folder".to_string()));
    rig.run(CatalogIntent::Rescan);
    let seen = rig.seen();
    assert_eq!(seen.paths(), ["/code/a"]);
    assert_eq!(seen.catalog().error.as_deref(), Some("no such folder"));
    assert!(!seen.catalog().scanning);
}

/// Open Details on `/code/a`, with the engine's answers for it.
fn open_details(rig: &Rig) {
    answer_details(rig);
    rig.run(DetailsIntent::OpenDetails {
        path: "/code/a".to_string(),
    });
    rig.engine.calls.lock().unwrap().clear();
}

fn answer_details(rig: &Rig) {
    // Two halves of the diff, then the detail, in the order they are asked for.
    rig.engine.prints("{}");
    rig.engine.prints("");
    rig.engine.prints("");
}

#[test]
fn a_change_made_by_another_program_reaches_the_row_and_the_open_details() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    open_details(&rig);
    assert_eq!(rig.seen().details().outside_changes, 0);

    rig.engine.prints(&list(&[moved("a")]));
    answer_details(&rig);
    rig.watcher.notice(&["/code/a"], &[]);
    rig.turn(|_| {});
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--detail"]), 1);
    assert_eq!(rig.engine.asked(&["--diff"]), 2);
    assert_eq!(rig.seen().details().outside_changes, 1);

    rig.engine.prints(&list(&[moved("b")]));
    rig.watcher.notice(&["/code/b"], &[]);
    rig.turn(|_| {});
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--detail"]), 1, "Details is not about b");
}

#[test]
fn a_change_noticed_during_an_operation_is_left_to_that_operation() {
    let rig = Rig::with_repos(&[repo("a")]);
    open_details(&rig);
    let lease = rig.start(|ctx| async move { Lease::take(&ctx, None, Holding::Transaction).ok() });
    rig.watcher.notice(&["/code/a"], &[]);
    rig.turn(|_| {});
    rig.finish_work();
    assert_eq!(rig.engine.call_count(), 0);
    drop(lease);
}

#[test]
fn new_ignore_rules_are_asked_for_again() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.engine.prints(&list(&[repo("a")]));
    rig.engine
        .prints(r#"[{"path":"/code/a","rel":"a","ignored":["target"],"message":""}]"#);
    rig.watcher.notice(&["/code/a"], &["/code/a"]);
    rig.turn(|_| {});
    rig.finish_work();
    assert_eq!(*rig.watcher.ignored.lock().unwrap(), ["target"]);
    assert_eq!(*rig.watcher.starts.lock().unwrap(), 2);
}

#[test]
fn the_watcher_follows_the_switch() {
    let rig = Rig::with_repos(&[repo("a")]);
    assert!(rig.watcher.is_watching());
    rig.run(CatalogIntent::WatchLocalChanges { on: false });
    assert!(!rig.watcher.is_watching());
    assert!(!rig.seen().catalog().watching);
    assert_eq!(rig.saved()["watchLocal"], json!(false));
}

#[test]
fn hiding_the_window_overtakes_a_show_that_is_still_waiting() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.run(WindowIntent::SetWindowVisible { on: false });
    assert!(!rig.watcher.is_watching());

    // Coming back waits here for what Git ignores.
    rig.engine.prints("[]");
    rig.send(WindowIntent::SetWindowVisible { on: true });
    rig.send(WindowIntent::SetWindowVisible { on: false });
    rig.finish_work();
    assert!(!rig.watcher.is_watching());
    assert_eq!(
        rig.engine.asked(&[PROBE]),
        0,
        "a hidden window reads nothing"
    );
    assert!(!rig.seen().window.as_ref().unwrap().visible);
}

#[test]
fn coming_back_watches_again_and_reads_everything_before_it_counts_as_visible() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.run(WindowIntent::SetWindowVisible { on: false });
    rig.engine.prints("[]");
    rig.engine.prints(&list(&[moved("a")]));
    rig.engine.prints("[]");
    rig.send(WindowIntent::SetWindowVisible { on: true });
    while rig.engine.asked(&[PROBE]) == 0 {
        assert!(!rig.seen().window.as_ref().unwrap().visible);
        assert!(rig.work());
    }
    rig.finish_work();
    assert!(rig.watcher.is_watching());
    assert!(rig.seen().window.as_ref().unwrap().visible);
}

#[test]
fn switching_a_branch_holds_one_lease_until_everything_has_been_read_again() {
    let rig = Rig::with_repos(&[repo("a")]);
    open_details(&rig);
    rig.engine.streams(&[&result("/code/a", "switched")]);
    rig.engine.prints(&list(&[moved("a")]));
    answer_details(&rig);
    rig.engine.prints("[]");
    let switching = rig.start(|ctx| checkout(ctx, "/code/a".to_string(), "side".to_string()));
    let taken = || {
        let taken =
            rig.start(|ctx| async move { Lease::take(&ctx, None, Holding::Transaction).is_ok() });
        taken.take()
    };
    while switching.borrow().is_none() {
        assert_eq!(taken(), Some(false));
        assert!(rig.work());
    }
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--checkout", "side"]), 1);
    assert_eq!(rig.engine.asked(&[PROBE]), 1);
    assert_eq!(rig.engine.asked(&["--detail"]), 1);
    assert_eq!(taken(), Some(true));
}

#[test]
fn an_operation_reads_the_list_again_under_its_own_lease_while_others_wait() {
    let rig = Rig::with_repos(&[repo("a")]);
    let lease = rig.start(|ctx| async move { Lease::take(&ctx, None, Holding::Transaction).ok() });
    let lease = lease.take().flatten().unwrap();
    rig.run(CatalogIntent::Rescan);
    assert_eq!(rig.engine.call_count(), 0, "nobody else may read now");

    rig.engine.prints(&list(&[moved("a")]));
    rig.engine.prints("[]");
    let id = lease.id();
    rig.start(move |ctx| async move { scan::rescan(&ctx, Others::Forget, Some(id)).await });
    rig.finish_work();
    assert!(!rig.seen().rows["/code/a"].badges.is_empty());
}

#[test]
fn only_what_changed_is_sent_again() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    rig.sink.take();
    rig.engine.prints(&list(&[moved("a"), repo("b")]));
    rig.engine.prints("[]");
    rig.run(CatalogIntent::Rescan);
    let changes = format!("{:?}", rig.sink.take());
    assert!(changes.contains("/code/a"));
    assert!(!changes.contains("path: \"/code/b\""), "{changes}");
}

#[test]
fn roots_added_during_discovery_are_scanned_afterwards() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.run(CatalogIntent::WatchLocalChanges { on: false });
    rig.engine.prints(&list(&[at("/work/b")]));
    rig.engine.prints(&list(&[at("/more/c")]));
    rig.send(CatalogIntent::AddFolder {
        path: "/work".into(),
    });
    rig.send(CatalogIntent::AddFolders {
        paths: vec!["/more/".into(), "/more".into(), "/removed".into()],
    });
    rig.send(CatalogIntent::RemoveFolder {
        path: "/removed".into(),
    });
    rig.finish_work();
    assert_eq!(rig.seen().paths(), ["/code/a", "/more/c", "/work/b"]);
    assert_eq!(rig.saved()["pendingRoots"], json!([]));
}

#[test]
fn a_blocking_lease_defers_discovery_and_a_restart_retries_failed_roots() {
    let rig = Rig::with_repos(&[repo("a")]);
    let id = Lease::take(rig.ctx(), None, Holding::Transaction)
        .unwrap()
        .into_id();
    rig.run(CatalogIntent::AddFolder {
        path: "/work".into(),
    });
    assert_eq!(rig.engine.asked(&["/work"]), 0);
    rig.engine.answer(&[], Err("unavailable".into()));
    rig.turn(move |ctx| ctx.update(|s| s.operations.end(id)));
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["/work"]), 1);
    assert_eq!(rig.saved()["pendingRoots"], json!(["/work"]));
    assert!(rig.seen().catalog().notes.contains("Rescan"));
    let next = Rig::with_settings(Some(&rig.saved().to_string()));
    next.engine.prints(&list(&[repo("a")]));
    next.engine.prints("[]");
    next.engine.prints(&list(&[at("/work/b")]));
    next.engine.prints("[]");
    next.start(scan::start);
    next.finish_work();
    assert_eq!(next.seen().paths(), ["/code/a", "/work/b"]);
}

#[test]
fn a_second_root_does_not_hide_a_failed_root_and_rescan_retries_it() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.run(CatalogIntent::WatchLocalChanges { on: false });
    rig.engine.answer(&[], Err("offline".into()));
    rig.run(CatalogIntent::AddFolder {
        path: "/offline".into(),
    });
    rig.engine.prints(&list(&[at("/more/c")]));
    rig.run(CatalogIntent::AddFolder {
        path: "/more".into(),
    });
    assert!(rig.seen().catalog().notes.contains("/offline"));
    assert_eq!(rig.engine.asked(&["/offline"]), 1);
    rig.engine
        .prints(&list(&[repo("a"), at("/more/c"), at("/offline/b")]));
    rig.run(CatalogIntent::Rescan);
    assert!(rig.seen().paths().contains(&"/offline/b"));
    assert!(rig.seen().catalog().notes.is_empty());
    assert_eq!(rig.saved()["pendingRoots"], json!([]));
}

#[test]
fn partial_discovery_retries_only_inaccessible_roots_after_restart() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.run(CatalogIntent::WatchLocalChanges { on: false });
    rig.engine.says(
        &json!({"repositories":[at("/more/c")],"unavailable":[1]}).to_string(),
        "offline",
        true,
    );
    rig.run(CatalogIntent::AddFolders {
        paths: vec!["/more".into(), "/offline".into(), "/empty".into()],
    });
    assert_eq!(rig.saved()["pendingRoots"], json!(["/offline"]));
    assert_eq!(rig.seen().paths(), ["/code/a", "/more/c"]);
    let next = Rig::with_settings(Some(&rig.saved().to_string()));
    next.engine.prints(&list(&[repo("a"), at("/more/c")]));
    next.engine.prints(&list(&[at("/offline/b")]));
    next.start(scan::start);
    next.finish_work();
    assert_eq!(next.seen().paths(), ["/code/a", "/more/c", "/offline/b"]);
    assert_eq!(next.saved()["pendingRoots"], json!([]));
}
