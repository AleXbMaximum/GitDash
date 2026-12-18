use super::discard::{confirm, Reviewed};
use crate::api::details::DetailsIntent;
use crate::api::repository_filter::FilterIntent;
use crate::api::window::{DialogContent, WindowIntent};
use crate::api::working_tree::{CommitScope, WorkingTreeIntent};
use crate::operations::run::Lease;
use crate::operations::Holding;
use crate::ports::engine::EngineOutput;
use crate::store::router;
use crate::store::testing::{list, recorded, repo, Rig};
use gitdash_core::{DiscardOperation, DiscardOperationResult, DiscardRecoveryMode, Repo};
use gitdash_rules::repository_filter::choices::StatusFilter;
use gitdash_rules::working_tree::discard::{self as rules, DiscardDialog, Workflow};
use serde_json::Value;

const X: &str = "/code/x";

fn rig() -> Rig {
    Rig::with_repos(&[repo("x"), repo("other")])
}

/// One reading of the open repository: both halves of its diff, then its detail.
fn answer_read(rig: &Rig) {
    rig.engine.prints("{}");
    rig.engine.prints("{}");
    rig.engine.prints("");
}

fn open(rig: &Rig, path: &str) -> u32 {
    crate::store::testing::answer_staged(rig, path);
    rig.run(DetailsIntent::OpenDetails {
        path: path.to_string(),
    });
    rig.engine.calls.lock().unwrap().clear();
    rig.seen().details().number
}

fn shown(rig: &Rig) -> Option<DiscardDialog> {
    match &rig.seen().dialog.as_ref()?.content {
        DialogContent::Discard { dialog } => Some(DiscardDialog::clone(dialog)),
        _ => None,
    }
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

/// The engine's account of a call it ran well, as JSON.
fn says(rig: &Rig, value: &impl serde::Serialize) {
    rig.engine.prints(&serde_json::to_string(value).unwrap());
}

fn fails(rig: &Rig, message: &str) {
    rig.engine.answer(&[], Err(message.to_string()));
}

fn calls(rig: &Rig) -> Vec<Vec<String>> {
    rig.engine.calls.lock().unwrap().clone()
}

/// Every recorded confirmation, driven through the client as the dialog's answer drives it.
///
/// A thrown error read `Error: …` in the recording, because JavaScript prefixes it; the
/// comparison below drops that prefix and nothing else.
#[test]
fn recorded_confirmations() {
    for case in recorded("discard-confirm") {
        let review: DiscardOperationResult = serde_json::from_value(case.given[0].clone()).unwrap();
        let mode: Option<DiscardRecoveryMode> =
            serde_json::from_value(case.given[1].clone()).unwrap();
        let behaviour = &case.given[2];
        let open_on = case.given[3].as_str().unwrap();
        let name = &case.name;

        let rig = rig();
        let number = open(&rig, open_on);
        let engine = &behaviour["engine"];
        let busy = engine["kind"] == "busy";
        let preconditions = case.result["engineCalls"].as_array().unwrap().is_empty() && !busy;
        if busy {
            Lease::take(rig.ctx(), None, Holding::Transaction)
                .unwrap()
                .into_id();
        }
        if !preconditions && !busy {
            match engine["kind"].as_str().unwrap() {
                "returns" => says(&rig, &engine["result"]),
                _ => fails(&rig, engine["message"].as_str().unwrap()),
            }
            rig.engine.prints("{}");
            rig.engine.prints("{}");
            match behaviour["detail"].as_str() {
                Some("throws") => fails(&rig, "detail unavailable"),
                _ => rig.engine.prints(""),
            }
            // "false" was a read the catalog skipped, as it does while a scan runs.
            match behaviour["reprobe"].as_str() {
                Some("false") => {}
                Some(_) => fails(&rig, "catalog unavailable"),
                None => rig.engine.prints(&list(&[repo("x")])),
            }
            rig.engine.prints(r#"{"repo":"/code/x","recoveries":[]}"#);
        }
        let reviewed = Reviewed {
            number,
            review: review.clone(),
            label: "2 files".to_string(),
        };
        rig.start(move |ctx| confirm(ctx, reviewed, mode));
        if behaviour["reprobe"] == "false" {
            // The discard, both halves of the diff and the detail; then the catalog's turn.
            for _ in 0..4 {
                rig.work();
            }
            rig.turn(|ctx| ctx.update(|state| state.catalog.pretend_scanning(true)));
            rig.finish_work();
            rig.turn(|ctx| ctx.update(|state| state.catalog.pretend_scanning(false)));
        }
        rig.finish_work();

        let expected = &case.result;
        let made: Vec<Vec<String>> = calls(&rig)
            .into_iter()
            .filter(|call| {
                call.iter()
                    .any(|word| word == "--discard" || word == "--undo-discard")
            })
            .collect();
        assert_eq!(
            made.len(),
            expected["engineCalls"].as_array().unwrap().len(),
            "{name}"
        );
        for call in &made {
            let token = &review.confirmation_token;
            assert!(
                call.windows(2)
                    .any(|pair| pair == ["--confirm-discard", token]),
                "{name}"
            );
        }

        let error = expected["errorMessage"]
            .as_str()
            .map(|message| message.replace("Error: ", ""));
        let workflow = Workflow::from(review.operation);
        let parse = |value: &Value| -> Option<DiscardOperationResult> {
            serde_json::from_value(value.clone()).ok()
        };
        let want = match (parse(&expected["review"]), parse(&expected["receipt"])) {
            (Some(review), _) => Some(rules::review_dialog(&review, "2 files", error.as_deref())),
            (_, Some(receipt)) => Some(rules::receipt_dialog(&receipt, error.as_deref())),
            _ => error.map(|error| rules::error_dialog(Some(workflow), &error)),
        };
        assert_eq!(shown(&rig), want, "{name}");
        assert!(!rig.seen().working_tree.as_ref().unwrap().busy, "{name}");
    }
}

fn plan(operation: DiscardOperation, token: &str) -> DiscardOperationResult {
    let mut plan: DiscardOperationResult = serde_json::from_str(&format!(
        r#"{{"operation":"discard","recoveryMode":null,"repo":"{X}","status":"ready",
            "message":"Ready","confirmationToken":"{token}","recoveryId":"",
            "paths":[{{"path":"a.txt","kind":"tracked","action":"restoreFromIndex","undoEffect":null}}]}}"#
    ))
    .unwrap();
    plan.operation = operation;
    plan
}

fn applied(token: &str) -> DiscardOperationResult {
    let mut result = plan(DiscardOperation::Discard, token);
    result.status = gitdash_core::DiscardStatus::Applied;
    result.recovery_mode = Some(DiscardRecoveryMode::Create);
    result.recovery_id = "recovery-1".to_string();
    result
}

/// After the read, the probe and the recovery list that follow every write.
fn answer_after_write(rig: &Rig) {
    answer_read(rig);
    rig.engine.prints(&list(&[repo("x")]));
    rig.engine.prints(r#"{"repo":"/code/x","recoveries":[]}"#);
}

#[test]
fn a_discard_is_planned_under_a_lease_then_confirmed_with_the_choice_made() {
    let rig = rig();
    open(&rig, X);
    says(&rig, &plan(DiscardOperation::Discard, "token-1"));
    rig.here(change(
        &rig,
        false,
        vec!["a.txt".to_string()],
        Some("a.txt".to_string()),
    ));
    // The plan is read with the tree held, so nothing can change it before it is reviewed.
    assert!(rig.seen().working_tree.as_ref().unwrap().busy);
    assert!(shown(&rig).unwrap().progress);
    assert!(!rig.ctx().read(|state| state.operations.is_idle()));
    rig.finish_work();
    let review = shown(&rig).unwrap();
    assert_eq!(review.title, "Discard working-tree changes in a.txt?");
    let labels: Vec<&str> = review
        .actions
        .iter()
        .map(|action| action.label.as_str())
        .collect();
    assert_eq!(
        labels,
        ["Discard without recovery", "Create recovery and discard"]
    );
    let planned = &calls(&rig)[0];
    assert!(!planned.iter().any(|word| word == "--confirm-discard"));

    says(&rig, &applied("token-1"));
    answer_after_write(&rig);
    answer(&rig, 1);
    let call = &calls(&rig)[1];
    assert!(call
        .windows(2)
        .any(|pair| pair == ["--confirm-discard", "token-1"]));
    assert!(!call.iter().any(|word| word == "--discard-without-recovery"));
    let receipt = shown(&rig).unwrap();
    assert_eq!(receipt.title, "Working-tree changes discarded");
    assert_eq!(receipt.actions[0].label, "Undo…");
}

/// The token is the engine's permission to write exactly what was reviewed. It reaches the
/// engine, and nothing an interface receives: no view, no receipt, no line of the engine log.
/// Without a recovery is the one choice that cannot be undone, so it is said out loud.
#[test]
fn discarding_without_recovery_says_so_to_the_engine() {
    let rig = rig();
    open(&rig, X);
    says(&rig, &plan(DiscardOperation::Discard, "token-1"));
    rig.run_here(change(
        &rig,
        false,
        vec!["a.txt".to_string()],
        Some("a.txt".to_string()),
    ));
    let mut result = applied("token-1");
    result.recovery_mode = Some(DiscardRecoveryMode::Omit);
    result.recovery_id = String::new();
    says(&rig, &result);
    answer_after_write(&rig);
    answer(&rig, 0);
    let call = &calls(&rig)[1];
    assert!(call.windows(2).any(|pair| pair == ["--confirm-discard", "token-1"]));
    assert!(call.iter().any(|word| word == "--discard-without-recovery"));
    assert_eq!(shown(&rig).unwrap().actions, vec![]);
}

#[test]
fn no_confirmation_token_leaves_the_client() {
    let rig = rig();
    open(&rig, X);
    rig.sink.take();
    says(
        &rig,
        &plan(DiscardOperation::Discard, "secret-discard-token"),
    );
    rig.run_here(change(
        &rig,
        false,
        vec!["a.txt".to_string()],
        Some("a.txt".to_string()),
    ));
    says(&rig, &applied("secret-discard-token"));
    answer_after_write(&rig);
    answer(&rig, 1);
    // Undo, planned from the receipt and confirmed.
    let mut undo = plan(DiscardOperation::Undo, "secret-undo-token");
    undo.recovery_id = "recovery-1".to_string();
    undo.paths[0].undo_effect = Some(gitdash_core::DiscardUndoPathEffect::Restore);
    says(&rig, &undo);
    answer(&rig, 0);
    undo.status = gitdash_core::DiscardStatus::Undone;
    says(&rig, &undo);
    answer_after_write(&rig);
    answer(&rig, 0);
    assert_eq!(shown(&rig).unwrap().title, "Undo completed");

    let sent = calls(&rig).concat().join(" ");
    assert!(sent.contains("secret-discard-token") && sent.contains("secret-undo-token"));
    let patches = rig.sink.patches.lock().unwrap();
    assert!(!patches.is_empty());
    for patch in patches.iter() {
        let text = serde_json::to_string(patch).unwrap();
        assert!(!text.contains("secret-"), "{text}");
    }
}

#[test]
fn an_action_on_no_paths_is_never_sent() {
    let rig = rig();
    open(&rig, X);
    rig.run_here(change(&rig, false, vec![], None));
    rig.run_here(change(&rig, true, vec![], None));
    rig.run_here(change(&rig, false, vec![], Some(String::new())));
    assert_eq!(rig.engine.call_count(), 0);
    assert!(rig.seen().dialog.is_none());
}

/// A confirmed discard of no paths would reach the engine as a pull.
#[test]
fn a_reviewed_plan_with_no_paths_cannot_be_confirmed() {
    let mut empty = plan(DiscardOperation::Discard, "t");
    empty.paths.clear();
    assert!(!rules::may_confirm(
        &empty,
        X,
        Some(DiscardRecoveryMode::Create)
    ));
}

#[test]
fn a_plan_that_arrives_after_details_moved_on_is_dropped() {
    let rig = rig();
    open(&rig, X);
    says(&rig, &plan(DiscardOperation::Discard, "t"));
    rig.here(change(
        &rig,
        false,
        vec!["a.txt".to_string()],
        Some("a.txt".to_string()),
    ));
    answer_read(&rig);
    rig.send(DetailsIntent::OpenDetails {
        path: "/code/other".to_string(),
    });
    rig.finish_work();
    assert_eq!(shown(&rig), None);
    assert!(!rig.seen().working_tree.as_ref().unwrap().busy);
}

#[test]
fn a_receipt_that_arrives_after_details_moved_on_is_not_shown() {
    let rig = rig();
    open(&rig, X);
    says(&rig, &plan(DiscardOperation::Discard, "t"));
    rig.run_here(change(
        &rig,
        false,
        vec!["a.txt".to_string()],
        Some("a.txt".to_string()),
    ));
    says(&rig, &applied("t"));
    answer_after_write(&rig);
    answer_read(&rig);
    answer(&rig, 1);
    rig.send(DetailsIntent::OpenDetails {
        path: "/code/other".to_string(),
    });
    rig.finish_work();
    assert_eq!(shown(&rig), None);
}

#[test]
fn a_review_left_open_closes_when_details_moves_on() {
    let rig = rig();
    open(&rig, X);
    says(&rig, &plan(DiscardOperation::Discard, "t"));
    rig.run_here(change(
        &rig,
        false,
        vec!["a.txt".to_string()],
        Some("a.txt".to_string()),
    ));
    assert!(shown(&rig).is_some());
    answer_read(&rig);
    rig.run(DetailsIntent::CloseDetails);
    assert!(rig.seen().dialog.is_none());
    assert_eq!(rig.engine.asked(&["--confirm-discard"]), 0);
}

#[test]
fn a_busy_tree_says_so_instead_of_planning() {
    let rig = rig();
    open(&rig, X);
    Lease::take(rig.ctx(), None, Holding::Transaction)
        .unwrap()
        .into_id();
    rig.run_here(change(
        &rig,
        false,
        vec!["a.txt".to_string()],
        Some("a.txt".to_string()),
    ));
    let dialog = shown(&rig).unwrap();
    assert_eq!(dialog.title, "Discard didn't start");
    assert_eq!(dialog.message.as_deref(), Some(rules::BUSY));
    assert_eq!(rig.engine.call_count(), 0);
}

#[test]
fn an_unsealed_recovery_is_not_offered_for_undo() {
    let rig = rig();
    open(&rig, X);
    rig.engine.prints(&format!(
        r#"{{"repo":"{X}","recoveries":[{{"recoveryId":"r1","expectedRecoveryOid":"o","createdAtMs":1,"headOid":null,"sealed":false,"paths":["a"]}}]}}"#
    ));
    rig.run_here(WorkingTreeIntent::LoadDiscardRecoveries);
    assert_eq!(
        rig.seen()
            .working_tree
            .as_ref()
            .unwrap()
            .recoveries
            .recoveries
            .len(),
        1
    );
    rig.run_here(WorkingTreeIntent::UndoDiscard {
        recovery_id: "r1".to_string(),
    });
    assert_eq!(
        shown(&rig).unwrap().message.as_deref(),
        Some(rules::UNSEALED)
    );
    assert_eq!(rig.engine.call_count(), 1);
}

#[test]
fn recoveries_listed_for_another_repository_are_refused() {
    let rig = rig();
    open(&rig, X);
    rig.engine
        .prints(r#"{"repo":"/code/other","recoveries":[]}"#);
    rig.run_here(WorkingTreeIntent::LoadDiscardRecoveries);
    let view = rig.seen().working_tree.clone().unwrap().recoveries;
    assert_eq!(
        view.error.as_deref(),
        Some("Could not refresh discard recoveries: The discard engine returned recoveries for another repository.")
    );
}

#[test]
fn forget_is_planned_with_n_and_confirmed_against_the_reviewed_version() {
    let rig = rig();
    open(&rig, X);
    rig.engine.prints(&format!(
        r#"{{"repo":"{X}","recoveries":[{{"recoveryId":"r1","expectedRecoveryOid":"oid-1","createdAtMs":1,"headOid":null,"sealed":true,"paths":["a"]}}]}}"#
    ));
    rig.run_here(WorkingTreeIntent::LoadDiscardRecoveries);
    let drop = |status: &str| {
        format!(
            r#"{{"repo":"{X}","recoveryId":"r1","expectedRecoveryOid":"oid-1","status":"{status}","message":"m"}}"#
        )
    };
    rig.engine.prints(&drop("ready"));
    rig.run_here(WorkingTreeIntent::ForgetDiscardRecovery {
        recovery_id: "r1".to_string(),
    });
    assert!(calls(&rig)[1].iter().any(|word| word == "-n"));
    assert_eq!(shown(&rig).unwrap().title, "Forget this discard recovery?");
    rig.engine.prints(&drop("dropped"));
    rig.engine
        .prints(&format!(r#"{{"repo":"{X}","recoveries":[]}}"#));
    answer(&rig, 0);
    let confirmed = &calls(&rig)[2];
    assert!(!confirmed.iter().any(|word| word == "-n"));
    assert!(confirmed.iter().any(|word| word == "oid-1"));
    assert_eq!(shown(&rig).unwrap().title, "Discard recovery forgotten");
    assert!(rig
        .seen()
        .working_tree
        .as_ref()
        .unwrap()
        .recoveries
        .recoveries
        .is_empty());
}

fn committed(rig: &Rig, status: &str, dirty_after: bool) {
    rig.engine.prints(&format!(
        r#"{{"path":"{X}","rel":"x","status":"{status}","message":"m","count":1,"headOid":""}}"#
    ));
    answer_read(rig);
    let mut fresh: Repo = repo("x");
    if dirty_after {
        fresh.unstaged = 1;
    }
    rig.engine.prints(&list(&[fresh]));
}

#[test]
fn an_empty_change_list_cannot_authorize_commit_all() {
    let rig = rig();
    open_tip(&rig);
    rig.run_here(WorkingTreeIntent::Commit {
        message: "unexpected".into(),
        scope: CommitScope::All,
        amend: false,
    });
    assert_eq!(rig.engine.asked(&["--commit"]), 0);
}

#[test]
fn a_commit_sends_the_trimmed_message_and_the_sticky_signoff() {
    let rig = rig();
    open(&rig, X);
    rig.run_here(WorkingTreeIntent::SetSignoff { on: true });
    committed(&rig, "committed", false);
    rig.run_here(WorkingTreeIntent::Commit {
        message: "  fix it \n".to_string(),
        scope: CommitScope::StagedElseAll,
        amend: false,
    });
    let call = &calls(&rig)[0];
    assert!(call.windows(2).any(|pair| pair == ["--commit", "fix it"]));
    assert!(call.iter().any(|word| word == "--stage-all-if-empty"));
    assert!(call.iter().any(|word| word == "--signoff"));
    assert_eq!(rig.seen().working_tree.as_ref().unwrap().committed, 1);
    assert!(calls(&rig)[3].iter().any(|word| word == "--detail"), "{:?}", calls(&rig));
}

/// What the Staged section shows is what a plain Commit takes; only Commit all adds the rest.
#[test]
fn each_commit_scope_reaches_the_engine_as_itself() {
    for (scope, all, if_empty) in [
        (CommitScope::Staged, false, false),
        (CommitScope::All, true, false),
        (CommitScope::StagedElseAll, false, true),
    ] {
        let rig = rig();
        open(&rig, X);
        committed(&rig, "committed", false);
        rig.run_here(WorkingTreeIntent::Commit {
            message: "m".to_string(),
            scope,
            amend: false,
        });
        let call = &calls(&rig)[0];
        assert_eq!(call.iter().any(|word| word == "--stage-all"), all, "{scope:?}");
        assert_eq!(call.iter().any(|word| word == "--stage-all-if-empty"), if_empty, "{scope:?}");
    }
}

#[test]
fn a_refused_commit_keeps_the_message_and_an_empty_one_is_not_sent() {
    let rig = rig();
    open(&rig, X);
    rig.run_here(WorkingTreeIntent::Commit {
        message: "  ".to_string(),
        scope: CommitScope::Staged,
        amend: false,
    });
    assert_eq!(rig.engine.call_count(), 0);
    committed(&rig, "failed", true);
    rig.run_here(WorkingTreeIntent::Commit {
        message: "x".to_string(),
        scope: CommitScope::Staged,
        amend: false,
    });
    assert_eq!(rig.seen().working_tree.as_ref().unwrap().committed, 0);
}

/// What happens between pressing Commit and its answer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Meanwhile {
    Nothing,
    /// A dialog opened over the repository: it names this one, so Details stays under it.
    ADialogOpened,
}

/// Under Uncommitted, a commit that leaves nothing to commit moves Details to the next
/// repository with changes, or back to the one before when it was the last. Anything else stays:
/// another filter, a refused commit, changes left, or a dialog that opened meanwhile.
/// (Ported from `DetailSheet.stepping.test.tsx`, which tested the interface's copy of the rule.)
#[test]
fn a_commit_that_cleans_the_repository_moves_on_under_uncommitted() {
    use Meanwhile::*;
    let dirty = Some(StatusFilter::Dirty);
    for (filter, on, status, dirty_after, meanwhile, lands) in [
        (dirty, "b", "committed", false, Nothing, "c"),
        (dirty, "c", "committed", false, Nothing, "b"),
        (dirty, "b", "committed", true, Nothing, "b"),
        (None, "b", "committed", false, Nothing, "b"),
        (dirty, "b", "failed", false, Nothing, "b"),
        (dirty, "b", "committed", false, ADialogOpened, "b"),
    ] {
        let label = format!("{filter:?} on {on}, {status}, dirty {dirty_after}, {meanwhile:?}");
        let repos: Vec<Repo> = ["a", "b", "c"]
            .iter()
            .map(|name| {
                let mut repo = repo(name);
                repo.unstaged = 1;
                repo
            })
            .collect();
        let rig = Rig::with_repos(&repos);
        if let Some(status) = filter {
            rig.run(FilterIntent::ToggleStatus {
                additive: false,
                status,
            });
        }
        let path = format!("/code/{on}");
        open(&rig, &path);
        rig.engine.prints(&format!(
            r#"{{"path":"{path}","rel":"{on}","status":"{status}","message":"m","count":1,"headOid":""}}"#
        ));
        answer_read(&rig);
        let mut fresh = repo(on);
        fresh.unstaged = u32::from(dirty_after).into();
        rig.engine.prints(&list(&[fresh]));
        if lands != on {
            answer_read(&rig);
        }
        rig.here(WorkingTreeIntent::Commit {
            message: "m".to_string(),
            scope: CommitScope::Staged,
            amend: false,
        });
        if meanwhile == ADialogOpened {
            rig.turn(|ctx| {
                crate::dialogs::ask(ctx, |_| {
                    let kind = crate::api::window::DialogKind::GitLog;
                    let confirmation =
                        gitdash_rules::dialog::Confirmation::one("Go?".into(), "Sure?".into(), "Go", false);
                    Some(crate::dialogs::Dialog::confirm(kind, confirmation, |_| {}))
                });
            });
        }
        rig.finish_work();
        assert_eq!(rig.engine.asked(&["--commit"]), 1, "{label}");
        assert_eq!(rig.seen().details().path, format!("/code/{lands}"), "{label}");
    }
}

/// A press that arrives after Details moved on was meant for the repository shown before it.
#[test]
fn an_action_from_an_earlier_opening_never_reaches_another_repository() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    let pressed_in = open(&rig, "/code/a");
    open(&rig, "/code/b");
    let before = rig.engine.calls.lock().unwrap().len();
    let commit = WorkingTreeIntent::Commit {
        message: "m".to_string(),
        scope: CommitScope::StagedElseAll,
        amend: false,
    };
    let paths = vec!["a.txt".to_string()];
    let label = "a.txt".to_string();
    for act in [
        commit,
        change(&rig, false, paths.clone(), None),
        change(&rig, false, paths, Some(label)),
    ] {
        rig.run(DetailsIntent::InDetails {
            opening: pressed_in,
            act: act.into(),
        });
    }
    assert_eq!(rig.engine.calls.lock().unwrap().len(), before);
}

/// The step names the opening of Details that committed: once Details was opened again, the
/// answer of an earlier commit moves nothing.
#[test]
fn a_commit_moves_on_only_from_the_opening_that_made_it() {
    let repos: Vec<Repo> = ["a", "b", "c"]
        .iter()
        .map(|name| {
            let mut repo = repo(name);
            repo.unstaged = 1;
            repo
        })
        .collect();
    let rig = Rig::with_repos(&repos);
    let number = open(&rig, "/code/b");
    rig.engine.prints(
        r#"{"path":"/code/b","rel":"b","status":"committed","message":"m","count":1,"headOid":""}"#,
    );
    answer_read(&rig);
    rig.engine.prints(&list(&[repo("b")]));
    rig.run_here(WorkingTreeIntent::Commit {
        message: "m".to_string(),
        scope: CommitScope::Staged,
        amend: false,
    });
    assert_eq!(rig.seen().details().path, "/code/b", "without filters it stays");
    rig.run(FilterIntent::ToggleStatus {
        additive: false,
        status: StatusFilter::Dirty,
    });
    rig.turn(move |ctx| router::step_after_commit(ctx, number + 1));
    assert_eq!(rig.seen().details().path, "/code/b", "another opening");
    answer_read(&rig);
    rig.turn(move |ctx| router::step_after_commit(ctx, number));
    rig.finish_work();
    assert_eq!(rig.seen().details().path, "/code/c", "the same opening");
}

#[test]
fn a_refresh_failure_after_a_write_is_said_in_the_receipt() {
    let rig = rig();
    open(&rig, X);
    rig.engine.prints(&format!(
        r#"{{"path":"{X}","rel":"x","status":"staged","message":"Staged 1 file","count":1,"headOid":""}}"#
    ));
    rig.engine.prints("{}");
    rig.engine.prints("{}");
    fails(&rig, "detail unavailable");
    rig.engine.answer(
        &[],
        Ok(EngineOutput {
            stdout: list(&[repo("x")]),
            stderr: String::new(),
            ok: true,
        }),
    );
    rig.run_here(change(&rig, false, vec!["a.txt".to_string()], None));
    let receipt = rig.seen().details().receipt.clone().unwrap();
    assert_eq!(
        receipt.message,
        "Staged 1 file — Repository state refresh incomplete: repository detail could not be refreshed: detail unavailable."
    );
}

/// Answers every call with a failure, so each call is written down and nothing follows from it.
fn refuse_everything(rig: &Rig) {
    for _ in 0..12 {
        fails(rig, "stop");
    }
}

/// The interface built these arguments until they moved here (`recorded/argv.json`, kept for
/// the record). Every case the client can still express must come out word for word; the cases
/// it can no longer express are named, with the reason.
#[test]
fn recorded_arguments_for_staging_committing_and_discarding() {
    // Only one root and one repository reach the client's catalog in these tests.
    let other_roots = ["two roots", "a windows root with spaces", "no roots"];
    // Never sent: the engine reads a stage, unstage or discard of nothing as a pull, and a
    // commit with neither message nor amend commits nothing.
    let never_sent = [
        "stage / no files",
        "unstage / no files",
        "discard / plan, no paths",
        "commit / empty message",
    ];
    // What the client cannot ask for: an empty confirmation token is refused before the
    // engine (`may_confirm`), and Commit all and staged-else-all are one choice of scope.
    let not_expressible = [
        "discard / confirmed with an empty token",
        "undoDiscard / empty token is not a confirmation",
        "commit / stage all wins over stage all if empty",
        // Desktop amend can only include the reviewed index.
        "commit / every flag",
        "commit / empty message with every flag",
    ];
    let moved = [
        "stage",
        "unstage",
        "discard",
        "undoDiscard",
        "listDiscardRecoveries",
        "dropDiscardRecovery",
        "commit",
    ];
    let mut compared = 0;
    for case in recorded("argv") {
        if !moved.contains(&case.function.as_str()) {
            continue;
        }
        let key = format!("{} / {}", case.function, case.name);
        if other_roots.iter().any(|roots| case.name.starts_with(roots))
            || not_expressible.contains(&key.as_str())
        {
            continue;
        }
        let mut expected: Vec<String> = case
            .result
            .as_array()
            .unwrap()
            .iter()
            .map(|word| word.as_str().unwrap().replace("/code/a", X))
            .collect();
        let given = &case.given;
        let text = |index: usize| given[index].as_str().unwrap_or_default().to_string();
        let words = |index: usize| -> Vec<String> {
            given[index].as_array().map_or(Vec::new(), |list| {
                list.iter().map(|word| word.as_str().unwrap().to_string()).collect()
            })
        };
        let flag = |index: usize, name: &str| given.get(index).is_some_and(|shape| shape[name] == true);

        let rig = rig();
        let amend = case.function == "commit" && flag(3, "amend");
        let number = if amend {
            expected.extend(
                [
                    "--expected-head",
                    "bbb",
                    "--expected-branch",
                    "main",
                    "--expected-index",
                    "idx",
                ]
                .map(str::to_string),
            );
            open_tip(&rig);
            rig.seen().details().number
        } else {
            open(&rig, X)
        };
        match case.function.as_str() {
            "stage" | "unstage" => {
                refuse_everything(&rig);
                let paths = words(2);
                rig.run_here(if case.function == "stage" {
                    change(&rig, false, paths, None)
                } else {
                    change(&rig, true, paths, None)
                });
            }
            "commit" => {
                refuse_everything(&rig);
                rig.run_here(WorkingTreeIntent::SetSignoff { on: flag(3, "signoff") });
                let scope = match (flag(3, "all"), flag(3, "stageAllIfEmpty")) {
                    (true, _) => CommitScope::All,
                    (false, true) => CommitScope::StagedElseAll,
                    (false, false) => CommitScope::Staged,
                };
                rig.run_here(WorkingTreeIntent::Commit {
                    message: text(2),
                    scope,
                    amend,
                });
                if amend {
                    answer(&rig, 0);
                }
            }
            "listDiscardRecoveries" => {
                refuse_everything(&rig);
                rig.run_here(WorkingTreeIntent::LoadDiscardRecoveries);
            }
            "discard" | "undoDiscard" => {
                refuse_everything(&rig);
                let confirmation = given.get(3).filter(|value| value.get("confirmationToken").is_some());
                let token = match case.function.as_str() {
                    "discard" => confirmation.map(|value| value["confirmationToken"].as_str().unwrap().to_string()),
                    _ => given.get(3).and_then(Value::as_str).map(str::to_string),
                };
                match token {
                    None if case.function == "discard" => {
                        rig.run_here(change(&rig, false, words(2), Some("x".to_string())))
                    }
                    None => rig.run_here(WorkingTreeIntent::UndoDiscard { recovery_id: text(2) }),
                    Some(token) => {
                        let operation = if case.function == "discard" {
                            DiscardOperation::Discard
                        } else {
                            DiscardOperation::Undo
                        };
                        let mut review = plan(operation, &token);
                        review.repo = X.to_string();
                        if operation == DiscardOperation::Discard {
                            review.paths[0].path = words(2)[0].clone();
                        } else {
                            review.recovery_id = text(2);
                            review.paths[0].undo_effect =
                                Some(gitdash_core::DiscardUndoPathEffect::Restore);
                        }
                        let mode = confirmation.map(|value| {
                            serde_json::from_value(value["recoveryMode"].clone()).unwrap()
                        });
                        let reviewed = Reviewed { number, review, label: "x".to_string() };
                        rig.start(move |ctx| confirm(ctx, reviewed, mode));
                        rig.finish_work();
                    }
                }
            }
            "dropDiscardRecovery" => {
                rig.engine.prints(&format!(
                    r#"{{"repo":"{X}","recoveries":[{{"recoveryId":"{}","expectedRecoveryOid":"{}","createdAtMs":1,"headOid":null,"sealed":true,"paths":["a"]}}]}}"#,
                    text(2),
                    text(3),
                ));
                rig.run_here(WorkingTreeIntent::LoadDiscardRecoveries);
                rig.engine.prints(&format!(
                    r#"{{"repo":"{X}","recoveryId":"{}","expectedRecoveryOid":"{}","status":"ready","message":"m"}}"#,
                    text(2),
                    text(3),
                ));
                refuse_everything(&rig);
                rig.run_here(WorkingTreeIntent::ForgetDiscardRecovery { recovery_id: text(2) });
                if text(4) == "apply" {
                    answer(&rig, 0);
                }
            }
            _ => unreachable!(),
        }
        let made = calls(&rig);
        if never_sent.contains(&key.as_str()) {
            assert!(made.is_empty(), "{key}: {made:?}");
            continue;
        }
        let call = match case.function.as_str() {
            "dropDiscardRecovery" => made
                .iter()
                .rev()
                .find(|call| call.iter().any(|word| word == "--drop-discard-recovery")),
            _ => made.first(),
        };
        // A switch that takes no value means the same wherever it stands; everything else,
        // paths and their order included, must match exactly.
        let switches = [
            "-n",
            "--amend",
            "--signoff",
            "--stage-all",
            "--stage-all-if-empty",
            "--discard-without-recovery",
        ];
        let split = |words: &Vec<String>| {
            let (mut on, rest): (Vec<String>, Vec<String>) =
                words.iter().cloned().partition(|word| switches.contains(&word.as_str()));
            on.sort();
            (on, rest)
        };
        let call = call.unwrap_or_else(|| panic!("{key}: nothing was sent"));
        assert_eq!(split(call), split(&expected), "{key}: {call:?}");
        compared += 1;
    }
    assert_eq!(compared, 20);
}

/// The list is worded in Rust from the record it draws, and sent again only with a new record.
#[test]
fn the_change_list_comes_with_the_detail_it_draws() {
    let rig = rig();
    let detail = r#"{"path":"/code/x","rel":"x","branch":"main","upstream":"","remote":"",
        "ahead":0,"behind":0,"graph":[],"commits":[],"head":null,"changes":[
        {"file":"src/a.ts","from":"","indexStatus":"unmerged","worktreeStatus":"unmerged","conflictKind":"bothModified"},
        {"file":"b.ts","from":"","indexStatus":"none","worktreeStatus":"modified","conflictKind":"none"}]}"#;
    // Both halves of the diff, then the detail.
    rig.engine.prints("{}");
    rig.engine.prints("{}");
    rig.engine.prints(detail);
    rig.run(DetailsIntent::OpenDetails {
        path: X.to_string(),
    });
    let list = rig.seen().changes.clone().expect("a list");
    assert_eq!(list.keys, ["work:src/a.ts", "work:b.ts"]);
    assert_eq!(list.conflicted, 1);
    let old_action = list.sections[1].action;

    rig.sink.take();
    rig.run(DetailsIntent::FocusDiff {
        key: "work:b.ts".to_string(),
    });
    let patches = rig.sink.patches.lock().unwrap();
    let resent = patches
        .iter()
        .flat_map(|patch| &patch.changes)
        .any(|change| matches!(change, crate::api::patch::Change::OpenChanges { .. }));
    assert!(!resent);
    drop(patches);

    // Read again: the same files are not sent again, other files are.
    for (detail, resent) in [
        (detail.replace(r#""ahead":0"#, r#""ahead":2"#), false),
        (detail.replace("b.ts", "c.ts"), true),
    ] {
        rig.sink.take();
        rig.engine.prints("{}");
        rig.engine.prints("{}");
        rig.engine.prints(&detail);
        rig.run(DetailsIntent::ReloadDetails);
        let patches = rig.sink.patches.lock().unwrap();
        let sent = patches
            .iter()
            .flat_map(|patch| &patch.changes)
            .any(|change| matches!(change, crate::api::patch::Change::OpenChanges { .. }));
        assert_eq!(sent, resent);
    }
    let count = rig.engine.call_count();
    rig.run_here(WorkingTreeIntent::ApplyChange {
        action: old_action,
        discard: false,
    });
    assert_eq!(rig.engine.call_count(), count);
}

/// The engine is told which commit is being undone, so one made in a terminal since the last
/// reading stops it instead of going too. A confirmation about another parent sends nothing.
#[test]
fn undoing_the_last_commit_names_the_commit_it_undoes() {
    let detail = TIP;
    for (parent, asked) in [("aaa", 1), ("ccc", 0)] {
        let rig = rig();
        rig.engine.prints("{}");
        rig.engine.prints("{}");
        rig.engine.prints(detail);
        rig.run(DetailsIntent::OpenDetails {
            path: X.to_string(),
        });
        refuse_everything(&rig);
        rig.run_here(WorkingTreeIntent::UndoLastCommit {
            parent: parent.to_string(),
        });
        assert_eq!(rig.engine.asked(&["--reset"]), 0);
        if asked == 1 {
            answer(&rig, 0);
        }
        let guarded = [
            "--reset",
            "aaa",
            "--expected-branch",
            "main",
            "--expected-head",
            "bbb",
            "--reset-mode",
            "soft",
        ];
        assert_eq!(rig.engine.asked(&guarded), asked, "{parent}");
        assert_eq!(rig.engine.asked(&["--reset"]), asked, "{parent}");
    }
}

/// The shell could not open a file of the change list in the editor. Details says so, as long as
/// it still shows the repository it was pressed in.
#[test]
fn an_editor_that_would_not_open_is_reported_in_details() {
    let rig = rig();
    let failed = |opening| DetailsIntent::InDetails {
        opening,
        act: WorkingTreeIntent::EditorFailed {
            file: "src/a.ts".to_string(),
            error: "no editor".to_string(),
        }
        .into(),
    };
    let earlier = open(&rig, "/code/x");
    let now = open(&rig, "/code/other");
    rig.run(failed(earlier));
    assert_eq!(rig.seen().details().error, None);
    rig.run(failed(now));
    assert_eq!(
        rig.seen().details().error.as_deref(),
        Some("Open src/a.ts in editor failed: no editor")
    );
}

fn open_tip(rig: &Rig) {
    let detail = TIP;

    rig.engine.prints("{}");
    rig.engine.prints("{}");
    rig.engine.prints(detail);
    rig.run(DetailsIntent::OpenDetails {
        path: X.to_string(),
    });
    rig.engine.calls.lock().unwrap().clear();
}

#[test]
fn amend_is_bound_to_the_reviewed_draft_tip_and_opening() {
    for change in ["draft", "head", "index", "opening"] {
        let rig = rig();
        open_tip(&rig);
        rig.run_here(WorkingTreeIntent::Commit {
            scope: CommitScope::Staged,
            message: "reviewed".into(),
            amend: true,
        });
        let number = rig.seen().dialog().number;
        assert_eq!(rig.engine.asked(&["--amend"]), 0);
        match change {
            "draft" => rig.run_here(WorkingTreeIntent::CommitDraftChanged),
            "head" | "index" => {
                let detail = if change == "index" {
                    TIP.replace("idx", "other")
                } else {
                    TIP.replace("bbb", "ccc")
                };

                rig.engine.prints("{}");
                rig.engine.prints("{}");
                rig.engine.prints(&detail);
                rig.run(DetailsIntent::ReloadDetails);
            }
            _ => {
                open(&rig, "/code/other");
            }
        }
        rig.run(WindowIntent::AnswerDialog {
            number,
            attempt: 0,
            choice: 0,
            texts: vec![],
        });
        assert_eq!(rig.engine.asked(&["--amend"]), 0, "{change}");
    }
}

const TIP: &str = r#"{"indexIdentity":"idx","path":"/code/x","rel":"x","branch":"main","upstream":"","remote":"",
        "ahead":0,"behind":0,"graph":[],"changes":[],"commits":[],"head":
        {"sha":"bbb","parents":["aaa"],"refs":["main"],"head":true,"author":"a","time":1,"subject":"s"}}"#;

/// Supply a drawn target for command tests that use scripted diffs.
fn change(rig: &Rig, staged: bool, paths: Vec<String>, label: Option<String>) -> WorkingTreeIntent {
    let discard = label.is_some();
    let action = rig
        .ctx()
        .update(|s| s.details.actions.register(staged, paths, label));
    WorkingTreeIntent::ApplyChange { action, discard }
}
