use crate::api::window::{DialogKind, WindowIntent};
use crate::api::workspaces::WorkspacesIntent;
use crate::store::testing::{repo, Rig};
use gitdash_rules::dialog::Confirmation;

#[test]
fn closing_names_the_dialog_so_an_old_answer_cannot_close_a_new_one() {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.send(WorkspacesIntent::NewWorkspace { group: None });
    let old = rig.seen().dialog().number;
    rig.turn(|ctx| {
        super::ask(ctx, |_| {
            let confirmation = Confirmation::one("Push?".into(), "Sure?".into(), "Push", false);
            Some(super::Dialog::confirm(
                DialogKind::Push,
                confirmation,
                |_| {},
            ))
        });
    });
    rig.send(WindowIntent::CloseDialog {
        attempt: 0,
        number: old,
    });
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number: old,
        texts: vec!["Client".to_string()],
        choice: 0,
    });
    assert_eq!(rig.seen().dialog().kind, DialogKind::Push);
    assert!(rig.ctx().read(|state| state.workspaces.all().is_empty()));
}

mod plans {
    use super::super::plan::{plan, Landing, Planned};
    use super::super::{Dialog, Reply};
    use crate::api::details::DetailsIntent;
    use crate::api::repository_catalog::CatalogIntent;
    use crate::api::window::{DialogKind, WindowIntent};
    use crate::operations::run::Lease;
    use crate::operations::Holding;
    use crate::store::testing::{repo, Rig};
    use crate::store::Ctx;
    use gitdash_rules::dialog::{Confirmation, Countdown};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    const MAKING: Duration = Duration::from_secs(1);

    fn question() -> Dialog {
        let confirmation = Confirmation::one("Go?".into(), "Sure?".into(), "Go", false);
        Dialog::confirm(DialogKind::Trust, confirmation, |_| {})
    }

    /// Start a plan that takes [`MAKING`] to make. The cell counts how often it was carried out
    /// and whether a lease was held while it was.
    fn press(rig: &Rig, routine: bool) -> (Rc<std::cell::RefCell<Option<Landing>>>, Rc<Cell<u32>>) {
        let carried = Rc::new(Cell::new(0));
        let count = carried.clone();
        let landing = rig.start(move |ctx: Ctx| async move {
            plan(&ctx, move |ctx| async move {
                ctx.sleep(MAKING).await;
                Some(if routine {
                    Planned::routine(question(), move |ctx| {
                        let taken = Lease::take(ctx, None, Holding::Transaction);
                        count.set(count.get() + u32::from(taken.is_ok()));
                        taken.is_ok()
                    })
                } else {
                    Planned::ask(question())
                })
            })
            .await
        });
        (landing, carried)
    }

    #[test]
    fn a_plan_lands_as_its_moment_allows() {
        type Step = fn(&Rig);
        let cases: [(&str, bool, Step, Landing, Option<DialogKind>); 9] = [
            ("routine, nothing else", true, |_| {}, Landing::Apply, None),
            (
                "asks the user",
                false,
                |_| {},
                Landing::Show,
                Some(DialogKind::Trust),
            ),
            (
                "routine while a scan runs",
                true,
                |rig| rig.send(CatalogIntent::Rescan),
                Landing::Show,
                Some(DialogKind::Trust),
            ),
            (
                "routine while an operation runs",
                true,
                |rig| {
                    let lease = rig.start(|ctx| async move {
                        Lease::take(&ctx, None, Holding::Transaction)
                            .ok()
                            .map(Lease::into_id)
                    });
                    assert!(lease.take().flatten().is_some());
                },
                Landing::Show,
                Some(DialogKind::Trust),
            ),
            (
                "another repository was opened",
                true,
                |rig| {
                    let path = "/code/b".to_string();
                    rig.send(DetailsIntent::OpenDetails { path });
                },
                Landing::Stale,
                None,
            ),
            (
                "a newer plan was asked for",
                false,
                |rig| {
                    let newer = rig
                        .start(|ctx| async move { ctx.update(|state| state.dialogs.begin_plan()) });
                    assert!(newer.take().is_some());
                },
                Landing::Stale,
                None,
            ),
            (
                "a dialog was opened meanwhile",
                false,
                |rig| {
                    rig.send(crate::api::workspaces::WorkspacesIntent::NewWorkspace {
                        group: None,
                    });
                },
                Landing::Stale,
                Some(DialogKind::NewWorkspace),
            ),
            (
                "a dialog was opened and closed meanwhile",
                false,
                |rig| {
                    rig.send(crate::api::workspaces::WorkspacesIntent::NewWorkspace {
                        group: None,
                    });
                    let number = rig.seen().dialog().number;
                    rig.send(WindowIntent::CloseDialog { attempt: 0, number });
                },
                Landing::Stale,
                None,
            ),
            (
                "Details was closed",
                true,
                |rig| rig.send(DetailsIntent::CloseDetails),
                Landing::Stale,
                None,
            ),
        ];
        for (name, routine, step, landing, expected) in cases {
            let rig = Rig::with_repos(&[repo("a"), repo("b")]);
            let (landed, carried) = press(&rig, routine);
            step(&rig);
            rig.advance(MAKING);
            assert_eq!(*landed.borrow(), Some(landing), "{name}");
            let applied = u32::from(landing == Landing::Apply);
            assert_eq!(carried.get(), applied, "{name}");
            let shown = rig.seen().dialog.as_ref().map(|dialog| dialog.kind);
            assert_eq!(shown, expected, "{name}");
        }
    }

    #[test]
    fn nothing_to_show_lands_nowhere() {
        let rig = Rig::with_repos(&[repo("a")]);
        let landed = rig.start(|ctx| async move { plan(&ctx, |_| async { None }).await });
        assert_eq!(*landed.borrow(), Some(Landing::Stale));
        assert!(rig.seen().dialog.is_none());
    }

    #[test]
    fn a_dialog_that_starts_an_operation_waits_for_a_free_moment() {
        let rig = Rig::with_repos(&[repo("a")]);
        let answered = Arc::new(AtomicU32::new(0));
        let count = answered.clone();
        rig.turn(move |ctx| {
            super::super::ask(ctx, |_| {
                let confirmation = Confirmation::one("Go?".into(), "Sure?".into(), "Go", false);
                let dialog = Dialog::confirm(DialogKind::Trust, confirmation, move |_| {
                    count.fetch_add(1, Ordering::Relaxed);
                });
                Some(dialog.when_free().ending(Countdown::to_act()))
            });
        });
        assert!(rig.seen().dialog().ready);
        assert!(rig.seen().dialog().countdown.is_some());

        let lease = rig.start(|ctx| async move {
            Lease::take(&ctx, None, Holding::Transaction)
                .ok()
                .map(Lease::into_id)
        });
        let lease = lease.take().flatten().unwrap();
        assert!(!rig.seen().dialog().ready, "sent again once it has to wait");

        let number = rig.seen().dialog().number;
        let answer = Reply {
            texts: Vec::new(),
            choice: 0,
        };
        let early = answer.clone();
        rig.turn(move |ctx| super::super::answer(ctx, number, early));
        assert_eq!(answered.load(Ordering::Relaxed), 0);
        let waiting = rig.seen().dialog().clone();
        assert_eq!((waiting.number, waiting.attempt), (number, 1), "still open");

        rig.turn(move |ctx| ctx.update(|state| state.operations.end(lease)));
        let free = rig.seen().dialog().clone();
        assert!(free.ready);
        assert_eq!(free.attempt, 1);
        assert_eq!(
            free.countdown, None,
            "it may have been held, so it starts by hand now"
        );
        rig.send(WindowIntent::AnswerDialog {
            number,
            attempt: 0,
            texts: Vec::new(),
            choice: 0,
        });
        rig.send(WindowIntent::CloseDialog { number, attempt: 0 });
        assert_eq!(rig.seen().dialog().attempt, 1);
        assert_eq!(answered.load(Ordering::Relaxed), 0);
        rig.send(WindowIntent::AnswerDialog {
            number,
            attempt: 1,
            texts: answer.texts,
            choice: answer.choice,
        });
        assert_eq!(answered.load(Ordering::Relaxed), 1);
        assert!(rig.seen().dialog.is_none());
    }

    #[test]
    fn a_choice_names_one_of_the_actions() {
        let rig = Rig::with_repos(&[repo("a")]);
        let chosen = Arc::new(Mutex::new(None));
        for choice in [7, 1] {
            let keep = chosen.clone();
            rig.turn(move |ctx| {
                super::super::ask(ctx, |_| {
                    let mut confirmation =
                        Confirmation::one("Reset?".into(), "How?".into(), "Soft", false);
                    confirmation.actions.push(confirmation.actions[0].clone());
                    let dialog = Dialog::choose(DialogKind::Trust, confirmation, move |_, at| {
                        *keep.lock().unwrap() = Some(at);
                    });
                    Some(dialog)
                });
            });
            let number = rig.seen().dialog().number;
            rig.send(WindowIntent::AnswerDialog {
                attempt: 0,
                number,
                texts: Vec::new(),
                choice,
            });
        }
        assert_eq!(
            *chosen.lock().unwrap(),
            Some(1),
            "a place past the last action does nothing"
        );
    }
}
