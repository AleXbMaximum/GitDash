use crate::api::details::DetailsIntent;
use crate::api::window::{DialogContent, DialogKind, WindowIntent};
use crate::api::worktrees::WorktreesIntent;
use crate::store::testing::{flag_groups, list, recorded, repo, result, words, Rig};
use gitdash_core::{RepoDetail, RepoDiff, Worktree, WorktreeList};

const A: &str = "/code/a";

fn tree(path: &str, main: bool) -> Worktree {
    Worktree {
        path: path.to_string(),
        branch: "main".to_string(),
        main,
        ..Worktree::default()
    }
}

fn tree_list(trees: &[(&str, bool)]) -> String {
    serde_json::to_string(&WorktreeList {
        path: A.to_string(),
        rel: "a".to_string(),
        entries: trees.iter().map(|(path, main)| tree(path, *main)).collect(),
    })
    .unwrap()
}

fn opened() -> Rig {
    let rig = Rig::with_repos(&[repo("a")]);
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    let detail = RepoDetail {
        path: A.to_string(),
        ..RepoDetail::default()
    };
    rig.engine.prints(&serde_json::to_string(&detail).unwrap());
    rig.run(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    rig.engine
        .prints(&tree_list(&[(A, true), ("/elsewhere/a-wt", false)]));
    rig.run_here(WorktreesIntent::LoadWorktrees);
    rig.engine.calls.lock().unwrap().clear();
    rig
}

fn paths(rig: &Rig) -> Vec<String> {
    let seen = rig.seen();
    let view = seen.worktrees.as_ref().expect("a work-tree view");
    view.rows.iter().map(|row| row.path.clone()).collect()
}

fn answer(rig: &Rig, texts: &[&str], choice: u32) {
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: texts.iter().map(|text| text.to_string()).collect(),
        choice,
    });
}

#[test]
fn a_change_reads_the_list_and_looks_through_the_folders_only_when_git_acted() {
    struct Case {
        name: &'static str,
        status: &'static str,
        scans: usize,
    }
    for case in [
        Case {
            name: "added",
            status: "updated",
            scans: 1,
        },
        Case {
            name: "refused",
            status: "failed",
            scans: 0,
        },
        Case {
            name: "left for the user",
            status: "manual",
            scans: 0,
        },
    ] {
        let rig = opened();
        rig.here(WorktreesIntent::AskAddWorktree);
        assert_eq!(rig.seen().dialog().kind, DialogKind::WorktreeAdd);
        rig.engine.prints(&result(A, case.status));
        rig.engine
            .prints(&tree_list(&[(A, true), ("/code/a b-wt", false)]));
        rig.engine.prints(&list(&[repo("a")]));
        rig.engine.prints("[]");
        answer(&rig, &[" /code/a b-wt ", " side ", ""], 0);
        rig.finish_work();

        let name = case.name;
        let calls = rig.engine.calls.lock().unwrap().clone();
        let add = &calls[0];
        let at = |word: &str| add.iter().position(|w| w == word);
        assert_eq!(
            at("--worktree-add").map(|i| add[i + 1].as_str()),
            Some("/code/a b-wt"),
            "{name}"
        );
        assert_eq!(
            at("--worktree-branch").map(|i| add[i + 1].as_str()),
            Some("side")
        );
        assert_eq!(
            at("--worktree-from"),
            None,
            "{name}: an empty start is HEAD"
        );
        assert_eq!(paths(&rig), [A, "/code/a b-wt"], "{name}");
        assert_eq!(calls.len(), 2 + case.scans * 2, "{name}: {calls:?}");
        assert!(
            rig.ctx().read(|state| state.operations.is_idle()),
            "{name}: the lease is given back"
        );
    }
}

#[test]
fn removing_asks_twice_as_loudly_before_discarding_work() {
    let rig = opened();
    rig.here(WorktreesIntent::AskRemoveWorktree {
        path: A.to_string(),
    });
    assert!(
        rig.seen().dialog.is_none(),
        "the original checkout is the repository itself"
    );

    for (choice, forced) in [(0, false), (1, true)] {
        rig.here(WorktreesIntent::AskRemoveWorktree {
            path: "/elsewhere/a-wt".to_string(),
        });
        let DialogContent::Confirm { confirmation } = rig.seen().dialog().content.clone() else {
            panic!("no confirmation");
        };
        assert_eq!(confirmation.title, "Remove the work tree at a-wt?");
        assert!(confirmation.actions[1].danger && !confirmation.actions[0].danger);
        rig.engine.calls.lock().unwrap().clear();
        rig.engine.prints(&result(A, "updated"));
        rig.engine
            .prints(&tree_list(&[(A, true), ("/elsewhere/a-wt", false)]));
        rig.engine.prints(&list(&[repo("a")]));
        rig.engine.prints("[]");
        answer(&rig, &[], choice);
        rig.finish_work();
        assert_eq!(
            rig.engine.asked(&["--worktree-remove", "/elsewhere/a-wt"]),
            1
        );
        assert_eq!(rig.engine.asked(&["--worktree-force"]), usize::from(forced));
    }
}

#[test]
fn a_row_outside_every_folder_offers_its_folder_and_prune_asks_nothing() {
    let rig = opened();
    let seen = rig.seen();
    let view = seen.worktrees.as_ref().unwrap();
    assert!(view.rows[0].here && view.rows[0].remove_hint.is_none());
    assert_eq!(view.rows[1].outside_folder.as_deref(), Some("/elsewhere"));
    drop(seen);

    rig.engine.prints(&result(A, "updated"));
    rig.engine.prints(&tree_list(&[(A, true)]));
    rig.engine.prints(&list(&[repo("a")]));
    rig.engine.prints("[]");
    rig.run_here(WorktreesIntent::PruneWorktrees);
    assert_eq!(rig.engine.asked(&["--worktree-prune-apply"]), 1);
    assert_eq!(paths(&rig), [A]);
}

#[test]
fn a_failed_read_keeps_the_list_and_a_late_answer_is_dropped() {
    let rig = opened();
    rig.engine.answer(&[], Err("boom".to_string()));
    rig.run_here(WorktreesIntent::LoadWorktrees);
    let seen = rig.seen();
    let view = seen.worktrees.as_ref().unwrap();
    assert_eq!(view.error.as_deref(), Some("boom"));
    assert_eq!(view.rows.len(), 2);
    drop(seen);

    rig.here(WorktreesIntent::LoadWorktrees);
    rig.send(DetailsIntent::CloseDetails);
    rig.engine.prints(&tree_list(&[(A, true)]));
    rig.finish_work();
    assert!(rig.seen().worktrees.is_none());
}

#[test]
fn a_confirmed_removal_runs_on_the_repository_it_named_once_details_has_closed() {
    let rig = opened();
    rig.here(WorktreesIntent::AskRemoveWorktree {
        path: "/elsewhere/a-wt".to_string(),
    });
    rig.send(DetailsIntent::CloseDetails);
    rig.engine.prints(&result(A, "failed"));
    answer(&rig, &[], 0);
    rig.finish_work();
    assert_eq!(
        rig.engine
            .asked(&["--repo", A, "--worktree-remove", "/elsewhere/a-wt"]),
        1
    );
    assert_eq!(rig.engine.call_count(), 1, "there is no list to read again");
}

/// The interface built these arguments until they moved here (`recorded/argv.json`).
#[test]
fn recorded_arguments_for_every_work_tree_change() {
    let mut compared = 0;
    for case in recorded("argv") {
        let word = |index: usize| case.given[index].as_str().unwrap_or_default().to_string();
        let rig = opened();
        match case.function.as_str() {
            "worktreeAdd" => {
                rig.here(WorktreesIntent::AskAddWorktree);
                rig.engine.prints(&result(A, "failed"));
                rig.engine.prints(&tree_list(&[(A, true)]));
                answer(&rig, &[&word(2), &word(3), &word(4)], 0);
            }
            "worktreeRemove" => {
                rig.engine
                    .prints(&tree_list(&[(A, true), (&word(2), false)]));
                rig.run_here(WorktreesIntent::LoadWorktrees);
                rig.engine.calls.lock().unwrap().clear();
                rig.here(WorktreesIntent::AskRemoveWorktree { path: word(2) });
                rig.engine.prints(&result(A, "failed"));
                rig.engine.prints(&tree_list(&[(A, true)]));
                answer(&rig, &[], u32::from(case.given[3] == true));
            }
            // Without "apply" it only reports, which the window never asks for.
            "worktreePrune" if case.given[2] == true => {
                rig.engine.prints(&result(A, "failed"));
                rig.engine.prints(&tree_list(&[(A, true)]));
                rig.here(WorktreesIntent::PruneWorktrees);
            }
            _ => continue,
        }
        rig.finish_work();
        let ours = rig.engine.calls.lock().unwrap()[0].clone();
        let key = format!("{} / {}", case.function, case.name);
        assert_eq!(
            flag_groups(&ours),
            flag_groups(&words(&case.result)),
            "{key}"
        );
        compared += 1;
    }
    assert_eq!(compared, 8, "every work-tree change the window offers");
}
