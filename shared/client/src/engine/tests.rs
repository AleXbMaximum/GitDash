use super::access::{access, Access};
use super::redact;
use super::*;
use crate::api::git_log::EngineLogEntry;
use crate::store::testing::{recorded, result, words, Case, Rig};
use gitdash_core::{Command, PushAccess, Request};
use serde_json::json;
use std::sync::{Arc, Mutex};

fn logged(entry: &EngineLogEntry) -> Value {
    json!({
        "argv": entry.arguments,
        "ok": entry.ok,
        "git": entry.git,
        "notes": entry.notes,
        "out": entry.out,
    })
}

fn last_entry(rig: &Rig) -> EngineLogEntry {
    rig.sink
        .take()
        .into_iter()
        .filter_map(|change| match change {
            crate::api::patch::Change::EngineLog { added, .. } => added.into_iter().next_back(),
            _ => None,
        })
        .next_back()
        .expect("the call was not logged")
}

/// The recorded arguments are not always a command the parser accepts, and here only what
/// surrounds the run matters.
fn read(arguments: Vec<String>) -> Call {
    Call {
        arguments,
        access: Access::Read,
        unreadable: None,
    }
}

/// Where this is deliberately not what TypeScript did.
fn differs(case: &Case) -> bool {
    matches!(
        case.name.as_str(),
        // JavaScript gives up on an address whose path is not valid percent-encoding and leaves
        // that path in the log. It is as secret as the rest, so here it is removed.
        "a file url with malformed escapes"
            // JavaScript rewrites a number in its own shortest form, and rounds an integer it
            // cannot hold. Here a number stays as it was.
            | "json numbers are normalised"
            | "a diagnostic key holding a json document"
    )
}

#[test]
fn the_log_keeps_exactly_what_typescript_kept() {
    let mut checked = 0;
    for case in recorded("receipt-redaction") {
        let rig = Rig::new();
        let label = format!("{}: {}", case.function, case.name);
        let arguments = words(&case.given[0]);
        match case.function.as_str() {
            "redactEngineLogArgv" => {
                assert_eq!(json!(redact::arguments(&arguments)), case.result, "{label}");
            }
            "engineLogEntry" => {
                let said = &case.given[1];
                let text = |key: &str| said[key].as_str().unwrap_or_default().to_string();
                rig.engine
                    .says(&text("stdout"), &text("stderr"), said["ok"] != json!(false));
                let tracing = said["trace"] == json!(true);
                rig.turn(move |ctx| ctx.update(|state| state.engine_log.set_tracing(tracing)));
                rig.start(|ctx| async move { run(&ctx, read(arguments), None).await.is_ok() });
                rig.finish_work();
                let entry = logged(&last_entry(&rig));
                if !differs(&case) {
                    assert_eq!(entry, case.result["logged"], "{label}");
                }
                assert_eq!(
                    json!(rig.engine.calls.lock().unwrap()[0]),
                    case.result["sentArgv"],
                    "{label}"
                );
            }
            "engineTransportFailure" => {
                let message = case.given[1].as_str().unwrap().to_string();
                rig.engine.answer(&[], Err(message));
                let answer = rig.start(|ctx| async move { run(&ctx, read(arguments), None).await });
                rig.finish_work();
                let failure = answer.take().unwrap().unwrap_err();
                assert_eq!(json!(failure), case.result["thrownMessage"], "{label}");
                assert_eq!(logged(&last_entry(&rig)), case.result["logged"], "{label}");
            }
            "streamedReceipts" => {
                let objects = words(&case.given[1]);
                let objects: Vec<&str> = objects.iter().map(String::as_str).collect();
                let seen = Arc::new(Mutex::new(Vec::new()));
                let keep = seen.clone();
                rig.engine.streams(&objects);
                rig.start(|ctx| async move {
                    let observer: Arc<Observer> = Arc::new(move |_: &Ctx, object| {
                        keep.lock().unwrap().push(object);
                    });
                    run(&ctx, read(arguments), Some(observer)).await.is_ok()
                });
                rig.finish_work();
                if !differs(&case) {
                    assert_eq!(json!(*seen.lock().unwrap()), case.result, "{label}");
                }
            }
            other => panic!("nothing checks {other}"),
        }
        checked += 1;
    }
    assert!(checked >= 100, "only {checked} cases were found");
}

/// Every request TypeScript can build today, by the name of its builder.
#[test]
fn every_request_typescript_builds_is_read_and_classified() {
    let reads = [
        "logDir",
        "scan",
        "probe",
        "ignorePaths",
        "remoteCheck",
        "detail",
        "diff",
        "stashDiff",
        "stashList",
        "show",
        "worktrees",
        "listDiscardRecoveries",
        "trustPreview",
        "exportList",
    ];
    // The engine refuses these, whoever asks.
    let mut refused = vec![
        "push, read-only override",
        "two expected states",
        "confirmed with an empty token",
        "both scopes are passed through",
        "everything",
    ];
    for case in recorded("argv") {
        let arguments = words(&case.result);
        let label = format!("{}: {} {arguments:?}", case.function, case.name);
        let call = Call::from_arguments(arguments.clone());
        if let Some(error) = call.unreadable {
            let known = refused.iter().position(|name| *name == case.name);
            refused.remove(known.unwrap_or_else(|| panic!("{label}: {error}")));
            continue;
        }
        let given = |flag: &str| arguments.iter().any(|argument| argument == flag);
        // With no paths these builders name only a repository, which the engine reads as a pull.
        // Their callers never do that, and here it still needs a lease.
        let read_as_a_pull = case.name.contains("no paths") || case.name.contains("no files");
        let is_read = reads.contains(&case.function.as_str())
            || matches!(case.function.as_str(), "discard" | "undoDiscard")
                && !given("--confirm-discard")
                && !read_as_a_pull
            || case.function == "worktreePrune" && !given("--worktree-prune-apply")
            || matches!(case.function.as_str(), "restore" | "dropDiscardRecovery") && given("-n")
            || case.function == "batch" && !given("--repo") && !given("--expected-state");
        let expected = if is_read { Access::Read } else { Access::Write };
        assert_eq!(call.access, expected, "{label}");
    }
    assert!(
        refused.is_empty(),
        "these were expected to be refused: {refused:?}"
    );
}

#[test]
fn a_dry_run_is_a_read_only_where_the_engine_stops_before_acting() {
    let roots = ["/code".to_string()];
    let command = |command: Command| Request::new(&roots, command).on(["/code/a".to_string()]);
    for (request, expected) in [
        (command(Command::Trust), Access::Read),
        (command(Command::FetchAllRemotes), Access::Write),
        (
            command(Command::PushAccess(PushAccess::Unknown)),
            Access::Write,
        ),
        (command(Command::Interactive(Vec::new())), Access::Write),
    ] {
        let request = Request {
            dry_run: true,
            ..request
        };
        let parsed = gitdash_core::parse(&request.encode().unwrap()).unwrap();
        assert_eq!(access(&parsed), expected, "{:?}", request.command);
    }
}

#[test]
fn a_single_command_keeps_no_secret_in_its_result() {
    let arguments = vec![
        "--remote-url".to_string(),
        "https://name:hunter2@example.com/x.git".to_string(),
    ];
    let redactor = read(arguments).redactor();
    let mut failed: Value = serde_json::from_str(&result("/code/a", "failed")).unwrap();
    failed["message"] = json!("could not reach https://name:hunter2@example.com/x.git");
    for answer in [failed.to_string(), json!([failed]).to_string()] {
        let kept = receipt(&answer, &redactor).expect("it is a result");
        let told = serde_json::to_string(&kept).unwrap();
        assert!(!told.contains("hunter2"), "{told}");
    }
    assert!(receipt("3 repositories", &redactor).is_none());
}
