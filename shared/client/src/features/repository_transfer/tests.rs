use crate::api::repository_catalog::CatalogIntent;
use crate::api::repository_transfer::TransferIntent;
use crate::api::window::{DialogContent, DialogKind, WindowIntent};
use crate::store::testing::{list, repo, result, Rig};

fn answer(rig: &Rig, texts: &[&str]) {
    let number = rig.seen().dialog().number;
    let attempt = rig.seen().dialog().attempt;
    rig.send(WindowIntent::AnswerDialog {
        attempt,
        number,
        texts: texts.iter().map(|text| text.to_string()).collect(),
        choice: 0,
    });
}

fn line(rel: &str, status: &str) -> String {
    format!(
        r#"{{"path":"/code/{rel}","rel":"{rel}","status":"{status}","message":"why","count":0,"headOid":""}}"#
    )
}

fn restore(rig: &Rig) {
    rig.send(TransferIntent::PreviewRestore {
        source: "/tmp/list.json".to_string(),
    });
}

fn shown(rig: &Rig) -> (DialogKind, String, Vec<String>, bool) {
    let dialog = rig.seen().dialog().clone();
    match dialog.content {
        DialogContent::Confirm { confirmation } => (
            dialog.kind,
            confirmation.title,
            confirmation.actions.into_iter().map(|a| a.label).collect(),
            dialog.countdown.is_some(),
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_restore_preview_is_asked_about_only_when_the_engine_answered_in_full() {
    let cases: [(&str, String, &str, bool, bool); 6] = [
        (
            "two to clone",
            format!("[{},{}]", line("a", "manual"), line("b", "manual")),
            "Clone 2 missing repositories?",
            true,
            false,
        ),
        (
            "all present",
            format!("[{}]", line("a", "nothing")),
            "Already present — 1 repository",
            false,
            true,
        ),
        (
            "only refused",
            format!("[{}]", line("a", "failed")),
            "1 line can't be restored",
            false,
            false,
        ),
        (
            "no entries",
            "[]".to_string(),
            "Couldn't preview the repository list",
            false,
            false,
        ),
        (
            "an unexpected status",
            format!("[{}]", line("a", "pushed")),
            "Couldn't preview the repository list",
            false,
            false,
        ),
        (
            "not JSON",
            "garbage".to_string(),
            "Couldn't preview the repository list",
            false,
            false,
        ),
    ];
    for (name, stdout, title, offered, closes_itself) in cases {
        let rig = Rig::with_repos(&[repo("x")]);
        rig.engine.says(&stdout, "", false);
        restore(&rig);
        rig.finish_work();
        let (kind, said, actions, all_clear) = shown(&rig);
        assert_eq!(kind, DialogKind::Restore, "{name}");
        assert_eq!(said, title, "{name}");
        assert_eq!(!actions.is_empty(), offered, "{name}");
        assert_eq!(all_clear, closes_itself, "{name}");
    }
}

#[test]
fn a_restore_clones_finds_the_new_repositories_and_reports_what_it_left_out() {
    let rig = Rig::with_repos(&[repo("x")]);
    rig.engine.prints(&format!(
        "[{},{}]",
        line("a", "manual"),
        line("b", "manual")
    ));
    restore(&rig);
    rig.finish_work();
    rig.engine
        .streams(&[&result("/code/a", "cloned"), &line("b", "failed")]);
    rig.engine.prints(&list(&[repo("x"), repo("a")]));
    rig.engine.prints("[]");
    answer(&rig, &[]);
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--restore", "/tmp/list.json"]), 2);
    assert!(rig.seen().paths().contains(&"/code/a"));
    let (kind, title, _, _) = shown(&rig);
    assert_eq!(
        (kind, title.as_str()),
        (DialogKind::RestoreReport, "1 line not restored")
    );
}

#[test]
fn the_report_of_a_restore_does_not_cover_what_was_opened_meanwhile() {
    let rig = Rig::with_repos(&[repo("x")]);
    rig.engine.prints(&format!("[{}]", line("b", "manual")));
    restore(&rig);
    rig.finish_work();
    answer(&rig, &[]);
    rig.send(TransferIntent::AskClone);
    rig.engine.streams(&[&line("b", "failed")]);
    rig.engine.prints(&list(&[repo("x")]));
    rig.engine.prints("[]");
    rig.finish_work();
    assert_eq!(rig.seen().dialog().kind, DialogKind::Clone);
}

#[test]
fn a_clone_waits_for_a_free_moment_and_goes_into_the_first_folder() {
    let rig = Rig::with_repos(&[repo("x")]);
    rig.send(TransferIntent::AskClone);
    let DialogContent::Prompt { prompt } = rig.seen().dialog().content.clone() else {
        panic!("no prompt");
    };
    assert!(prompt.message.starts_with("Clones into "));

    rig.send(CatalogIntent::Rescan);
    answer(&rig, &["  git@host:o/n.git  "]);
    assert_eq!(
        rig.seen().dialog().kind,
        DialogKind::Clone,
        "it waits for the scan"
    );
    rig.engine.prints(&list(&[repo("x")]));
    rig.engine.prints("[]");
    rig.finish_work();

    rig.engine.streams(&[&result("/code/n", "cloned")]);
    rig.engine.prints(&list(&[repo("x"), repo("n")]));
    rig.engine.prints("[]");
    answer(&rig, &["  git@host:o/n.git  "]);
    rig.finish_work();
    assert_eq!(rig.engine.asked(&["--clone", "git@host:o/n.git"]), 1);
    assert!(rig.seen().paths().contains(&"/code/n"));
}

struct Export {
    name: &'static str,
    paths: Option<Vec<String>>,
    said: Result<&'static str, &'static str>,
    title: &'static str,
    message: &'static str,
}

#[test]
fn an_export_reports_the_engines_own_account() {
    let cases: [Export; 4] = [
        Export {
            name: "everything",
            paths: None,
            said: Ok("wrote 3 repositories"),
            title: "Repository list exported",
            message: "wrote 3 repositories",
        },
        Export {
            name: "an empty workspace",
            paths: Some(Vec::new()),
            said: Ok(""),
            title: "Couldn't write the list",
            message: "That workspace holds no repositories, so there is nothing to export.",
        },
        Export {
            name: "the engine failed",
            paths: Some(vec!["/code/x".to_string()]),
            said: Err("disk full"),
            title: "Couldn't write the list",
            message: "disk full",
        },
        Export {
            name: "nothing said",
            paths: None,
            said: Ok(""),
            title: "Repository list exported",
            message: "Wrote /tmp/out.json.",
        },
    ];
    for Export {
        name,
        paths,
        said,
        title,
        message,
    } in cases
    {
        let rig = Rig::with_repos(&[repo("x")]);
        let asks = paths.as_ref().is_none_or(|paths| !paths.is_empty());
        if asks {
            match said {
                Ok(notes) => rig.engine.says("", notes, true),
                Err(error) => rig.engine.answer(&[], Err(error.to_string())),
            }
        }
        rig.start(move |ctx| super::export(ctx, "/tmp/out.json".into(), paths));
        rig.finish_work();
        assert_eq!(rig.engine.asked(&["--export"]), usize::from(asks), "{name}");
        let DialogContent::Confirm { confirmation } = rig.seen().dialog().content.clone() else {
            panic!("{name}");
        };
        assert_eq!(rig.seen().dialog().kind, DialogKind::Exported, "{name}");
        assert_eq!(confirmation.title, title, "{name}");
        assert_eq!(confirmation.message, message, "{name}");
    }
}
