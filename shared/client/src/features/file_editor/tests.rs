use crate::api::details::DetailsIntent;
use crate::api::file_editor::{FileEditorIntent, OpenFileIntent};
use crate::api::repository_filter::FilterIntent;
use crate::api::window::{DialogContent, DialogKind, WindowIntent};
use crate::api::working_tree::{CommitScope, WorkingTreeIntent};
use crate::operations::run::Lease;
use crate::operations::Holding;
use crate::ports::working_file::{
    WorkingFileLineEnding, WorkingFileSaveCapability, WorkingFileSaveReceipt,
    WorkingFileSaveWarning, WorkingFileSnapshot,
};
use crate::store::testing::{list, repo, Rig};
use gitdash_core::Repo;
use gitdash_rules::file_editor as rules;
use gitdash_rules::operation::WorkflowKind;
use gitdash_rules::repository_filter::choices::StatusFilter;

const X: &str = "/code/x";

fn snapshot(content: &str, ending: WorkingFileLineEnding) -> WorkingFileSnapshot {
    WorkingFileSnapshot {
        path: "a.txt".to_string(),
        content: content.to_string(),
        byte_len: content.len() as u32,
        utf8_bom: content.starts_with('\u{feff}'),
        line_ending: ending,
        save_capability: WorkingFileSaveCapability::GuardedAtomic,
    }
}

fn answer_read(rig: &Rig) {
    rig.engine.prints("{}");
    rig.engine.prints("{}");
    rig.engine.prints("");
}

fn rig_with(repos: &[Repo], open_on: &str) -> Rig {
    let rig = Rig::with_repos(repos);
    crate::store::testing::answer_staged(&rig, open_on);
    rig.run(DetailsIntent::OpenDetails {
        path: open_on.to_string(),
    });
    rig.engine.calls.lock().unwrap().clear();
    rig
}

fn rig() -> Rig {
    rig_with(&[repo("x"), repo("other")], X)
}

fn open_file(rig: &Rig, snapshot: WorkingFileSnapshot) {
    rig.files.reads.lock().unwrap().push_back(Ok(snapshot));
    rig.run_here(OpenFileIntent::OpenFile {
        path: "a.txt".to_string(),
    });
}

fn revision(rig: &Rig) -> u32 {
    rig.seen().file_text.as_ref().unwrap().revision
}

fn type_text(rig: &Rig, text: &str) {
    let revision = revision(rig);
    rig.run(FileEditorIntent::EditFile {
        revision,
        text: text.to_string(),
    });
}

fn will_save(rig: &Rig, content: &str, warnings: Vec<WorkingFileSaveWarning>) {
    let receipt = WorkingFileSaveReceipt {
        snapshot: snapshot(content, WorkingFileLineEnding::Lf),
        warnings,
    };
    rig.files.saves.lock().unwrap().push_back(Ok(receipt));
}

/// The reads after a save: the open repository, then the catalog's probe of it.
fn answer_refresh(rig: &Rig) {
    answer_read(rig);
    rig.engine.prints(&list(&[repo("x")]));
}

fn dirty(rig: &Rig) -> bool {
    rig.seen().file_editor.as_ref().unwrap().dirty
}

#[test]
fn a_save_writes_the_files_own_shape_over_exactly_what_was_read() {
    for (content, ending, typed, written) in [
        ("a\nb\n", WorkingFileLineEnding::Lf, "a\nc\n", "a\nc\n"),
        (
            "a\r\nb\r\n",
            WorkingFileLineEnding::Crlf,
            "a\nc\n",
            "a\r\nc\r\n",
        ),
        (
            "\u{feff}a\n",
            WorkingFileLineEnding::Lf,
            "b\n",
            "\u{feff}b\n",
        ),
    ] {
        let rig = rig();
        open_file(&rig, snapshot(content, ending));
        assert_eq!(
            rig.seen().file_text.as_ref().unwrap().text.as_deref(),
            Some(rules::editable_text(content, content.starts_with('\u{feff}')).as_str())
        );
        type_text(&rig, typed);
        assert!(dirty(&rig));
        will_save(&rig, written, vec![]);
        answer_refresh(&rig);
        rig.run(FileEditorIntent::SaveFile);
        let saved = rig.files.saved.lock().unwrap().clone();
        assert_eq!(
            saved,
            [(
                "a.txt".to_string(),
                content.to_string(),
                written.to_string()
            )],
            "{content:?}"
        );
        assert!(!dirty(&rig), "{content:?}");
        assert_eq!(rig.seen().file_editor.as_ref().unwrap().warning, None);
    }
}

/// A buffer the host cannot save is read-only from the moment it opens, Windows' included.
#[test]
fn a_file_that_cannot_be_saved_takes_no_edits() {
    for (capability, ending, reason) in [
        (
            WorkingFileSaveCapability::Unavailable {
                reason: "Editing is not available on Windows yet.".to_string(),
            },
            WorkingFileLineEnding::Lf,
            "Editing is not available on Windows yet.",
        ),
        (
            WorkingFileSaveCapability::GuardedAtomic,
            WorkingFileLineEnding::Mixed,
            rules::MIXED_ENDINGS,
        ),
    ] {
        let rig = rig();
        let mut file = snapshot("a\r\nb\n", ending);
        file.save_capability = capability;
        open_file(&rig, file);
        assert_eq!(
            rig.seen()
                .file_editor
                .as_ref()
                .unwrap()
                .save_blocked
                .as_deref(),
            Some(reason)
        );
        type_text(&rig, "changed");
        assert!(!dirty(&rig), "{reason}");
    }
}

#[test]
fn a_save_takes_a_lease_and_waits_for_no_read() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    type_text(&rig, "b\n");
    // Someone else holds the repositories: nothing is written.
    let workflow = Holding::Workflow {
        kind: WorkflowKind::Merge,
        cancelled: false,
    };
    let held = Lease::take(rig.ctx(), None, workflow).unwrap();
    rig.run(FileEditorIntent::SaveFile);
    assert!(rig.files.saved.lock().unwrap().is_empty());
    assert_eq!(
        rig.seen().file_editor.as_ref().unwrap().error.as_deref(),
        Some(rules::OTHER_RUNNING)
    );
    // Its holder may save under it, as a step of its own.
    will_save(&rig, "b\n", vec![]);
    answer_refresh(&rig);
    let parent = held.id();
    rig.start(move |ctx| async move { super::save(&ctx, Some(parent)).await });
    rig.finish_work();
    assert_eq!(rig.files.saved.lock().unwrap().len(), 1);
    drop(held);
    // A read under way holds no lease, so it does not stand in the way.
    type_text(&rig, "c\n");
    rig.engine.prints(r#"{"repo":"/code/x","recoveries":[]}"#);
    rig.here(WorkingTreeIntent::LoadDiscardRecoveries);
    will_save(&rig, "c\n", vec![]);
    answer_refresh(&rig);
    rig.send(FileEditorIntent::SaveFile);
    rig.finish_work();
    assert_eq!(rig.files.saved.lock().unwrap().len(), 2);
    assert!(!dirty(&rig));
}

/// Warnings after the write are not failures before it: the file is saved, and each is said.
#[test]
fn warnings_after_a_save_are_said_and_the_buffer_kept_honest() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    type_text(&rig, "b\n");
    let durability = WorkingFileSaveWarning::DirectoryDurabilityUnconfirmed {
        message: "The directory could not be synced.".to_string(),
    };
    will_save(&rig, "b\n", vec![durability]);
    answer_read(&rig);
    rig.engine.answer(&[], Err("probe failed".to_string()));
    rig.run(FileEditorIntent::SaveFile);
    let view = rig.seen().file_editor.clone().unwrap();
    assert!(!view.dirty);
    assert_eq!(view.error, None);
    assert_eq!(
        view.warning.as_deref(),
        Some("The directory could not be synced. The file was saved, but repository status could not be refreshed: probe failed")
    );

    // Changed again outside after the write: what was typed stays unsaved over the new disk.
    type_text(&rig, "c\n");
    will_save(
        &rig,
        "outside\n",
        vec![WorkingFileSaveWarning::ChangedAfterSave],
    );
    answer_refresh(&rig);
    rig.run(FileEditorIntent::SaveFile);
    assert!(dirty(&rig));
    rig.turn(|ctx| {
        ctx.update(|state| state.attach());
    });
    assert_eq!(
        rig.seen().file_text.as_ref().unwrap().text.as_deref(),
        Some("c\n")
    );
    will_save(&rig, "c\n", vec![]);
    answer_refresh(&rig);
    rig.run(FileEditorIntent::SaveFile);
    let saved = rig.files.saved.lock().unwrap().clone();
    assert_eq!(saved[2], ("a.txt".into(), "outside\n".into(), "c\n".into()));
}

#[test]
fn a_failed_save_keeps_the_text() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    type_text(&rig, "b\n");
    rig.files
        .saves
        .lock()
        .unwrap()
        .push_back(Err("The file changed on disk.".to_string()));
    rig.run(FileEditorIntent::SaveFile);
    let view = rig.seen().file_editor.clone().unwrap();
    assert!(view.dirty);
    assert_eq!(view.error.as_deref(), Some("The file changed on disk."));
    assert!(!view.saving);
}

/// The page shows a key the moment it is pressed, so one pressed while a save runs, or before the
/// page has heard that it landed, is kept as unsaved.
#[test]
fn text_typed_while_a_save_runs_is_kept() {
    let outside = vec![WorkingFileSaveWarning::ChangedAfterSave];
    for (saved, warnings, expected, next) in [
        (Ok("b\n"), vec![], "b\n", "bc\n"),
        (Ok("outside\n"), outside, "outside\n", "bc\n"),
        (Err("The file changed on disk."), vec![], "a\n", "bc\n"),
    ] {
        let rig = rig();
        open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
        type_text(&rig, "b\n");
        let typed_over = revision(&rig);
        match saved {
            Ok(content) => {
                will_save(&rig, content, warnings);
                answer_refresh(&rig);
            }
            Err(error) => {
                let refused = Err(error.to_string());
                rig.files.saves.lock().unwrap().push_back(refused);
            }
        }
        rig.send(FileEditorIntent::SaveFile);
        rig.send(FileEditorIntent::EditFile {
            revision: typed_over,
            text: "bc\n".to_string(),
        });
        rig.finish_work();
        assert!(dirty(&rig), "{saved:?}");
        assert_eq!(revision(&rig), typed_over, "{saved:?}");

        will_save(&rig, next, vec![]);
        answer_refresh(&rig);
        rig.run(FileEditorIntent::SaveFile);
        assert!(!dirty(&rig), "{saved:?}");
        let last = rig.files.saved.lock().unwrap().last().cloned().unwrap();
        let write = ("a.txt".into(), expected.into(), next.into());
        assert_eq!(last, write, "{saved:?}");
    }
}

/// A buffer kept from another repository is not drawn as this one's file, and opening a file here
/// asks what becomes of it. A save that fails goes back to where the reason is shown.
#[test]
fn an_unsaved_file_of_another_repository_is_asked_about_by_name() {
    for (choice, saves) in [(0, true), (0, false), (1, true)] {
        let rig = rig();
        open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
        type_text(&rig, "b\n");
        answer_read(&rig);
        rig.run(DetailsIntent::OpenDetails {
            path: "/code/other".to_string(),
        });
        assert!(!rig.seen().file_editor.as_ref().unwrap().shown);

        rig.run_here(OpenFileIntent::OpenFile {
            path: "here.txt".to_string(),
        });
        let (title, labels) = dialog_labels(&rig);
        assert_eq!(title, "Open here.txt with unsaved file changes?");
        let dialog = rig.seen().dialog.clone().unwrap();
        let DialogContent::Confirm { confirmation } = &dialog.content else {
            panic!("{dialog:?}");
        };
        let named = confirmation.message.starts_with("Save a.txt in x before");
        assert!(named, "{}", confirmation.message);
        assert_eq!(labels, ["Save and open", "Open without saving"]);

        let opened = snapshot("here\n", WorkingFileLineEnding::Lf);
        rig.files.reads.lock().unwrap().push_back(Ok(opened));
        if saves {
            will_save(&rig, "b\n", vec![]);
            rig.engine.prints(&list(&[repo("x")]));
        } else {
            let refused = Err("The file changed on disk.".to_string());
            rig.files.saves.lock().unwrap().push_back(refused);
            answer_read(&rig);
        }
        answer(&rig, choice);

        let view = rig.seen().file_editor.clone().unwrap();
        let label = format!("choice {choice}, saves {saves}");
        assert!(view.shown, "{label}");
        let shown_in = view.document.unwrap().repo_path;
        assert_eq!(shown_in, rig.seen().details().path, "{label}");
        let written = usize::from(choice == 0);
        assert_eq!(rig.files.saved.lock().unwrap().len(), written, "{label}");
        let lands = if saves { "/code/other" } else { X };
        assert_eq!(shown_in, lands, "{label}");
    }
}

/// An edit typed over text the client has since replaced is not applied to the new text.
#[test]
fn an_edit_over_an_older_revision_is_dropped() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    let old = revision(&rig);
    rig.run(FileEditorIntent::CloseFile);
    open_file(&rig, snapshot("fresh\n", WorkingFileLineEnding::Lf));
    rig.run(FileEditorIntent::EditFile {
        revision: old,
        text: "stale".to_string(),
    });
    assert!(!dirty(&rig));
}

/// The text crosses when the client replaces it, never back for each keystroke.
#[test]
fn the_text_is_not_sent_back_as_it_is_typed() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    rig.sink.take();
    type_text(&rig, "ab\n");
    type_text(&rig, "abc\n");
    let patches = rig.sink.patches.lock().unwrap();
    let texts = patches
        .iter()
        .flat_map(|patch| &patch.changes)
        .filter(|change| matches!(change, crate::api::patch::Change::FileText { .. }))
        .count();
    assert_eq!(texts, 0);
    assert!(
        !patches.is_empty(),
        "the dirty flag and length still change"
    );
}

/// A page that attaches gets the text as typed, so a reload loses nothing.
#[test]
fn a_page_that_attaches_gets_the_unsaved_text() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    type_text(&rig, "typed\n");
    rig.turn(|ctx| {
        ctx.update(|state| state.attach());
    });
    assert_eq!(
        rig.seen().file_text.as_ref().unwrap().text.as_deref(),
        Some("typed\n")
    );
}

#[test]
fn another_file_waits_for_the_unsaved_one() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    type_text(&rig, "b\n");
    rig.run_here(OpenFileIntent::OpenFile {
        path: "other.txt".to_string(),
    });
    assert_eq!(
        rig.seen().file_editor.as_ref().unwrap().error.as_deref(),
        Some("Save or close a.txt before editing another file.")
    );
    assert!(dirty(&rig));
}

fn dialog_labels(rig: &Rig) -> (String, Vec<String>) {
    let seen = rig.seen();
    let dialog = seen.dialog.as_ref().expect("a question");
    match &dialog.content {
        DialogContent::Confirm { confirmation } => (
            confirmation.title.clone(),
            confirmation
                .actions
                .iter()
                .map(|action| action.label.clone())
                .collect(),
        ),
        other => panic!("{other:?}"),
    }
}

fn answer(rig: &Rig, choice: u32) {
    let number = rig.seen().dialog.as_ref().unwrap().number;
    rig.run(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: Vec::new(),
        choice,
    });
}

/// Leaving Details with unsaved text asks first: Save goes on only once the save is clean,
/// without saving drops only the buffer, and Cancel stays.
#[test]
fn leaving_with_unsaved_text_asks_first() {
    for (choice, saved, lands) in [
        (None, false, X),
        (Some(0), true, "/code/other"),
        (Some(1), false, "/code/other"),
    ] {
        let rig = rig();
        open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
        type_text(&rig, "b\n");
        rig.run(FileEditorIntent::LeaveDetails {
            to: Some("/code/other".to_string()),
        });
        assert_eq!(
            dialog_labels(&rig),
            (
                "Open other with unsaved file changes?".to_string(),
                vec![
                    "Save and open".to_string(),
                    "Open without saving".to_string()
                ]
            )
        );
        assert_eq!(rig.seen().details().path, X);
        match choice {
            None => {
                let number = rig.seen().dialog.as_ref().unwrap().number;
                rig.run(WindowIntent::CloseDialog { attempt: 0, number });
            }
            Some(choice) => {
                if saved {
                    will_save(&rig, "b\n", vec![]);
                    answer_refresh(&rig);
                }
                answer_read(&rig);
                answer(&rig, choice);
            }
        }
        assert_eq!(rig.files.saved.lock().unwrap().len(), usize::from(saved));
        assert_eq!(rig.seen().details().path, lands, "{choice:?}");
        assert_eq!(dirty(&rig), choice.is_none(), "{choice:?}");
    }
}

#[test]
fn a_save_with_warnings_does_not_leave() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    type_text(&rig, "b\n");
    rig.run(FileEditorIntent::LeaveDetails { to: None });
    assert_eq!(
        dialog_labels(&rig).0,
        "Close repository details with unsaved file changes?"
    );
    let warning = WorkingFileSaveWarning::ReadBackFailed {
        message: "The saved file could not be read back.".to_string(),
    };
    will_save(&rig, "b\n", vec![warning]);
    answer_refresh(&rig);
    answer(&rig, 0);
    assert!(
        rig.seen().details.is_some(),
        "the warning is read before leaving"
    );
}

#[test]
fn a_clean_buffer_leaves_without_asking() {
    let rig = rig();
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    rig.run(FileEditorIntent::LeaveDetails { to: None });
    assert!(rig.seen().dialog.is_none());
    assert!(rig.seen().details.is_none());
}

/// Details moving by any other way keeps an unsaved buffer, and a clean one goes.
#[test]
fn details_moving_on_keeps_unsaved_text() {
    for (typed, kept) in [(true, true), (false, false)] {
        let rig = rig();
        open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
        if typed {
            type_text(&rig, "b\n");
        }
        answer_read(&rig);
        rig.run(DetailsIntent::OpenDetails {
            path: "/code/other".to_string(),
        });
        let view = rig.seen().file_editor.clone().unwrap();
        assert_eq!(view.document.is_some(), kept, "typed {typed}");
        assert_eq!(view.dirty, kept);
    }
}

/// Under Uncommitted, a commit does not move Details away from unsaved text.
#[test]
fn a_commit_does_not_move_on_from_unsaved_text() {
    let mut x = repo("x");
    x.unstaged = 1;
    let mut other = repo("other");
    other.unstaged = 1;
    let rig = rig_with(&[x, other], X);
    rig.run(FilterIntent::ToggleStatus {
        additive: false,
        status: StatusFilter::Dirty,
    });
    open_file(&rig, snapshot("a\n", WorkingFileLineEnding::Lf));
    type_text(&rig, "b\n");
    rig.engine.prints(
        r#"{"path":"/code/x","rel":"x","status":"committed","message":"m","count":1,"headOid":""}"#,
    );
    answer_read(&rig);
    rig.engine.prints(&list(&[repo("x")]));
    rig.run_here(WorkingTreeIntent::Commit {
        message: "m".to_string(),
        scope: CommitScope::Staged,
        amend: false,
    });
    assert_eq!(rig.engine.asked(&["--commit"]), 1);
    assert_eq!(rig.seen().details().path, X);
}

fn quit(rig: &Rig) -> std::sync::mpsc::Receiver<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    rig.turn(move |ctx| crate::window::quit::request(ctx, Box::new(move |ok| tx.send(ok).is_ok())));
    rx
}

#[test]
fn quit_requires_a_current_answer_and_a_clean_save() {
    for choice in [None, Some(0), Some(1)] {
        let rig = rig();
        open_file(&rig, snapshot("a", WorkingFileLineEnding::Lf));
        type_text(&rig, "b");
        let reply = quit(&rig);
        assert!(reply.try_recv().is_err());
        assert!(!quit(&rig).try_recv().unwrap());
        if let Some(choice) = choice {
            if choice == 0 {
                will_save(&rig, "b", vec![]);
                answer_refresh(&rig);
            }
            answer(&rig, choice);
        } else {
            let number = rig.seen().dialog.as_ref().unwrap().number;
            rig.run(WindowIntent::CloseDialog { attempt: 0, number });
        }
        assert_eq!(reply.try_recv().unwrap(), choice.is_some());
    }
}

#[test]
fn quit_does_not_discard_a_later_edit_or_replace_another_question() {
    let rig = rig();
    open_file(&rig, snapshot("a", WorkingFileLineEnding::Lf));
    type_text(&rig, "b");
    let reply = quit(&rig);
    type_text(&rig, "c");
    answer(&rig, 1);
    assert!(!reply.try_recv().unwrap());
    assert!(dirty(&rig));
    rig.run(FileEditorIntent::CloseFile);
    let number = rig.seen().dialog.as_ref().unwrap().number;
    assert!(!quit(&rig).try_recv().unwrap());
    assert_eq!(rig.seen().dialog.as_ref().unwrap().number, number);
}

#[test]
fn quit_waits_for_a_lease_and_freezes_new_work_only_after_delivery() {
    let rig = rig();
    let id = Lease::take(rig.ctx(), None, Holding::Transaction)
        .unwrap()
        .into_id();
    let reply = quit(&rig);
    assert!(reply.try_recv().is_err());
    rig.turn(move |ctx| ctx.update(|s| s.operations.end(id)));
    assert!(reply.try_recv().unwrap());
    assert!(Lease::take(rig.ctx(), None, Holding::Transaction).is_err());
    let other = self::rig();
    other.turn(|ctx| crate::window::quit::request(ctx, Box::new(|_| false)));
    assert!(!other.ctx().read(|s| s.operations.shutdown));
}

#[test]
fn quit_during_save_rechecks_warnings_and_new_edits() {
    for case in 0..4 {
        let rig = rig();
        open_file(&rig, snapshot("a", WorkingFileLineEnding::Lf));
        type_text(&rig, "b");
        if case == 1 {
            rig.files
                .saves
                .lock()
                .unwrap()
                .push_back(Err("failed".into()));
        } else {
            let warnings = if case == 2 {
                vec![WorkingFileSaveWarning::ChangedAfterSave]
            } else {
                vec![]
            };
            will_save(&rig, "b", warnings);
            answer_refresh(&rig);
        }
        rig.send(FileEditorIntent::SaveFile);
        let reply = quit(&rig);
        assert!(reply.try_recv().is_err());
        if case == 3 {
            rig.send(FileEditorIntent::EditFile {
                revision: revision(&rig),
                text: "later".into(),
            });
        }
        rig.finish_work();
        assert_eq!(reply.try_recv().unwrap(), case == 0);
    }
}

#[test]
fn quit_protects_a_retained_buffer_after_details_moved() {
    let rig = rig();
    open_file(&rig, snapshot("old", WorkingFileLineEnding::Lf));
    type_text(&rig, "unsaved");
    answer_read(&rig);
    rig.run(DetailsIntent::OpenDetails {
        path: "/code/other".into(),
    });
    let reply = quit(&rig);
    assert!(reply.try_recv().is_err());
    let number = rig.seen().dialog().number;
    assert_eq!(rig.seen().dialog().default_choice, None);
    rig.run(WindowIntent::CloseDialog { number, attempt: 0 });
    assert!(!reply.try_recv().unwrap());
    assert!(dirty(&rig));
}

#[test]
fn cancelling_pending_quit_keeps_the_transaction_running() {
    let rig = rig();
    let id = Lease::take(rig.ctx(), None, Holding::Transaction)
        .unwrap()
        .into_id();
    let response = quit(&rig);
    let waiting = rig.seen().dialog().clone();
    assert_eq!(waiting.kind, DialogKind::QuitWaiting);
    rig.send(WindowIntent::CloseDialog {
        number: waiting.number,
        attempt: waiting.attempt,
    });
    assert!(!response.try_recv().unwrap());
    assert!(rig.ctx().read(|s| s.operations.is_transaction(id)));
    rig.turn(move |ctx| ctx.update(|s| s.operations.end(id)));
    assert!(!rig.ctx().read(|s| s.operations.shutdown));
}
