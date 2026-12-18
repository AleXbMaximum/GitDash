use super::gate::Failure;
use super::run::{batch, command, Batch, Lease, Subject};
use super::*;
use crate::engine::access::Access;
use crate::engine::Call;
use crate::ports::engine::EngineOutput;
use crate::store::testing::{recorded, result, words, Rig};
use gitdash_core::{Command, PruneOpts, Request};
use gitdash_rules::operation::receipt::Tone;
use gitdash_rules::operation::{BusyKind, WorkflowKind};
use std::time::Duration;

const COMMIT: [&str; 5] = ["--json", "--repo", "/code/a", "--commit", "x"];
const PULL: [&str; 4] = ["--json", "--pull", "--repo", "/code/a"];

fn call(arguments: &[&str]) -> Call {
    Call::from_arguments(arguments.iter().map(|word| word.to_string()).collect())
}

fn subject() -> Subject {
    Subject {
        path: "/code/a".to_string(),
        rel: "a".to_string(),
    }
}

fn pulling(total: u32) -> Batch {
    Batch {
        kind: BusyKind::Pulling,
        total,
        keep_receipts: true,
        clear: Vec::new(),
    }
}

fn view(rig: &Rig) -> OperationsView {
    rig.ctx().read(|state| state.operations.view(true))
}

/// What an interface holds after applying every patch since the last look.
fn receipts(rig: &Rig) -> (Vec<(String, Tone)>, Vec<String>) {
    let mut kept = Vec::new();
    let mut gone = Vec::new();
    for change in rig.sink.take() {
        if let Change::Receipts { changed, removed } = change {
            kept.extend(
                changed
                    .into_iter()
                    .map(|receipt| (receipt.path, receipt.tone)),
            );
            gone.extend(removed);
        }
    }
    (kept, gone)
}

#[test]
fn every_confirmed_command_leaves_a_receipt() {
    let committed = result("/code/a", "committed");
    let silent = "The engine returned no result and said nothing";
    for (stdout, stderr, message, tone) in [
        (committed.as_str(), "", "m", Tone::Ok),
        (
            "",
            "another GitDash is running, quitting.",
            "another GitDash is running, quitting.",
            Tone::Failed,
        ),
        ("", "", silent, Tone::Failed),
    ] {
        let rig = Rig::new();
        rig.engine.says(stdout, stderr, true);
        let done =
            rig.start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), None).await });
        assert!(view(&rig).transaction, "{stderr}");
        rig.finish_work();
        let receipt = done.take().unwrap().unwrap().receipt;
        assert_eq!((receipt.message.as_str(), receipt.tone), (message, tone));
        assert_eq!(receipts(&rig).0, [("/code/a".to_string(), tone)]);
        assert!(!view(&rig).transaction);
    }
}

#[test]
fn a_second_operation_is_refused_while_one_is_running_and_reads_are_not() {
    let rig = Rig::new();
    rig.engine.prints(&result("/code/a", "committed"));
    rig.engine.prints("[]");
    let first =
        rig.start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), None).await.is_ok() });
    let second =
        rig.start(|ctx| async move { batch(&ctx, pulling(1), call(&PULL), None).await.err() });
    let scan =
        rig.start(|ctx| async move { gate::call(&ctx, call(&["--json"]), None).await.is_ok() });
    assert_eq!(second.take(), Some(Some(Refusal::Busy)));
    rig.finish_work();
    assert_eq!((first.take(), scan.take()), (Some(true), Some(true)));
    assert_eq!(rig.engine.call_count(), 2);
}

#[test]
fn a_batch_reports_each_repository_as_it_finishes() {
    let rig = Rig::new();
    let (one, two) = (result("/code/a", "updated"), result("/code/b", "manual"));
    rig.engine.streams(&[&one, "{\"not\":\"a result\"}", &two]);
    let done = rig.start(|ctx| async move { batch(&ctx, pulling(2), call(&PULL), None).await });
    rig.sink.take();
    rig.finish_work();
    let progress: Vec<(u32, u32)> = rig
        .sink
        .take()
        .into_iter()
        .filter_map(|change| match change {
            Change::Operations { view } => view.progress?.bar.map(|bar| (bar.done, bar.total)),
            _ => None,
        })
        .collect();
    assert_eq!(progress, [(1, 2), (2, 2)]);
    let results = done.take().unwrap().unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(view(&rig).run, None);
}

#[test]
fn a_batch_the_engine_could_not_run_says_why_and_keeps_what_it_got() {
    let rig = Rig::new();
    let one = result("/code/a", "updated");
    rig.engine
        .answer(&[&one], Err("the engine crashed".to_string()));
    let done = rig.start(|ctx| async move { batch(&ctx, pulling(2), call(&PULL), None).await });
    rig.finish_work();
    assert_eq!(done.take().unwrap().unwrap().len(), 1);
    assert_eq!(view(&rig).error.as_deref(), Some("the engine crashed"));
}

#[test]
fn good_news_expires_after_the_operation_and_bad_news_stays() {
    let rig = Rig::new();
    let (good, bad) = (result("/code/a", "updated"), result("/code/b", "failed"));
    rig.engine.streams(&[&good, &bad]);
    rig.start(|ctx| async move { batch(&ctx, pulling(2), call(&PULL), None).await.is_ok() });
    // A long batch: its first receipt must not be gone before the last one arrives.
    rig.advance(Duration::from_secs(300));
    rig.finish_work();
    assert_eq!(receipts(&rig).1, [""; 0]);
    rig.advance(Duration::from_secs(59));
    assert_eq!(receipts(&rig).1, [""; 0]);
    rig.advance(Duration::from_secs(1));
    assert_eq!(receipts(&rig).1, ["/code/a"]);
    rig.advance(Duration::from_secs(600));
    assert_eq!(receipts(&rig).1, [""; 0]);
}

#[test]
fn stop_ends_a_batch_now_and_a_workflow_before_its_next_step() {
    let rig = Rig::new();
    rig.engine.prints("[]");
    rig.start(|ctx| async move { batch(&ctx, pulling(1), call(&PULL), None).await.is_ok() });
    rig.start(cancel);
    let can_stop = |rig: &Rig| view(rig).progress.map(|progress| progress.stop.available);
    assert_eq!(can_stop(&rig), Some(false));
    rig.finish_work();
    assert_eq!(can_stop(&rig), None);
    assert_eq!(*rig.engine.cancelled.lock().unwrap(), 1);

    let workflow = rig
        .start(|ctx| async move {
            let holding = Holding::Workflow {
                kind: WorkflowKind::PushPlan,
                cancelled: false,
            };
            Lease::take(&ctx, None, holding).unwrap().into_id()
        })
        .take();
    rig.engine.prints("[]");
    let step = rig
        .start(|ctx| async move { batch(&ctx, pulling(1), call(&PULL), workflow).await.is_ok() });
    rig.start(cancel);
    assert!(view(&rig).workflow_stopping);
    rig.finish_work();
    assert_eq!(step.take(), Some(true));
    let next =
        rig.start(|ctx| async move { batch(&ctx, pulling(1), call(&PULL), workflow).await.err() });
    assert_eq!(next.take(), Some(Some(Refusal::Cancelled)));
    assert_eq!(*rig.engine.cancelled.lock().unwrap(), 1);
}

#[test]
fn a_reload_leaves_every_lease_to_the_work_that_took_it() {
    let rig = Rig::new();
    rig.engine.prints(&result("/code/a", "committed"));
    rig.engine.prints(&result("/code/a", "committed"));
    let lease = rig
        .start(|ctx| async move {
            Lease::take(&ctx, None, Holding::Transaction)
                .unwrap()
                .into_id()
        })
        .take();
    rig.start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), lease).await.is_ok() });
    rig.turn(|ctx| ctx.update(|state| state.attach()));
    assert!(view(&rig).transaction);
    let other =
        rig.start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), None).await.err() });
    assert_eq!(other.take(), Some(Some(Refusal::Busy)));
    rig.finish_work();
    assert!(view(&rig).transaction, "its owner has not given it back");

    let next = rig
        .start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), lease).await.is_ok() });
    rig.finish_work();
    assert_eq!(
        next.take(),
        Some(true),
        "the owner goes on after the reload"
    );
    rig.turn(move |ctx| ctx.update(|state| state.operations.end(lease.unwrap())));
    assert!(!view(&rig).transaction);
}

#[test]
fn an_attached_page_receives_everything_there_is() {
    let rig = Rig::new();
    rig.engine.says(&result("/code/a", "failed"), "", true);
    rig.start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), None).await.is_ok() });
    rig.finish_work();
    rig.sink.take();
    rig.turn(|ctx| {
        ctx.update(|state| state.attach());
    });
    let patches = std::mem::take(&mut *rig.sink.patches.lock().unwrap());
    let [patch] = patches.as_slice() else {
        panic!("{patches:?}");
    };
    assert!(patch.complete);
    assert!(matches!(
        patch.changes.as_slice(),
        [
            Change::Catalog { .. },
            Change::Listing { .. },
            Change::Details { view: None },
            Change::OpenChanges { list: None },
            Change::OpenDiffs { files: None },
            Change::PublishProject { .. },
            Change::Graph { page: None },
            Change::History { view: None },
            Change::Stashes { view: None },
            Change::Worktrees { view: None },
            Change::Agent { .. },
            Change::Terminal { view: None },
            Change::RemoteChecks { .. },
            Change::Operations { .. },
            Change::Receipts { changed, .. },
            Change::EngineLog { restarted: true, added, .. },
            Change::GitTracing { on: false },
            Change::Dialog { view: None },
            Change::SignIn { view: None },
            Change::Window { .. },
            Change::WorkingTree { .. },
            Change::FileEditor { .. },
            Change::FileText { .. },
        ] if changed.len() == 1 && added.len() == 1
    ));
}

#[test]
fn an_engine_that_dies_gives_its_lease_back() {
    let rig = Rig::new();
    rig.engine.answer(&[], Err("killed".to_string()));
    rig.start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), None).await.is_ok() });
    rig.finish_work();
    rig.engine.answer(
        &[],
        Ok(EngineOutput {
            stdout: result("/code/a", "committed"),
            stderr: String::new(),
            ok: true,
        }),
    );
    let next =
        rig.start(|ctx| async move { command(&ctx, subject(), call(&COMMIT), None).await.is_ok() });
    rig.finish_work();
    assert_eq!(next.take(), Some(true));
}

#[test]
fn every_request_that_can_change_something_is_refused_without_a_live_lease() {
    let rig = Rig::new();
    let ended =
        rig.start(|ctx| async move { Lease::take(&ctx, None, Holding::Transaction).unwrap().id() });
    let ended = ended.take().unwrap();
    let recorded = recorded("argv").into_iter().map(|case| {
        (
            format!("{}: {}", case.function, case.name),
            words(&case.result),
        )
    });
    // What the engine can do and TypeScript never asked it for.
    let root = ["/code".to_string()];
    let unrecorded = [
        Command::Pull(Vec::new()),
        Command::Exec {
            args: vec!["status".to_string()],
        },
        Command::Prune {
            options: PruneOpts {
                apply: true,
                remote: false,
                timeout: 60,
            },
        },
    ]
    .map(|command| {
        let request = Request::new(&root, command).on(["/code/a".to_string()]);
        (format!("{:?}", request.command), request.encode().unwrap())
    });

    let mut tried = 0;
    for (label, arguments) in recorded.chain(unrecorded) {
        if Call::from_arguments(arguments.clone()).access() == Access::Read {
            continue;
        }
        for lease in [None, Some(ended)] {
            let call = Call::from_arguments(arguments.clone());
            let answer = rig.start(move |ctx| async move { gate::call(&ctx, call, lease).await });
            rig.finish_work();
            assert_eq!(
                answer.take(),
                Some(Err(Failure::Refused(Refusal::Busy))),
                "{label}, with {lease:?}"
            );
        }
        tried += 1;
    }
    assert!(tried >= 100, "only {tried} requests were tried");
    assert_eq!(rig.engine.call_count(), 0);
}
