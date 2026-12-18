use crate::api::repository_catalog::CatalogIntent;
use crate::api::repository_trust::TrustIntent;
use crate::api::window::{DialogContent, WindowIntent};
use crate::operations::run::Lease;
use crate::operations::Holding;
use crate::store::testing::{list, repo, Rig};
use gitdash_core::Repo;

const GIT_PATH: &str = "D:/Code/PPL";

fn refused() -> Repo {
    Repo {
        skip: format!("unreadable (detected dubious ownership in repository at '{GIT_PATH}')"),
        safe_directory_path: GIT_PATH.to_string(),
        ..repo("ppl")
    }
}

fn ask(rig: &Rig) {
    rig.send(TrustIntent::AskTrust {
        path: "/code/ppl".to_string(),
    });
}

fn answer(rig: &Rig) {
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: Vec::new(),
        choice: 0,
    });
}

const LINE: &str = r#"[{"path":"/code/ppl","rel":"ppl","status":"manual","message":"(dry-run) would run: git config --global --add safe.directory D:/Code/PPL","count":0,"headOid":""}]"#;

struct Case {
    name: &'static str,
    preview: Result<&'static str, &'static str>,
    command: Option<&'static str>,
    error: Option<&'static str>,
}

#[test]
fn the_dialog_quotes_the_engines_line_and_a_failed_read_says_so() {
    let cases = [
        Case {
            name: "the engine's own line",
            preview: Ok(LINE),
            command: Some(
                "(dry-run) would run: git config --global --add safe.directory D:/Code/PPL",
            ),
            error: None,
        },
        Case {
            name: "nothing reported",
            preview: Ok("[]"),
            command: None,
            error: Some("The engine reported nothing for this repository."),
        },
        Case {
            name: "a failed read",
            preview: Err("engine exited 2"),
            command: None,
            error: Some("engine exited 2"),
        },
    ];
    for Case {
        name,
        preview,
        command,
        error,
    } in cases
    {
        let rig = Rig::with_repos(&[refused()]);
        match preview {
            Ok(stdout) => rig.engine.prints(stdout),
            Err(message) => rig.engine.answer(&[], Err(message.to_string())),
        }
        ask(&rig);
        rig.finish_work();
        assert_eq!(rig.engine.asked(&["-n", "--trust"]), 1, "{name}");
        let DialogContent::Trust { question } = rig.seen().dialog().content.clone() else {
            panic!("{name}: no trust dialog");
        };
        assert_eq!(
            question.grant.as_ref().map(|grant| grant.command.as_str()),
            command,
            "{name}"
        );
        assert_eq!(question.error.as_deref(), error, "{name}");
        assert_eq!(question.action.is_some(), command.is_some(), "{name}");

        // Answering a dialog that offers nothing grants nothing.
        if command.is_none() {
            answer(&rig);
            rig.finish_work();
            assert_eq!(rig.engine.call_count(), 1, "{name}");
        }
    }
}

#[test]
fn granting_reads_the_repository_again_even_when_it_did_not_help() {
    let rig = Rig::with_repos(&[refused()]);
    rig.engine.prints(LINE);
    ask(&rig);
    rig.finish_work();
    rig.engine.says("", "git config failed", false);
    rig.engine.prints(&list(&[refused()]));
    answer(&rig);
    rig.finish_work();
    let calls = rig.engine.calls.lock().unwrap().clone();
    let grant = &calls[1];
    assert!(grant.contains(&"--trust".to_string()) && !grant.contains(&"-n".to_string()));
    assert!(
        !grant.iter().any(|word| word.contains(GIT_PATH)),
        "the engine re-reads git's refusal itself, so no path this app carried goes in"
    );
    assert_eq!(rig.engine.asked(&["--probe"]), 1);
    assert!(rig.seen().receipts.contains_key("/code/ppl"));
}

#[test]
fn nothing_is_offered_that_no_exception_would_lift_or_while_something_runs() {
    let rig = Rig::with_repos(&[Repo {
        skip: "unreadable (not a git repository: /gone)".to_string(),
        ..repo("ppl")
    }]);
    ask(&rig);
    rig.finish_work();
    assert_eq!(rig.engine.call_count(), 0, "a refusal no grant would lift");
    assert!(rig.seen().dialog.is_none());

    let rig = Rig::with_repos(&[refused()]);
    let lease = rig.start(|ctx| async move { Lease::take(&ctx, None, Holding::Transaction).ok() });
    ask(&rig);
    rig.finish_work();
    assert_eq!(rig.engine.call_count(), 0, "something runs");
    drop(lease);
}

#[test]
fn an_answer_during_a_scan_waits_and_a_repository_that_left_is_not_granted() {
    let rig = Rig::with_repos(&[refused()]);
    rig.engine.prints(LINE);
    ask(&rig);
    rig.finish_work();
    rig.send(CatalogIntent::Rescan);
    answer(&rig);
    assert!(!rig.seen().dialog().ready);
    assert!(rig.seen().dialog.is_some(), "it waits for the scan");

    // The scan finds the repository gone, and the grant that was waiting does nothing.
    rig.engine.prints("[]");
    rig.finish_work();
    answer(&rig);
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--trust"]), 1, "only the preview");
}
