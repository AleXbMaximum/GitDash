use super::checks;
use crate::api::details::DetailsIntent;
use crate::api::operations::OperationsIntent;
use crate::api::patch::PlatformEffect;
use crate::api::remote_sync::RemoteSyncIntent;
use crate::api::repository_catalog::CatalogIntent;
use crate::api::repository_filter::FilterIntent;
use crate::api::window::{DialogContent, DialogKind, WindowIntent};
use crate::ports::credential_store::StoredAccount;
use crate::store::testing::{list, repo, result, Rig};
use gitdash_core::{PushAccess, Repo, RepoDetail};
use gitdash_rules::commands::WindowCommand;
use gitdash_rules::dialog::CountdownEnd;
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::remote_sync::resolution::Method;
use gitdash_rules::repository_catalog::row::Access;
use serde_json::json;
use std::time::Duration;

const A: &str = "/code/a";
const B: &str = "/code/b";

/// A repository whose branch, remote and commits are all known, so that a change to it can be held
/// to them.
fn pinned(name: &str, ahead: i64, behind: i64) -> Repo {
    Repo {
        upstream_local_ref: "refs/remotes/origin/main".to_string(),
        upstream_remote: "origin".to_string(),
        upstream_remote_ref: "refs/heads/main".to_string(),
        head_oid: "1".repeat(40),
        upstream_oid: "2".repeat(40),
        ahead,
        behind,
        ..repo(name)
    }
}

fn guard(repo: &Repo) -> [String; 8] {
    [
        "--expected-state",
        &repo.path,
        &repo.branch,
        &repo.upstream_local_ref,
        &repo.upstream_remote,
        &repo.upstream_remote_ref,
        &repo.head_oid,
        &repo.upstream_oid,
    ]
    .map(str::to_string)
}

/// What a plan needs of the engine: the fetch, and the repositories as it left them.
fn fetch_finds(rig: &Rig, repos: &[Repo]) {
    let fetched: Vec<String> = repos
        .iter()
        .map(|repo| result(&repo.path, "fetched"))
        .collect();
    let fetched: Vec<&str> = fetched.iter().map(String::as_str).collect();
    rig.engine.streams(&fetched);
    rig.engine.prints(&list(repos));
}

/// What a batch needs of it: the results, the list, and which files to ignore.
fn batch_ends(rig: &Rig, results: &[(&str, &str)], repos: &[Repo]) {
    let results: Vec<String> = results
        .iter()
        .map(|(path, status)| result(path, status))
        .collect();
    let results: Vec<&str> = results.iter().map(String::as_str).collect();
    rig.engine.streams(&results);
    rig.engine.prints(&list(repos));
    rig.engine.prints("[]");
}

fn answer(rig: &Rig, choice: u32) {
    let number = rig.seen().dialog().number;
    rig.run(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: Vec::new(),
        choice,
    });
}

fn receipt(rig: &Rig, path: &str) -> Receipt {
    rig.seen().receipts[path].clone()
}

/// The calls that hold this word.
fn calls(rig: &Rig, word: &str) -> Vec<Vec<String>> {
    let calls = rig.engine.calls.lock().unwrap();
    let calls = calls
        .iter()
        .filter(|call| call.iter().any(|argument| argument == word));
    calls.cloned().collect()
}

fn guards(call: &[String]) -> &[String] {
    let first = call
        .iter()
        .position(|argument| argument == "--expected-state");
    first.map_or(&[], |first| &call[first..])
}

fn batch(rig: &Rig, command: WindowCommand) -> RemoteSyncIntent {
    rig.send(FilterIntent::SelectVisible { on: true });
    RemoteSyncIntent::Batch {
        command,
        generation: rig.seen().listing().batch_generation,
    }
}

#[test]
fn turning_on_auto_stash_asks_first_and_turning_it_off_does_not() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.send(RemoteSyncIntent::SetAutoStash { on: true });
    assert_eq!(rig.seen().dialog().kind, DialogKind::AutoStash);
    assert!(!rig.ctx().read(|state| state.remote_sync.auto_stash));

    answer(&rig, 0);
    assert!(rig.seen().dialog.is_none());
    assert_eq!(rig.saved()["autoStash"], json!(true));

    rig.send(RemoteSyncIntent::SetAutoStash { on: false });
    assert!(rig.seen().dialog.is_none());
    assert_eq!(rig.saved()["autoStash"], json!(false));
}

#[test]
fn a_fetch_reads_the_list_again_and_leaves_its_receipts() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    batch_ends(&rig, &[(A, "fetched")], &[repo("a"), repo("b")]);
    rig.send(FilterIntent::SelectVisible { on: false });
    rig.send(FilterIntent::Select {
        path: A.into(),
        on: true,
    });
    let generation = rig.seen().listing().batch_generation;
    rig.run(RemoteSyncIntent::FetchSelection { generation });
    assert_eq!(rig.engine.asked(&["--fetch-only", "--repo", A]), 1);
    assert_eq!(rig.engine.asked(&["--probe"]), 1);
    assert!(rig.seen().receipts.contains_key(A));
}

#[test]
fn nothing_starts_while_a_scan_runs_or_for_no_repository() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0)]);
    rig.send(FilterIntent::SelectVisible { on: false });
    let generation = rig.seen().listing().batch_generation;
    rig.send(RemoteSyncIntent::FetchSelection { generation });
    rig.send(RemoteSyncIntent::Batch {
        command: WindowCommand::Push,
        generation,
    });
    rig.send(FilterIntent::SelectVisible { on: true });
    let generation = rig.seen().listing().batch_generation;
    rig.send(CatalogIntent::Rescan);
    let path = || A.to_string();
    rig.send(RemoteSyncIntent::FetchSelection { generation });
    rig.send(RemoteSyncIntent::Pull {
        generation: 1,
        path: path(),
    });
    rig.send(RemoteSyncIntent::Push {
        generation: 1,
        path: path(),
    });
    rig.send(RemoteSyncIntent::Sync {
        generation: 1,
        path: path(),
    });
    rig.send(RemoteSyncIntent::Resolve { path: path() });
    rig.send(RemoteSyncIntent::FetchAllRemotes { path: path() });
    let access = Access::Readonly;
    rig.send(RemoteSyncIntent::SetPushAccess {
        path: path(),
        access,
    });
    rig.engine.prints(&list(&[repo("a")]));
    rig.engine.prints("[]");
    rig.finish_work();
    assert_eq!(rig.engine.call_count(), 2, "only the scan itself");
}

#[test]
fn a_press_in_details_counts_from_what_details_shows() {
    // The list still says that this one is level. Details has read it again since.
    let rig = Rig::with_repos(&[pinned("a", 0, 0)]);
    let detail = RepoDetail {
        path: A.to_string(),
        ahead: 2,
        ..RepoDetail::default()
    };
    let detail = serde_json::to_string(&detail).unwrap();
    let details_reads = || ["", "", &detail].map(|answer| rig.engine.prints(answer));
    details_reads();
    rig.run(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    let fresh = [pinned("a", 2, 0)];
    fetch_finds(&rig, &fresh);
    details_reads();
    batch_ends(&rig, &[(A, "pushed")], &fresh);
    details_reads();
    rig.run(RemoteSyncIntent::Sync {
        generation: 1,
        path: A.to_string(),
    });
    assert!(rig.seen().dialog.is_none(), "the press saw both commits");
    assert_eq!(calls(&rig, "--push").len(), 1);
}

#[test]
fn a_command_on_one_repository_reports_in_details_too() {
    let fetch = RemoteSyncIntent::FetchAllRemotes {
        path: A.to_string(),
    };
    let mark = RemoteSyncIntent::SetPushAccess {
        path: A.to_string(),
        access: Access::Readonly,
    };
    for (intent, words) in [
        (fetch, vec!["--fetch-all-remotes"]),
        (mark, vec!["--push-access", "readonly"]),
    ] {
        let rig = Rig::with_repos(&[repo("a")]);
        rig.engine.prints("{}");
        rig.engine.prints("");
        rig.engine.prints("");
        rig.run(DetailsIntent::OpenDetails {
            path: A.to_string(),
        });
        rig.engine.prints(&result(A, "fetched"));
        rig.engine.prints(&list(&[repo("a")]));
        rig.run(intent);
        assert_eq!(rig.engine.asked(&words), 1, "{words:?}");
        assert_eq!(rig.engine.asked(&["--probe"]), 1, "{words:?}");
        let receipt = rig.seen().details().receipt.clone().unwrap();
        assert_eq!(receipt.path, A, "{words:?}");
    }
}

#[test]
fn only_a_pull_of_one_repository_tries_to_go_around_uncommitted_work() {
    for (single, auto_stash, flag) in [
        (true, false, Some("--pull-dirty")),
        (true, true, Some("--auto-stash")),
        (false, false, None),
        (false, true, Some("--auto-stash")),
    ] {
        let rig = Rig::with_repos(&[pinned("a", 0, 1)]);
        super::set_auto_stash(rig.ctx(), auto_stash);
        let intent = if single {
            RemoteSyncIntent::Pull {
                generation: 1,
                path: A.into(),
            }
        } else {
            batch(&rig, WindowCommand::Pull)
        };
        batch_ends(&rig, &[(A, "manual")], &[repo("a")]);
        rig.run(intent.clone());
        let call = rig.engine.calls.lock().unwrap()[0].clone();
        assert!(call.contains(&"--fetch-before-pull".to_string()));
        assert_eq!(guards(&call), guard(&pinned("a", 0, 1)));
        for option in ["--pull-dirty", "--auto-stash"] {
            let expected = flag == Some(option);
            assert_eq!(call.contains(&option.to_string()), expected, "{intent:?}");
        }
        assert_eq!(receipt(&rig, A).path, A, "a refusal keeps its receipt");
    }
}

#[test]
fn a_plan_the_press_already_saw_is_carried_out_with_a_guard_for_each_repository() {
    let (a, b) = (pinned("a", 2, 0), pinned("b", 4, 0));
    let repos = [a.clone(), b.clone()];
    let rig = Rig::with_repos(&repos);
    fetch_finds(&rig, &repos);
    batch_ends(&rig, &[(A, "pushed"), (B, "pushed")], &repos);
    rig.run(batch(&rig, WindowCommand::Push));
    assert!(rig.seen().dialog.is_none());
    let push = calls(&rig, "--push").remove(0);
    assert_eq!(guards(&push), [guard(&a), guard(&b)].concat());
    assert!(!push.contains(&"--push-read-only".to_string()));
    assert_eq!(receipt(&rig, A).message, "m");
}

#[test]
fn a_changed_checkout_cannot_become_an_automatic_push_during_fetch() {
    for changed in [
        Repo {
            branch: "feature".into(),
            ..pinned("a", 1, 0)
        },
        Repo {
            head_oid: "3".repeat(40),
            ..pinned("a", 1, 0)
        },
        Repo {
            remote_url: "file:///other".into(),
            ..pinned("a", 1, 0)
        },
    ] {
        let rig = Rig::with_repos(&[pinned("a", 1, 0)]);
        let same_remote = changed.remote_url == pinned("a", 1, 0).remote_url;
        fetch_finds(&rig, &[changed]);
        rig.run(RemoteSyncIntent::Push {
            generation: 1,
            path: A.into(),
        });
        let dialog = rig.seen().dialog().clone();
        assert!(dialog.countdown.is_none());
        assert!(calls(&rig, "--push").is_empty());
        let DialogContent::Plan { plan } = dialog.content else {
            panic!("expected a plan")
        };
        assert_eq!(plan.action.is_some(), same_remote);
    }
}

#[test]
fn a_plan_the_fetch_changed_waits_for_an_answer_and_is_held_to_what_it_showed() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0)]);
    let planned = pinned("a", 2, 0);
    fetch_finds(&rig, std::slice::from_ref(&planned));
    rig.run(RemoteSyncIntent::Push {
        generation: 1,
        path: A.to_string(),
    });
    let dialog = rig.seen().dialog().clone();
    let DialogContent::Plan { plan } = &dialog.content else {
        panic!("{dialog:?}");
    };
    assert_eq!(dialog.kind, DialogKind::Push);
    assert_eq!(plan.title, "Push a?");
    assert_eq!(plan.action.as_deref(), Some("Push 2 commits"));
    assert_eq!(dialog.countdown.unwrap().then, CountdownEnd::Act);
    assert!(calls(&rig, "--push").is_empty());

    // By the time of the answer another program has switched the branch. The engine is still asked
    // for what the plan showed, and it refuses.
    let moved = Repo {
        branch: "feature".to_string(),
        ..pinned("a", 3, 0)
    };
    rig.engine.prints(&list(std::slice::from_ref(&moved)));
    rig.engine.prints("[]");
    rig.run(CatalogIntent::Rescan);
    batch_ends(&rig, &[(A, "manual")], &[moved]);
    answer(&rig, 0);
    let push = calls(&rig, "--push").remove(0);
    assert_eq!(guards(&push), guard(&planned));
    assert!(rig.seen().dialog.is_none());
}

#[test]
fn only_push_on_the_repository_itself_overrides_its_read_only_mark() {
    let marked = Repo {
        push_access: PushAccess::Readonly,
        ..pinned("a", 1, 0)
    };
    let rig = Rig::with_repos(std::slice::from_ref(&marked));
    rig.run(batch(&rig, WindowCommand::Push));
    assert_eq!(
        rig.engine.call_count(),
        0,
        "a batch never overrides read-only access"
    );
    let path = || A.to_string();
    for (intent, overrides) in [
        (
            RemoteSyncIntent::Push {
                generation: 1,
                path: path(),
            },
            true,
        ),
        (
            RemoteSyncIntent::Sync {
                generation: 1,
                path: path(),
            },
            false,
        ),
    ] {
        let rig = Rig::with_repos(std::slice::from_ref(&marked));
        fetch_finds(&rig, std::slice::from_ref(&marked));
        rig.run(intent.clone());
        let dialog = rig.seen().dialog().clone();
        let DialogContent::Plan { plan } = &dialog.content else {
            panic!("{intent:?}: {dialog:?}");
        };
        assert_eq!(plan.action.is_some(), overrides, "{intent:?}");
        assert_eq!(dialog.countdown, None, "{intent:?}");
        if overrides {
            batch_ends(&rig, &[(A, "pushed")], std::slice::from_ref(&marked));
        }
        answer(&rig, 0);
        let pushes = calls(&rig, "--push");
        assert_eq!(pushes.len(), usize::from(overrides), "{intent:?}");
        let allowed = |call: &Vec<String>| call.contains(&"--push-read-only".to_string());
        assert!(pushes.iter().all(allowed), "{intent:?}");
    }
}

#[test]
fn a_sync_pulls_then_pushes_only_what_it_planned_under_the_policy_of_the_press() {
    let pull = Repo {
        unstaged: 1,
        ..pinned("a", 0, 2)
    };
    let push = pinned("b", 2, 0);
    let level = pinned("c", 0, 0);
    let repos = [pull.clone(), push.clone(), level];
    let rig = Rig::with_repos(&repos);
    super::set_auto_stash(rig.ctx(), true);
    fetch_finds(&rig, &repos);
    rig.run(batch(&rig, WindowCommand::SaveOrSync));
    // Stashing somebody's work is never routine.
    assert_eq!(rig.seen().dialog().countdown, None);

    super::set_auto_stash(rig.ctx(), false);
    batch_ends(&rig, &[(A, "updated")], &repos);
    batch_ends(&rig, &[(B, "pushed")], &repos);
    answer(&rig, 0);
    let guarded = calls(&rig, "--expected-state");
    let [first, second] = guarded.as_slice() else {
        panic!("{guarded:?}");
    };
    assert!(first.contains(&"--auto-stash".to_string()));
    assert_eq!(guards(first), guard(&pull));
    assert!(second.contains(&"--push".to_string()));
    assert_eq!(guards(second), guard(&push));
}

#[test]
fn a_plan_with_nothing_in_it_says_so_and_leaves() {
    let level = pinned("a", 0, 0);
    let rig = Rig::with_repos(std::slice::from_ref(&level));
    fetch_finds(&rig, &[level]);
    rig.run(batch(&rig, WindowCommand::SaveOrSync));
    let dialog = rig.seen().dialog().clone();
    let DialogContent::Confirm { confirmation } = dialog.content else {
        panic!("{dialog:?}");
    };
    assert_eq!(confirmation.title, "Already up to date — 1 repository");
    assert!(confirmation.actions.is_empty());
    assert_eq!(dialog.countdown.unwrap().then, CountdownEnd::Close);
}

#[test]
fn cancel_during_the_fetch_ends_the_plan_before_it_reads_anything() {
    let rig = Rig::with_repos(&[pinned("a", 2, 0)]);
    rig.engine.streams(&[&result(A, "fetched")]);
    rig.send(batch(&rig, WindowCommand::Push));
    rig.send(OperationsIntent::CancelOperation);
    rig.finish_work();
    assert_eq!(rig.engine.call_count(), 1);
    assert_eq!(
        *rig.engine.cancelled.lock().unwrap(),
        0,
        "a batch of a workflow ends by itself"
    );
    assert!(rig.seen().dialog.is_none());
    assert!(rig.ctx().read(|state| state.operations.is_idle()));
}

#[test]
fn a_page_that_is_replaced_takes_the_plan_it_asked_for_with_it() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0)]);
    fetch_finds(&rig, &[pinned("a", 1, 0)]);
    rig.send(batch(&rig, WindowCommand::Push));
    rig.turn(|ctx| {
        ctx.update(|state| state.attach());
    });
    rig.finish_work();
    assert!(
        calls(&rig, "--push").is_empty(),
        "nobody is there who pressed"
    );
    assert!(rig.seen().dialog.is_none());
}

#[test]
fn a_repository_named_twice_is_planned_and_sent_once() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0)]);
    fetch_finds(&rig, &[pinned("a", 1, 0)]);
    batch_ends(&rig, &[(A, "pushed")], &[pinned("a", 0, 0)]);
    rig.start(|ctx| {
        super::plans::make(
            ctx,
            gitdash_rules::remote_sync::plan::Press::PushSelected,
            vec![A.into(), A.into()],
        )
    });
    rig.finish_work();
    let push = calls(&rig, "--push").remove(0);
    assert_eq!(guards(&push), guard(&pinned("a", 1, 0)));

    batch_ends(&rig, &[(A, "pulled")], &[pinned("a", 0, 0)]);
    rig.start(|ctx| super::pull_selected(ctx, vec![A.into(), A.into()]));
    rig.finish_work();
    let pull = calls(&rig, "--pull").remove(0);
    assert_eq!(
        pull.windows(2)
            .filter(|words| words == &["--repo", A])
            .count(),
        1
    );
}

#[test]
fn a_press_that_comes_to_nothing_leaves_the_plan_on_its_way_alone() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0)]);
    fetch_finds(&rig, &[pinned("a", 2, 0)]);
    rig.send(batch(&rig, WindowCommand::Push));
    rig.send(batch(&rig, WindowCommand::Push));
    rig.send(RemoteSyncIntent::Resolve {
        path: A.to_string(),
    });
    rig.finish_work();
    assert_eq!(calls(&rig, "--fetch-only").len(), 1);
    assert_eq!(rig.seen().dialog().kind, DialogKind::Push);
}

#[test]
fn sync_on_one_repository_does_what_that_repository_waits_for() {
    let sync = || RemoteSyncIntent::Sync {
        generation: 1,
        path: A.to_string(),
    };
    let ahead = Rig::with_repos(&[pinned("a", 1, 0)]);
    fetch_finds(&ahead, &[pinned("a", 2, 0)]);
    ahead.run(sync());
    assert_eq!(ahead.seen().dialog().kind, DialogKind::Sync);

    let diverged = Rig::with_repos(&[pinned("a", 1, 1)]);
    fetch_finds(&diverged, &[pinned("a", 1, 1)]);
    diverged.run(sync());
    assert_eq!(diverged.seen().dialog().kind, DialogKind::ResolveSync);

    for (waiting, repo) in [("behind", pinned("a", 0, 1)), ("level", pinned("a", 0, 0))] {
        let rig = Rig::with_repos(&[repo]);
        batch_ends(&rig, &[(A, "updated")], &[pinned("a", 0, 0)]);
        rig.run(sync());
        assert_eq!(rig.engine.asked(&["--pull-dirty"]), 1, "{waiting}");
        assert!(rig.seen().dialog.is_none(), "{waiting}");
    }
}

/// Ask for Resolve on a diverged repository and stop at its question.
fn asked_to_resolve(repo: &Repo) -> Rig {
    let rig = Rig::with_repos(&[pinned("a", 1, 1)]);
    fetch_finds(&rig, std::slice::from_ref(repo));
    rig.run(RemoteSyncIntent::Resolve {
        path: A.to_string(),
    });
    assert_eq!(rig.seen().dialog().kind, DialogKind::ResolveSync);
    rig.engine.calls.lock().unwrap().clear();
    rig
}

/// What the engine says about the history step.
fn integrated(status: &str, head: &str) -> String {
    format!(
        r#"{{"path":"{A}","rel":"a","status":"{status}","message":"m","count":0,"headOid":"{head}"}}"#
    )
}

fn after_integration(head: &str) -> Repo {
    Repo {
        head_oid: head.to_string(),
        ..pinned("a", 2, 0)
    }
}

#[test]
fn resolve_holds_the_history_step_and_the_push_to_what_was_confirmed() {
    let fresh = pinned("a", 2, 3);
    let rig = asked_to_resolve(&fresh);
    let dialog = rig.seen().dialog().clone();
    let DialogContent::Confirm { confirmation } = dialog.content else {
        panic!("{dialog:?}");
    };
    assert!(confirmation.no_default, "Enter must not choose");
    let labels = confirmation.actions.iter().map(|action| &action.label);
    let labels: Vec<&String> = labels.collect();
    assert_eq!(labels, ["Merge, then push", "Rebase, then push"]);
    assert!(confirmation.message.contains("2 commits locally and 3"));

    let head = "3".repeat(40);
    let merged = after_integration(&head);
    rig.engine.prints(&integrated("merged", &head));
    rig.engine.prints(&list(std::slice::from_ref(&merged)));
    batch_ends(&rig, &[(A, "pushed")], std::slice::from_ref(&merged));
    answer(&rig, 0);
    let merge = calls(&rig, "--merge").remove(0);
    for (flag, value) in [
        ("--merge", &fresh.upstream_local_ref),
        ("--expected-branch", &fresh.branch),
        ("--expected-upstream", &fresh.upstream_local_ref),
        ("--expected-head", &fresh.head_oid),
        ("--expected-target", &fresh.upstream_oid),
    ] {
        let at = merge.iter().position(|argument| argument == flag).unwrap();
        assert_eq!(&merge[at + 1], value, "{flag}");
    }
    let push = calls(&rig, "--push").remove(0);
    assert_eq!(guards(&push), guard(&merged));
    let said = receipt(&rig, A).message;
    assert_eq!(said, "Merge completed locally at 33333333; Push: m");
}

#[test]
fn resolve_pushes_nothing_but_what_the_history_step_made() {
    let head = "3".repeat(40);
    let elsewhere = Repo {
        upstream_oid: "9".repeat(40),
        ..after_integration(&head)
    };
    let cases = [
        (
            "the step stopped",
            integrated("manual", ""),
            vec![pinned("a", 1, 1)],
            "m",
        ),
        (
            "another commit came",
            integrated("merged", &head),
            vec![after_integration(&"4".repeat(40))],
            "no longer matches the exact result",
        ),
        (
            "the upstream moved",
            integrated("merged", &head),
            vec![elsewhere],
            "changed branch, upstream",
        ),
        (
            "it is gone",
            integrated("merged", &head),
            vec![],
            "could not re-read",
        ),
    ];
    for (what, step, fresh, said) in cases {
        let rig = asked_to_resolve(&pinned("a", 1, 1));
        rig.engine.prints(&step);
        rig.engine.prints(&list(&fresh));
        answer(&rig, 0);
        assert!(calls(&rig, "--push").is_empty(), "{what}");
        let message = receipt(&rig, A).message;
        assert!(message.contains(said), "{what}: {message}");
        assert!(rig.ctx().read(|state| state.operations.is_idle()), "{what}");
    }

    let rig = asked_to_resolve(&pinned("a", 1, 1));
    rig.engine.prints(&integrated("rebased", &head));
    rig.engine.answer(&[], Err("fatal: broken".to_string()));
    answer(&rig, 1);
    assert!(calls(&rig, "--push").is_empty());
    let message = receipt(&rig, A).message;
    assert!(message.contains("could not re-read"), "{message}");
}

#[test]
fn resolve_says_that_the_local_half_is_done_however_the_push_ends() {
    let head = "3".repeat(40);
    let done = || (integrated("rebased", &head), after_integration(&head));

    let rig = asked_to_resolve(&pinned("a", 1, 1));
    let (step, fresh) = done();
    rig.engine.prints(&step);
    rig.engine.prints(&list(std::slice::from_ref(&fresh)));
    batch_ends(&rig, &[], &[fresh]);
    answer(&rig, 1);
    assert_eq!(
        receipt(&rig, A).message,
        "Rebase completed locally at 33333333, but Push returned no result; nothing was pushed"
    );

    let rig = asked_to_resolve(&pinned("a", 1, 1));
    let (step, fresh) = done();
    rig.engine.prints(&step);
    rig.engine.prints(&list(&[fresh]));
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: Vec::new(),
        choice: 1,
    });
    rig.send(OperationsIntent::CancelOperation);
    rig.finish_work();
    assert!(calls(&rig, "--push").is_empty());
    let message = receipt(&rig, A).message;
    assert!(message.contains("you stopped before Push"), "{message}");
}

#[test]
fn a_read_only_remote_and_pull_with_both_end_after_the_local_half() {
    let head = "3".repeat(40);
    let marked = Repo {
        push_access: PushAccess::Readonly,
        ..pinned("a", 1, 1)
    };
    let resolve = asked_to_resolve(&marked);
    let pull = Rig::with_repos(&[pinned("a", 1, 1)]);
    fetch_finds(&pull, &[pinned("a", 1, 1)]);
    pull.run(RemoteSyncIntent::PullWith {
        path: A.to_string(),
        method: Method::Merge,
    });
    assert_eq!(pull.seen().dialog().kind, DialogKind::PullWith);
    for (rig, fresh) in [(resolve, marked), (pull, pinned("a", 1, 1))] {
        rig.engine.prints(&integrated("merged", &head));
        rig.engine.prints(&list(&[Repo {
            head_oid: head.clone(),
            behind: 0,
            ..fresh
        }]));
        answer(&rig, 0);
        assert_eq!(calls(&rig, "--merge").len(), 1);
        assert!(calls(&rig, "--push").is_empty());
        assert_eq!(receipt(&rig, A).message, "m");
    }
}

#[test]
fn resolve_asks_only_about_a_divergence_the_fetch_confirms() {
    let detached = Repo {
        skip: "detached HEAD".to_string(),
        skip_kind: gitdash_core::RepoSkipKind::DetachedHead,
        ..pinned("a", 1, 1)
    };
    let unpinned = Repo {
        upstream_oid: String::new(),
        ..pinned("a", 1, 1)
    };
    for (what, fresh, said) in [
        (
            "no longer diverged",
            vec![pinned("a", 1, 0)],
            "no longer needed",
        ),
        ("skipped now", vec![detached], "detached HEAD"),
        ("not pinned", vec![unpinned], "could not be pinned"),
        ("gone", vec![], "disappeared after fetching"),
    ] {
        let rig = Rig::with_repos(&[pinned("a", 1, 1)]);
        rig.engine.streams(&[&result(A, "fetched")]);
        rig.engine.prints(&list(&fresh));
        rig.run(RemoteSyncIntent::Resolve {
            path: A.to_string(),
        });
        assert!(rig.seen().dialog.is_none(), "{what}");
        let message = receipt(&rig, A).message;
        assert!(message.contains(said), "{what}: {message}");
    }

    let rig = Rig::with_repos(&[pinned("a", 1, 1)]);
    rig.engine.streams(&[&result(A, "failed")]);
    rig.run(RemoteSyncIntent::Resolve {
        path: A.to_string(),
    });
    assert!(rig.seen().dialog.is_none());
    assert_eq!(receipt(&rig, A).message, "m", "the fetch said why");

    let rig = Rig::with_repos(&[pinned("a", 1, 1)]);
    rig.engine.streams(&[&result(A, "fetched")]);
    rig.engine.answer(&[], Err("fatal: broken".to_string()));
    rig.run(RemoteSyncIntent::Resolve {
        path: A.to_string(),
    });
    let message = receipt(&rig, A).message;
    assert!(message.contains("fatal: broken"), "{message}");
}

fn checked(path: &str, behind: bool, message: &str) -> String {
    format!(r#"{{"path":"{path}","rel":"r","behind":{behind},"message":"{message}"}}"#)
}

fn announced(rig: &Rig) -> Vec<String> {
    let effects = rig.sink.effects.lock().unwrap();
    let bodies = effects.iter().filter_map(|effect| match effect {
        PlatformEffect::Announce { body, .. } => Some(body.clone()),
        _ => None,
    });
    bodies.collect()
}

fn minutes(count: u64) -> Duration {
    Duration::from_secs(count * 60)
}

#[test]
fn a_check_fetches_what_is_new_once_somebody_is_looking() {
    let repos = [pinned("a", 0, 0), pinned("b", 0, 0)];
    let rig = Rig::with_repos(&repos);
    rig.send(WindowIntent::SetWindowVisible { on: false });
    checks::restart(rig.ctx());

    rig.engine.prints(&format!(
        "[{},{}]",
        checked(A, true, ""),
        checked(B, false, "")
    ));
    rig.advance(Duration::from_secs(30));
    rig.finish_work();
    assert_eq!(announced(&rig), ["a"]);
    assert_eq!(rig.seen().checks.as_ref().unwrap().badge, 1);
    assert!(calls(&rig, "--fetch-only").is_empty());
    let seen = rig
        .ctx()
        .read(|state| state.remote_sync.up_to_date_at.clone());
    assert_eq!(seen.keys().collect::<Vec<_>>(), [B]);

    let now = [pinned("a", 0, 2), pinned("b", 0, 0)];
    // Watching starts again, then the list is read, and only then is anything fetched.
    rig.engine.prints("[]");
    rig.engine.prints(&list(&repos));
    rig.engine.prints("[]");
    batch_ends(&rig, &[(A, "fetched")], &now);
    rig.run(WindowIntent::SetWindowVisible { on: true });
    let fetches = calls(&rig, "--fetch-only");
    assert_eq!(fetches.len(), 1);
    assert!(!fetches[0].contains(&B.to_string()));
    assert_eq!(announced(&rig), ["a"], "it is not news twice");
    assert_eq!(rig.seen().checks.as_ref().unwrap().badge, 1);
    assert!(rig.seen().receipts.is_empty(), "nobody asked for it");
}

#[test]
fn a_check_that_is_refused_rereads_the_accounts_though_it_leaves_no_receipt() {
    let rig = Rig::with_repos(&[pinned("a", 0, 0)]);
    checks::restart(rig.ctx());
    let signed_out = |rig: &Rig| rig.seen().rows[A].signed_out.is_some();
    assert!(signed_out(&rig));
    *rig.hosts.accounts.lock().unwrap() = Ok(vec![StoredAccount {
        scope: "https://github.com/ada".to_string(),
        username: "Ada".to_string(),
    }]);

    rig.engine.prints(&format!("[{}]", checked(A, true, "")));
    let refused = result(A, "failed").replace("\"headOid\"", "\"reason\":\"auth\",\"headOid\"");
    rig.engine.streams(&[&refused]);
    rig.engine.prints(&list(&[pinned("a", 0, 1)]));
    rig.engine.prints("[]");
    rig.advance(Duration::from_secs(30));
    rig.finish_work();
    assert_eq!(calls(&rig, "--fetch-only").len(), 1);
    assert!(!signed_out(&rig));
    assert!(rig.seen().receipts.is_empty());
}

#[test]
fn a_check_pulls_only_where_told_to_and_never_over_uncommitted_work() {
    let rig = Rig::with_repos(&[pinned("a", 0, 0)]);
    super::set_auto_stash(rig.ctx(), true);
    rig.send(RemoteSyncIntent::SetAutoPull { on: true });
    checks::restart(rig.ctx());
    rig.engine.prints(&format!("[{}]", checked(A, true, "")));
    batch_ends(&rig, &[(A, "updated")], &[pinned("a", 0, 0)]);
    rig.advance(Duration::from_secs(30));
    rig.finish_work();
    let pull = rig.engine.calls.lock().unwrap()[1].clone();
    for option in [
        "--auto-stash",
        "--pull-dirty",
        "--push",
        "--sync",
        "--fetch-only",
    ] {
        assert!(!pull.contains(&option.to_string()), "{option}");
    }
    assert!(rig.seen().receipts.contains_key(A));
    assert_eq!(rig.seen().checks.as_ref().unwrap().badge, 0);
    assert_eq!(rig.saved()["autoPull"], json!(true));
}

#[test]
fn an_answer_that_says_nothing_about_the_remote_changes_nothing() {
    let rig = Rig::with_repos(&[pinned("a", 0, 0)]);
    checks::restart(rig.ctx());
    rig.engine
        .prints(&format!("[{}]", checked(A, false, "could not be reached")));
    rig.advance(Duration::from_secs(30));
    rig.finish_work();
    rig.engine.answer(&[], Err("fatal: offline".to_string()));
    rig.advance(minutes(15));
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--remote-check"]), 2);
    assert!(announced(&rig).is_empty());
    let seen = rig
        .ctx()
        .read(|state| state.remote_sync.up_to_date_at.len());
    assert_eq!(seen, 0);
}

#[test]
fn a_new_interval_replaces_the_timer_even_while_a_check_runs() {
    let rig = Rig::with_repos(&[pinned("a", 0, 0)]);
    checks::restart(rig.ctx());
    for _ in 0..3 {
        rig.engine.prints("[]");
    }
    rig.advance(Duration::from_secs(30));
    rig.send(RemoteSyncIntent::SetCheckInterval { seconds: 1800 });
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--remote-check"]), 1);
    for _ in 0..4 {
        rig.advance(minutes(15));
        rig.finish_work();
    }
    assert_eq!(
        rig.engine.asked(&["--remote-check"]),
        3,
        "one timer is left"
    );

    rig.send(RemoteSyncIntent::SetCheckInterval { seconds: 0 });
    rig.advance(minutes(60));
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--remote-check"]), 3);
    assert!(!rig.seen().checks.as_ref().unwrap().settings.on);
    assert_eq!(rig.saved()["checkInterval"], json!(0));
}

#[test]
fn a_check_waits_its_turn_while_something_runs() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0)]);
    checks::restart(rig.ctx());
    fetch_finds(&rig, &[pinned("a", 2, 0)]);
    rig.send(batch(&rig, WindowCommand::Push));
    rig.advance(Duration::from_secs(30));
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--remote-check"]), 0);
}

#[test]
fn the_badge_counts_every_repository_that_is_behind_in_the_list_or_not() {
    let rig = Rig::with_repos(&[pinned("a", 0, 2), pinned("b", 1, 1), pinned("c", 1, 0)]);
    assert_eq!(rig.ctx().read(|state| state.catalog.repos().len()), 3);
    rig.send(FilterIntent::Hide {
        path: B.to_string(),
        on: true,
    });
    checks::restart(rig.ctx());
    rig.turn(|ctx| ctx.update(|state| state.remote_sync.checks.touch()));
    assert_eq!(rig.seen().checks.as_ref().unwrap().badge, 2);
    assert!(announced(&rig).is_empty(), "the list shows them already");
}

#[test]
fn resolve_forgets_the_commit_expanded_in_the_graph() {
    let rig = Rig::with_repos(&[pinned("a", 1, 1)]);
    let diff = serde_json::to_string(&gitdash_core::RepoDiff::default()).unwrap();
    let detail = serde_json::to_string(&RepoDetail {
        path: A.to_string(),
        ..RepoDetail::default()
    })
    .unwrap();
    let read_details = |rig: &Rig| {
        rig.engine.prints(&diff);
        rig.engine.prints(&diff);
        rig.engine.prints(&detail);
    };
    read_details(&rig);
    rig.run(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    rig.engine.prints("{}");
    rig.run_here(crate::api::history::HistoryIntent::ToggleCommit {
        sha: "c0".to_string(),
    });
    assert!(rig.seen().history.as_ref().unwrap().expanded.is_some());

    fetch_finds(&rig, &[pinned("a", 1, 1)]);
    read_details(&rig);
    rig.run(RemoteSyncIntent::Resolve {
        path: A.to_string(),
    });
    let head = "3".repeat(40);
    let merged = after_integration(&head);
    rig.engine.prints(&integrated("merged", &head));
    read_details(&rig);
    rig.engine.prints(&list(std::slice::from_ref(&merged)));
    batch_ends(&rig, &[(A, "pushed")], std::slice::from_ref(&merged));
    read_details(&rig);
    answer(&rig, 0);
    assert_eq!(rig.seen().history.as_ref().unwrap().expanded, None);
}

#[test]
fn delayed_batch_actions_cannot_switch_to_new_targets_or_policy() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0), pinned("b", 1, 0)]);
    rig.send(FilterIntent::SelectVisible { on: true });
    let version = || rig.seen().listing().batch_generation;
    let original = version();
    rig.send(FilterIntent::Select {
        path: A.into(),
        on: false,
    });
    let selected = version();
    assert_ne!(original, selected);
    rig.send(FilterIntent::SetSearch {
        text: "a".to_owned(),
    });
    assert_ne!(selected, version());
    let before = rig.engine.call_count();
    rig.sink.take();
    for command in WindowCommand::ALL {
        rig.run(RemoteSyncIntent::Batch {
            command,
            generation: original,
        });
    }
    rig.run(RemoteSyncIntent::FetchSelection {
        generation: selected,
    });
    assert!(rig
        .sink
        .take()
        .iter()
        .any(|change| matches!(change, crate::api::patch::Change::Listing { .. })));
    assert_eq!(before, rig.engine.call_count());
    let current = version();
    rig.send(FilterIntent::SetSearch {
        text: String::new(),
    });
    assert_ne!(current, version());
    assert_ne!(
        selected,
        version(),
        "changing back does not revive an old click"
    );
    let previous = version();
    rig.turn(|ctx| super::set_auto_stash(ctx, true));
    assert_ne!(version(), previous);
    rig.run(RemoteSyncIntent::Batch {
        command: WindowCommand::SaveOrSync,
        generation: previous,
    });
    assert_eq!(before, rig.engine.call_count());
}

#[test]
fn details_actions_are_bound_to_the_drawn_opening() {
    let rig = Rig::with_repos(&[pinned("a", 1, 0), pinned("b", 1, 0)]);
    let batch = batch(&rig, WindowCommand::PushAllVisible);
    let open = |path: &str| {
        rig.engine.prints("{}");
        rig.engine.prints("{}");
        rig.engine.prints("");
        rig.run(DetailsIntent::OpenDetails { path: path.into() });
        rig.seen().details().number
    };
    let opening = open(A);
    let current = open(B);
    let calls = rig.engine.call_count();
    rig.run(batch);
    rig.run(RemoteSyncIntent::DetailTransfer {
        generation: 1,
        command: WindowCommand::Push,
        opening,
    });
    rig.run(RemoteSyncIntent::DetailTransfer {
        generation: 1,
        command: WindowCommand::PushAllVisible,
        opening: current,
    });
    assert_eq!(rig.engine.call_count(), calls);
}

#[test]
fn same_paths_cannot_authorize_a_new_checkout() {
    let initial = pinned("a", 1, 0);
    let rig = Rig::with_repos(std::slice::from_ref(&initial));
    let press = batch(&rig, WindowCommand::Push);
    let generation = rig.seen().rows[A].transfer_generation;
    let other = Repo {
        branch: "other".into(),
        head_oid: "3".repeat(40),
        ..initial
    };
    rig.engine.prints(&list(&[other]));
    rig.engine.prints("[]");
    rig.run(CatalogIntent::Rescan);
    let before = rig.engine.call_count();
    rig.run(press);
    rig.run(RemoteSyncIntent::Push {
        path: A.into(),
        generation,
    });
    assert_eq!(rig.engine.call_count(), before);
}
