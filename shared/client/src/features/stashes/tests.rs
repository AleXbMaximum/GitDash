use crate::api::details::DetailsIntent;
use crate::api::stashes::{StashMove, StashesIntent};
use crate::api::window::{DialogContent, DialogKind, WindowIntent};
use crate::store::testing::{flag_groups, list, recorded, repo, result, words, Rig};
use gitdash_core::{Repo, RepoDetail, RepoDiff, StashEntry, StashList};

const A: &str = "/code/a";

fn stash(index: i64, sha: &str, files: &[&str]) -> StashEntry {
    StashEntry {
        index,
        reference: format!("stash@{{{index}}}"),
        sha: sha.to_string(),
        message: format!("WIP {sha}"),
        date: 0,
        files: files.iter().map(|file| file.to_string()).collect(),
        new_files: Vec::new(),
    }
}

fn copy(entry: &StashEntry) -> StashEntry {
    StashEntry {
        files: entry.files.clone(),
        new_files: entry.new_files.clone(),
        ..stash(entry.index, &entry.sha, &[])
    }
}

fn stash_list(entries: &[StashEntry]) -> String {
    serde_json::to_string(&StashList {
        path: A.to_string(),
        rel: "a".to_string(),
        stashes: entries.iter().map(copy).collect(),
    })
    .unwrap()
}

/// What reading the open repository again asks, in order.
fn answer_read(rig: &Rig) {
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    let detail = RepoDetail {
        path: A.to_string(),
        ..RepoDetail::default()
    };
    rig.engine.prints(&serde_json::to_string(&detail).unwrap());
}

fn opened(a: Repo) -> Rig {
    let rig = Rig::with_repos(&[a]);
    answer_read(&rig);
    rig.run(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    rig.engine.calls.lock().unwrap().clear();
    rig
}

fn shas(rig: &Rig) -> Vec<String> {
    let seen = rig.seen();
    let view = seen.stashes.as_ref().expect("a stash view");
    view.rows.iter().map(|row| row.sha.clone()).collect()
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

/// After a change: its result, the list, the repository, and its row.
fn answer_change(rig: &Rig, after: &[StashEntry]) {
    rig.engine.prints(&result(A, "updated"));
    rig.engine.prints(&stash_list(after));
    answer_read(rig);
    rig.engine.prints(&list(&[repo("a")]));
}

#[test]
fn a_failed_read_keeps_the_list_and_says_why() {
    let rig = opened(repo("a"));
    rig.engine.prints(&stash_list(&[stash(0, "s0", &["x"])]));
    rig.run_here(StashesIntent::LoadStashes);
    assert_eq!(shas(&rig), ["s0"]);

    for (name, answer, error) in [
        ("an engine failure", Err("boom"), "boom"),
        ("no answer", Ok(""), "The engine returned no stash list."),
    ] {
        match answer {
            Ok(stdout) => rig.engine.prints(stdout),
            Err(message) => rig.engine.answer(&[], Err(message.to_string())),
        }
        rig.run_here(StashesIntent::LoadStashes);
        let seen = rig.seen();
        let view = seen.stashes.as_ref().unwrap();
        assert_eq!(view.error.as_deref(), Some(error), "{name}");
        assert_eq!(view.rows.len(), 1, "{name}");
        assert!(!view.loading, "{name}");
    }
}

#[test]
fn an_answer_for_an_earlier_opening_is_dropped() {
    let rig = opened(repo("a"));
    rig.here(StashesIntent::LoadStashes);
    rig.send(DetailsIntent::CloseDetails);
    answer_read(&rig);
    rig.send(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    rig.engine.prints(&stash_list(&[stash(0, "s0", &[])]));
    rig.finish_work();
    let seen = rig.seen();
    let view = seen.stashes.as_ref().unwrap();
    assert!(!view.loaded && view.rows.is_empty());
}

#[test]
fn an_older_read_does_not_replace_a_newer_one() {
    let rig = opened(repo("a"));
    rig.here(StashesIntent::LoadStashes);
    rig.here(StashesIntent::LoadStashes);
    rig.engine.prints(&stash_list(&[stash(0, "new", &[])]));
    rig.work_newest();
    rig.engine.prints(&stash_list(&[stash(0, "old", &[])]));
    rig.finish_work();
    assert_eq!(shas(&rig), ["new"]);
    assert!(!rig.seen().stashes.as_ref().unwrap().loading);
}

#[test]
fn a_confirmed_drop_runs_on_the_repository_it_named_once_details_has_moved_on() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    answer_read(&rig);
    rig.run(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    rig.engine.prints(&stash_list(&[stash(0, "s0", &["x"])]));
    rig.run_here(StashesIntent::LoadStashes);
    rig.here(StashesIntent::AskDropStash {
        sha: "s0".to_string(),
    });
    answer_read(&rig);
    rig.run(DetailsIntent::OpenDetails {
        path: "/code/b".to_string(),
    });

    rig.engine.calls.lock().unwrap().clear();
    rig.engine.prints(&result(A, "updated"));
    rig.engine.prints(&list(&[repo("a")]));
    answer(&rig, &[], 0);
    rig.finish_work();
    assert_eq!(
        rig.engine
            .asked(&["--repo", A, "--stash", "drop", "--stash-sha", "s0"]),
        1
    );
    assert_eq!(rig.engine.call_count(), 2, "b is not read for it");
    assert!(rig.seen().details().receipt.is_none(), "b did nothing");
}

#[test]
fn the_shown_entry_stays_while_it_is_on_the_stack() {
    let rig = opened(repo("a"));
    let entries = [stash(0, "s0", &[]), stash(1, "s1", &[])];
    rig.engine.prints(&stash_list(&entries));
    rig.run_here(StashesIntent::LoadStashes);
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.run(DetailsIntent::ShowStash {
        sha: Some("s1".to_string()),
    });
    answer_change(&rig, &entries);
    rig.run_here(StashesIntent::MoveStash {
        action: StashMove::Apply,
        sha: "s1".to_string(),
    });
    assert_eq!(rig.seen().details().stash.as_deref(), Some("s1"));
}

#[test]
fn a_drop_reads_out_the_files_and_names_the_entry_by_its_sha() {
    let rig = opened(repo("a"));
    let entries = [stash(0, "s0", &["a.rs", "b.rs"]), stash(1, "s1", &[])];
    rig.engine.prints(&stash_list(&entries));
    rig.run_here(StashesIntent::LoadStashes);
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.run(DetailsIntent::ShowStash {
        sha: Some("s0".to_string()),
    });

    rig.here(StashesIntent::AskDropStash {
        sha: "s0".to_string(),
    });
    let DialogContent::Confirm { confirmation } = rig.seen().dialog().content.clone() else {
        panic!("no confirmation");
    };
    assert_eq!(confirmation.title, "Drop stash@{0}?");
    assert!(confirmation.message.ends_with("· a.rs\n· b.rs"));
    assert!(confirmation.actions[0].danger);

    answer_change(&rig, &entries[1..]);
    answer(&rig, &[], 0);
    rig.finish_work();
    assert_eq!(
        rig.engine
            .asked(&["--stash", "drop", "--stash-index", "0", "--stash-sha", "s0"]),
        1
    );
    assert_eq!(shas(&rig), ["s1"]);
    assert_eq!(rig.seen().details().stash, None, "the shown entry is gone");
    assert_eq!(rig.engine.asked(&["--probe"]), 1);
}

#[test]
fn a_push_asks_what_goes_in_and_a_label() {
    let cases: [(&str, u32, &[&str], &[&str]); 3] = [
        (
            "tracked",
            2,
            &["push"],
            &["--include-untracked", "--stash-staged"],
        ),
        (
            "include new",
            1,
            &["push", "--include-untracked"],
            &["--stash-staged"],
        ),
        (
            "staged only",
            0,
            &["push", "--stash-staged"],
            &["--include-untracked"],
        ),
    ];
    for (name, choice, given, absent) in cases {
        let rig = opened(Repo {
            staged: 1,
            unstaged: 1,
            ..repo("a")
        });
        rig.here(StashesIntent::AskStashPush);
        assert_eq!(rig.seen().dialog().kind, DialogKind::StashPush, "{name}");
        answer_change(&rig, &[]);
        answer(&rig, &["  my label "], choice);
        rig.finish_work();
        let calls = rig.engine.calls.lock().unwrap().clone();
        let push = &calls[0];
        for word in given.iter().chain(&["--stash-message", "my label"]) {
            assert!(push.iter().any(|w| w == word), "{name}: {word} in {push:?}");
        }
        for word in absent {
            assert!(
                !push.iter().any(|w| w == word),
                "{name}: {word} in {push:?}"
            );
        }
    }

    // Nothing staged: Staged only is not an answer.
    let rig = opened(Repo {
        unstaged: 1,
        ..repo("a")
    });
    rig.here(StashesIntent::AskStashPush);
    answer(&rig, &[""], 0);
    rig.finish_work();
    assert_eq!(rig.engine.call_count(), 0);
}

#[test]
fn dropping_all_names_every_entry_it_read_out_and_apply_needs_no_question() {
    let rig = opened(repo("a"));
    let (s0, s1) = ("a".repeat(40), "b".repeat(40));
    let entries = [stash(0, &s0, &[]), stash(1, &s1, &[])];
    rig.engine.prints(&stash_list(&entries));
    rig.run_here(StashesIntent::LoadStashes);

    rig.here(StashesIntent::AskDropAllStashes);
    assert_eq!(rig.seen().dialog().kind, DialogKind::StashDropAll);
    answer_change(&rig, &[]);
    answer(&rig, &[], 0);
    rig.finish_work();
    let expected = format!("{s0},{s1}");
    assert_eq!(
        rig.engine
            .asked(&["clear", "--expected-stashes", &expected]),
        1
    );

    rig.engine.prints(&stash_list(&entries));
    rig.run_here(StashesIntent::LoadStashes);
    rig.engine.calls.lock().unwrap().clear();
    answer_change(&rig, &entries[1..]);
    rig.run_here(StashesIntent::MoveStash {
        action: StashMove::Pop,
        sha: s0.clone(),
    });
    assert_eq!(rig.engine.asked(&["--stash", "pop", "--stash-sha", &s0]), 1);
}

/// The interface built these arguments until they moved here (`recorded/argv.json`).
#[test]
fn recorded_arguments_for_every_stash_change() {
    let mut compared = 0;
    for case in recorded("argv") {
        let key = format!("{} / {}", case.function, case.name);
        // Both scopes at once, and a question about no entry: the window offers neither.
        let offered = !matches!(
            key.as_str(),
            "stashPush / both scopes are passed through"
                | "stashPush / everything"
                | "stashClear / none reviewed"
        );
        let given = &case.given;
        let rig = opened(Repo {
            staged: 1,
            unstaged: 1,
            ..repo("a")
        });
        match case.function.as_str() {
            "stashPush" if offered => {
                let option = |name: &str| given.get(2).and_then(|options| options.get(name));
                let message = option("message").and_then(|text| text.as_str());
                rig.here(StashesIntent::AskStashPush);
                answer_change(&rig, &[]);
                let choice = match (option("staged"), option("includeUntracked")) {
                    (Some(_), None) => 0,
                    (None, Some(_)) => 1,
                    _ => 2,
                };
                answer(&rig, &[message.unwrap_or_default()], choice);
            }
            "stashClear" if offered => {
                let entries: Vec<StashEntry> = (0..)
                    .zip(words(&given[2]))
                    .map(|(index, sha)| stash(index, &sha, &[]))
                    .collect();
                rig.engine.prints(&stash_list(&entries));
                rig.run_here(StashesIntent::LoadStashes);
                rig.here(StashesIntent::AskDropAllStashes);
                answer_change(&rig, &[]);
                answer(&rig, &[], 0);
            }
            "stashAction" => {
                let sha = given[3]["sha"].as_str().unwrap().to_string();
                let entry = stash(given[3]["index"].as_i64().unwrap(), &sha, &[]);
                rig.engine.prints(&stash_list(&[entry]));
                rig.run_here(StashesIntent::LoadStashes);
                let action = match given[2].as_str().unwrap() {
                    "apply" => Some(StashMove::Apply),
                    "pop" => Some(StashMove::Pop),
                    _ => None,
                };
                if let Some(action) = action {
                    answer_change(&rig, &[]);
                    rig.here(StashesIntent::MoveStash { action, sha });
                } else {
                    rig.here(StashesIntent::AskDropStash { sha });
                    answer_change(&rig, &[]);
                    answer(&rig, &[], 0);
                }
            }
            _ => continue,
        }
        rig.finish_work();
        let calls = rig.engine.calls.lock().unwrap().clone();
        let ours = calls
            .iter()
            .find(|call| call.iter().any(|word| word == "--json") && !call.contains(&"list".into()))
            .unwrap_or_else(|| panic!("{key}: nothing changed"));
        assert_eq!(
            flag_groups(ours),
            flag_groups(&words(&case.result)),
            "{key}"
        );
        compared += 1;
    }
    assert_eq!(compared, 11, "every stash change the window offers");
}
