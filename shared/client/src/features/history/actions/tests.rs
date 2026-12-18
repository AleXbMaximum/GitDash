use crate::api::details::DetailsIntent;
use crate::api::history::{BranchIntent, HistoryIntent};
use crate::api::window::{DialogContent, DialogKind, WindowIntent};
use crate::operations::run::Lease;
use crate::operations::Holding;
use crate::store::router::{self, FollowUp};
use crate::store::testing::{flag_groups, list, recorded, result, Rig};
use gitdash_core::Request;
use gitdash_core::{GraphCommit, RemoteBranchTip, Repo, RepoDetail, RepoDiff};
use gitdash_rules::dialog::Confirmation;
use gitdash_rules::history::actions::{self as rules, Ask, Destination, MenuEffect, ResumeStep};

const A: &str = "/code/a";

fn repo_a(edit: impl FnOnce(&mut Repo)) -> Repo {
    let mut repo = Repo {
        path: A.to_string(),
        rel: "a".to_string(),
        branch: "main".to_string(),
        head_oid: "c0".to_string(),
        branches: vec!["main".to_string(), "topic".to_string()],
        remote_branches: vec!["origin/topic".to_string()],
        remotes: vec!["origin".to_string()],
        ..Repo::default()
    };
    edit(&mut repo);
    repo
}

fn commit(sha: &str, parent: Option<&str>, refs: &[&str]) -> GraphCommit {
    GraphCommit {
        sha: sha.to_string(),
        parents: parent.into_iter().map(str::to_string).collect(),
        refs: refs.iter().map(|name| name.to_string()).collect(),
        head: sha == "c0",
        ..GraphCommit::default()
    }
}

/// HEAD on c0 with main; topic, its remote and a tag on c1.
fn detail() -> String {
    let detail = RepoDetail {
        path: A.to_string(),
        commits: vec![
            commit("c0", Some("c1"), &["main"]),
            commit("c1", Some("c2"), &["topic", "origin/topic", "tag: v1"]),
            commit("c2", None, &[]),
        ],
        head: Some(commit("c0", Some("c1"), &["main"])),
        ..RepoDetail::default()
    };
    serde_json::to_string(&detail).unwrap()
}

/// What Details reads when it opens or reads the repository again.
fn reads_details(rig: &Rig) {
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.engine.prints(&detail());
}

fn opened(repo: Repo) -> Rig {
    let rig = Rig::with_repos(&[repo]);
    reads_details(&rig);
    rig.run(DetailsIntent::OpenDetails {
        path: A.to_string(),
    });
    rig
}

fn open_menu(rig: &Rig, sha: &str, reference: Option<&str>) {
    rig.run_here(HistoryIntent::OpenHistoryMenu {
        sha: sha.to_string(),
        reference: reference.map(str::to_string),
    });
}

/// The place of the item whose label starts so, and whether it can be chosen.
fn item(rig: &Rig, label: &str) -> (u32, bool) {
    let seen = rig.seen();
    let menu = seen
        .history
        .as_ref()
        .unwrap()
        .menu
        .as_ref()
        .expect("a menu");
    let index = menu
        .items
        .iter()
        .position(|item| item.label.starts_with(label))
        .unwrap_or_else(|| panic!("no {label} in {:?}", menu.items));
    (index as u32, menu.items[index].enabled)
}

fn choose(rig: &Rig, label: &str) {
    let (index, _) = item(rig, label);
    rig.run_here(HistoryIntent::ChooseHistoryMenuItem { index });
}

fn confirmation(rig: &Rig) -> Confirmation {
    match rig.seen().dialog().content.clone() {
        DialogContent::Confirm { confirmation } => confirmation,
        other => panic!("not a confirmation: {other:?}"),
    }
}

/// Answer the open dialog with what the engine says next: the result, then the reads that follow.
fn answer(rig: &Rig, texts: &[&str], choice: u32, reread: bool) {
    rig.engine.calls.lock().unwrap().clear();
    rig.engine.prints(&result(A, "updated"));
    if reread {
        reads_details(rig);
        rig.engine.prints(&list(&[repo_a(|_| {})]));
    }
    let number = rig.seen().dialog().number;
    rig.run(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: texts.iter().map(|text| text.to_string()).collect(),
        choice,
    });
}

fn sent(rig: &Rig) -> Vec<String> {
    rig.engine
        .calls
        .lock()
        .unwrap()
        .first()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn every_action_asks_then_sends_exactly_what_it_asked_about() {
    struct Case {
        name: &'static str,
        sha: &'static str,
        reference: Option<&'static str>,
        item: &'static str,
        kind: DialogKind,
        texts: &'static [&'static str],
        choice: u32,
        argv: &'static [&'static str],
        absent: &'static [&'static str],
    }
    let cases = [
        Case {
            name: "create a branch",
            sha: "c1",
            reference: None,
            item: "Create branch at",
            kind: DialogKind::Branch,
            texts: &["topic2"],
            choice: 1,
            argv: &["--create-branch", "topic2", "--at", "c1"],
            absent: &["--checkout-new"],
        },
        Case {
            name: "create a branch and switch",
            sha: "c1",
            reference: None,
            item: "Create branch at",
            kind: DialogKind::Branch,
            texts: &["topic2"],
            choice: 0,
            argv: &["--create-branch", "topic2", "--checkout-new"],
            absent: &[],
        },
        Case {
            name: "tag with a message",
            sha: "c1",
            reference: None,
            item: "Tag ",
            kind: DialogKind::Tag,
            texts: &["v2", "msg"],
            choice: 0,
            argv: &["--tag", "v2", "--at", "c1", "--tag-message", "msg"],
            absent: &[],
        },
        Case {
            name: "a lightweight tag",
            sha: "c1",
            reference: None,
            item: "Tag ",
            kind: DialogKind::Tag,
            texts: &["v2", ""],
            choice: 0,
            argv: &["--tag", "v2"],
            absent: &["--tag-message"],
        },
        Case {
            name: "detach at a commit",
            sha: "c1",
            reference: None,
            item: "Checkout c1",
            kind: DialogKind::CheckoutCommit,
            texts: &[],
            choice: 0,
            argv: &["--checkout-commit", "c1"],
            absent: &[],
        },
        Case {
            name: "cherry-pick",
            sha: "c1",
            reference: None,
            item: "Cherry-pick",
            kind: DialogKind::CherryPick,
            texts: &[],
            choice: 0,
            argv: &["--cherry-pick", "c1", "--expected-branch", "main"],
            absent: &["--expected-head"],
        },
        Case {
            name: "revert",
            sha: "c1",
            reference: None,
            item: "Revert",
            kind: DialogKind::Revert,
            texts: &[],
            choice: 0,
            argv: &["--revert", "c1", "--expected-branch", "main"],
            absent: &["--expected-head"],
        },
        Case {
            name: "merge a commit",
            sha: "c1",
            reference: None,
            item: "Merge",
            kind: DialogKind::Merge,
            texts: &[],
            choice: 0,
            argv: &["--merge", "c1", "--expected-branch", "main"],
            absent: &["--force", "--expected-head"],
        },
        Case {
            name: "rebase onto a branch",
            sha: "c1",
            reference: Some("topic"),
            item: "Rebase",
            kind: DialogKind::Rebase,
            texts: &[],
            choice: 0,
            argv: &["--rebase", "topic", "--expected-branch", "main"],
            absent: &["--force", "--expected-head"],
        },
        Case {
            name: "reset hard",
            sha: "c1",
            reference: None,
            item: "Reset",
            kind: DialogKind::Reset,
            texts: &[],
            choice: 2,
            argv: &[
                "--reset",
                "c1",
                "--reset-mode",
                "hard",
                "--expected-branch",
                "main",
                "--expected-head",
                "c0",
            ],
            absent: &[],
        },
        Case {
            name: "reset soft",
            sha: "c1",
            reference: None,
            item: "Reset",
            kind: DialogKind::Reset,
            texts: &[],
            choice: 0,
            argv: &[
                "--reset",
                "c1",
                "--reset-mode",
                "soft",
                "--expected-head",
                "c0",
            ],
            absent: &[],
        },
        Case {
            name: "rename",
            sha: "c1",
            reference: Some("topic"),
            item: "Rename",
            kind: DialogKind::RenameBranch,
            texts: &["topic3"],
            choice: 0,
            argv: &["--rename-branch", "topic", "--to", "topic3"],
            absent: &[],
        },
        Case {
            name: "delete",
            sha: "c1",
            reference: Some("topic"),
            item: "Delete topic",
            kind: DialogKind::DeleteBranch,
            texts: &[],
            choice: 0,
            argv: &["--delete-branch", "topic"],
            absent: &["--force-delete"],
        },
        Case {
            name: "force delete",
            sha: "c1",
            reference: Some("topic"),
            item: "Delete topic",
            kind: DialogKind::DeleteBranch,
            texts: &[],
            choice: 1,
            argv: &["--delete-branch", "topic", "--force-delete"],
            absent: &[],
        },
        Case {
            name: "publish to the only remote",
            sha: "c1",
            reference: Some("topic"),
            item: "Publish",
            kind: DialogKind::Publish,
            texts: &[],
            choice: 0,
            argv: &[
                "--publish-branch",
                "topic",
                "--expected-local-oid",
                "c1",
                "--expect-remote-absent",
            ],
            absent: &["--to-remote"],
        },
        Case {
            name: "delete from the remote",
            sha: "c1",
            reference: Some("origin/topic"),
            item: "Delete origin/topic",
            kind: DialogKind::DeleteRemoteBranch,
            texts: &[],
            choice: 0,
            argv: &[
                "--delete-remote-branch",
                "origin/topic",
                "--expected-remote-oid",
                "c1",
            ],
            absent: &[],
        },
        Case {
            name: "delete a tag",
            sha: "c1",
            reference: Some("tag: v1"),
            item: "Delete v1",
            kind: DialogKind::DeleteTag,
            texts: &[],
            choice: 0,
            argv: &["--delete-tag", "v1"],
            absent: &[],
        },
    ];
    for case in cases {
        let name = case.name;
        let rig = opened(repo_a(|_| {}));
        open_menu(&rig, case.sha, case.reference);
        choose(&rig, case.item);
        let dialog = rig.seen().dialog().clone();
        assert_eq!(dialog.kind, case.kind, "{name}");
        assert!(
            dialog.countdown.is_none(),
            "{name}: no action here counts down"
        );
        if let DialogContent::Confirm { confirmation } = &dialog.content {
            let default = confirmation
                .actions
                .first()
                .filter(|_| !confirmation.no_default);
            assert!(
                default.is_none_or(|action| !action.danger || confirmation.actions.len() == 1),
                "{name}: a danger action is never the one Enter presses beside a safe one"
            );
        }
        answer(&rig, case.texts, case.choice, true);
        let argv = sent(&rig);
        let has = |word: &str| argv.iter().any(|w| w == word);
        for window in case.argv.windows(2) {
            let at = argv.iter().position(|w| w == window[0]);
            if window[0].starts_with("--") && !window[1].starts_with("--") {
                assert_eq!(
                    at.and_then(|i| argv.get(i + 1)).map(String::as_str),
                    Some(window[1]),
                    "{name}: {argv:?}"
                );
            }
        }
        assert!(case.argv.iter().all(|word| has(word)), "{name}: {argv:?}");
        assert!(
            case.absent.iter().all(|word| !has(word)),
            "{name}: {argv:?}"
        );
        assert!(has("--repo") && has(A), "{name}: one repository, named");
        assert_eq!(
            rig.seen()
                .details
                .as_ref()
                .unwrap()
                .receipt
                .as_ref()
                .map(|r| r.status.clone()),
            Some("updated".to_string()),
            "{name}: the receipt goes to Details"
        );
        assert!(
            rig.ctx().read(|state| state.operations.is_idle()),
            "{name}: the lease is given back"
        );
    }
}

#[test]
fn the_request_is_the_one_the_question_showed_even_after_the_repository_moved() {
    let rig = opened(repo_a(|repo| repo.sequencer = "merge".to_string()));
    rig.run_here(HistoryIntent::AskResume {
        step: ResumeStep::Abort,
    });
    let asked = confirmation(&rig);
    assert_eq!(asked.title, "Abort the merge?");
    assert!(asked.actions[0].danger);

    // The repository is now stopped in a rebase; the confirmation was about a merge.
    rig.engine.prints(&list(&[repo_a(|repo| {
        repo.sequencer = "rebase".to_string()
    })]));
    rig.start(|ctx| async move {
        crate::features::repository_catalog::scan::reprobe(&ctx, vec![A.to_string()], None).await;
    });
    rig.finish_work();
    answer(&rig, &[], 0, true);
    let argv = sent(&rig);
    let at = argv
        .iter()
        .position(|w| w == "--expected-operation")
        .unwrap();
    assert_eq!(
        argv[at + 1],
        "merge",
        "the engine refuses: it is a rebase now"
    );
    assert_eq!(
        argv[argv.iter().position(|w| w == "--resume").unwrap() + 1],
        "abort"
    );
}

/// The branch each question names is the one the engine is told, whatever is checked out by now.
#[test]
fn what_lands_on_a_branch_is_pinned_to_the_one_the_question_named() {
    for (label, named) in [
        ("Merge", "Merge topic into main?"),
        ("Rebase", "Rebase main onto topic?"),
    ] {
        let rig = opened(repo_a(|_| {}));
        open_menu(&rig, "c1", Some("topic"));
        choose(&rig, label);
        rig.engine
            .prints(&list(&[repo_a(|repo| repo.branch = "release".to_string())]));
        rig.start(|ctx| async move {
            crate::features::repository_catalog::scan::reprobe(&ctx, vec![A.to_string()], None)
                .await;
        });
        rig.finish_work();
        assert_eq!(confirmation(&rig).title, named);
        answer(&rig, &[], 0, true);
        assert_eq!(after(&sent(&rig), "--expected-branch"), Some("main"));
    }

    // A detached HEAD has no branch to name, so its commit stands for it.
    let rig = opened(repo_a(|repo| repo.branch = "HEAD".to_string()));
    open_menu(&rig, "c1", Some("topic"));
    choose(&rig, "Merge");
    answer(&rig, &[], 0, true);
    let argv = sent(&rig);
    assert_eq!(after(&argv, "--expected-branch"), None);
    assert_eq!(after(&argv, "--expected-head"), Some("c0"));
}

fn after<'a>(argv: &'a [String], flag: &str) -> Option<&'a str> {
    let at = argv.iter().position(|word| word == flag)?;
    argv.get(at + 1).map(String::as_str)
}

#[test]
fn a_reset_is_pinned_to_the_head_it_was_asked_from() {
    let rig = opened(repo_a(|_| {}));
    open_menu(&rig, "c2", None);
    choose(&rig, "Reset");

    // A commit made elsewhere moves HEAD to c9 while the question is open.
    let moved = RepoDetail {
        path: A.to_string(),
        commits: vec![
            commit("c9", Some("c0"), &["main"]),
            commit("c0", Some("c1"), &[]),
        ],
        head: Some(commit("c9", Some("c0"), &["main"])),
        ..RepoDetail::default()
    };
    let diff = serde_json::to_string(&RepoDiff::default()).unwrap();
    rig.engine.prints(&diff);
    rig.engine.prints(&diff);
    rig.engine.prints(&serde_json::to_string(&moved).unwrap());
    rig.start(|ctx| async move {
        router::follow(&ctx, FollowUp::RefreshDetailsOf(vec![A.to_string()])).await;
    });
    rig.finish_work();
    let head = rig.ctx().read(|state| {
        let detail = state.details.opened_detail()?;
        Some(detail.head.as_ref()?.sha.clone())
    });
    assert_eq!(head.as_deref(), Some("c9"), "Details has read the new HEAD");

    answer(&rig, &[], 2, true);
    assert_eq!(
        after(&sent(&rig), "--expected-head"),
        Some("c0"),
        "the engine refuses: c9 would be reset away unseen"
    );
}

#[test]
fn the_banner_offers_only_the_steps_git_has() {
    struct Case {
        name: &'static str,
        operation: &'static str,
        conflicts: usize,
        buttons: &'static [(&'static str, bool)],
    }
    for case in [
        Case {
            name: "a merge cannot skip",
            operation: "merge",
            conflicts: 0,
            buttons: &[("Continue", true), ("Abort", true)],
        },
        Case {
            name: "continue waits for every conflict",
            operation: "rebase",
            conflicts: 2,
            buttons: &[("Continue", false), ("Skip", true), ("Abort", true)],
        },
    ] {
        let name = case.name;
        let conflicts = (0..case.conflicts).map(|n| format!("f{n}")).collect();
        let rig = opened(repo_a(|repo| {
            repo.sequencer = case.operation.to_string();
            repo.conflicts = conflicts;
        }));
        let seen = rig.seen().history.clone().unwrap();
        let banner = seen.recovery.expect("a banner");
        let buttons: Vec<(&str, bool)> = banner
            .buttons
            .iter()
            .map(|button| (button.label.as_str(), button.enabled))
            .collect();
        assert_eq!(buttons, case.buttons, "{name}");
        for (step, offered) in [
            (ResumeStep::Continue, case.buttons[0].1),
            (ResumeStep::Skip, case.buttons.len() == 3),
        ] {
            rig.run_here(HistoryIntent::AskResume { step });
            assert_eq!(rig.seen().dialog.is_some(), offered, "{name}: {step:?}");
            let open = rig.seen().dialog.as_ref().map(|dialog| dialog.number);
            if let Some(number) = open {
                rig.run(WindowIntent::CloseDialog { attempt: 0, number });
            }
        }
    }
    let rig = opened(repo_a(|_| {}));
    assert!(rig.seen().history.as_ref().unwrap().recovery.is_none());
}

#[test]
fn a_disabled_item_does_nothing_and_a_copy_or_archive_is_the_windows() {
    let rig = opened(repo_a(|_| {}));
    open_menu(&rig, "c0", None);
    let (index, enabled) = item(&rig, "Cherry-pick");
    assert!(!enabled, "HEAD onto itself");
    rig.run_here(HistoryIntent::ChooseHistoryMenuItem { index });
    assert!(rig.seen().dialog.is_none());

    open_menu(&rig, "c1", Some("tag: v1"));
    let seen = rig.seen();
    let menu = seen.history.as_ref().unwrap().menu.clone().unwrap();
    drop(seen);
    let effects: Vec<&MenuEffect> = menu.items.iter().map(|item| &item.effect).collect();
    assert!(effects.contains(&&MenuEffect::Archive {
        path: A.to_string(),
        reference: "v1".to_string(),
        suggested: "a-v1.zip".to_string(),
    }));
    assert!(effects.contains(&&MenuEffect::Copy {
        text: "v1".to_string()
    }));

    // The save dialog can stay open while Details goes.
    rig.send(DetailsIntent::CloseDetails);
    rig.engine.calls.lock().unwrap().clear();
    rig.engine.prints(&result(A, "updated"));
    rig.run(BranchIntent::Archive {
        path: A.to_string(),
        reference: "v1".to_string(),
        out: "/tmp/o.zip".to_string(),
    });
    assert_eq!(
        rig.engine
            .asked(&["--repo", A, "--archive", "v1", "--out", "/tmp/o.zip"]),
        1
    );
    assert_eq!(
        rig.engine.call_count(),
        1,
        "nothing in the repository changed"
    );
}

#[test]
fn a_busy_repository_disables_what_would_change_it() {
    let rig = opened(repo_a(|_| {}));
    open_menu(&rig, "c1", None);
    assert!(item(&rig, "Revert").1);
    let lease = rig.start(|ctx| async move { Lease::take(&ctx, None, Holding::Transaction).ok() });
    assert!(!item(&rig, "Revert").1, "while something runs");
    assert!(item(&rig, "Copy commit hash").1, "a copy changes nothing");
    drop(lease);
    rig.turn(|_| {});
    assert!(item(&rig, "Revert").1);
}

#[test]
fn publishing_from_the_row_asks_which_remote_when_there_are_several() {
    let rig = opened(repo_a(|repo| {
        repo.remotes = vec!["origin".to_string(), "upstream".to_string()];
        repo.remote_branch_tips = vec![RemoteBranchTip {
            name: "upstream/main".to_string(),
            oid: "u1".to_string(),
        }];
    }));
    rig.run(BranchIntent::AskPublishBranch {
        path: A.to_string(),
    });
    let asked = confirmation(&rig);
    assert!(asked.no_default, "peer destinations have no default");
    let labels: Vec<&str> = asked.actions.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Publish branch to origin", "Publish branch to upstream"]
    );
    answer(&rig, &[], 1, true);
    let argv = sent(&rig);
    let after = |flag: &str| {
        let at = argv.iter().position(|w| w == flag)?;
        argv.get(at + 1).cloned()
    };
    assert_eq!(after("--publish-branch").as_deref(), Some("main"));
    assert_eq!(after("--expected-local-oid").as_deref(), Some("c0"));
    assert_eq!(after("--expected-remote-oid").as_deref(), Some("u1"));
    assert_eq!(after("--to-remote").as_deref(), Some("upstream"));
}

#[test]
fn a_new_branch_from_the_chip_starts_at_head() {
    let rig = opened(repo_a(|_| {}));
    rig.run(BranchIntent::AskNewBranch {
        path: A.to_string(),
    });
    assert_eq!(rig.seen().dialog().kind, DialogKind::NewBranch);
    answer(&rig, &["side"], 0, true);
    let argv = sent(&rig);
    assert!(argv.iter().any(|w| w == "--checkout-new"));
    assert!(!argv.iter().any(|w| w == "--at"), "HEAD, by naming nothing");
}

/// The interface built these arguments until they moved here (`recorded/argv.json`, kept for the
/// record). Each case the client can still express comes out word for word, but for order, `-o`,
/// which the engine reads as `--out`, and the default reset mode; the cases it cannot are named.
#[test]
fn recorded_arguments_for_every_history_action() {
    // Remote sync's merge and rebase on the way to a push send these; no graph action does.
    let not_from_the_graph = ["merge / guarded", "rebase / guarded"];
    let mut compared = 0;
    for case in recorded("argv") {
        let key = format!("{} / {}", case.function, case.name);
        if not_from_the_graph.contains(&key.as_str()) {
            continue;
        }
        let given = &case.given;
        let text = |index: usize| {
            given
                .get(index)
                .and_then(|value| value.as_str())
                .map(str::to_string)
        };
        let word = |index: usize| text(index).unwrap_or_default();
        let flag = |index: usize| given.get(index) == Some(&serde_json::Value::Bool(true));
        let asked = |ask: Ask, texts: Vec<String>, choice: u32| {
            // The interface sent no checkout.
            let checkout = super::Checkout {
                branch: None,
                head: None,
            };
            super::command(ask, texts, choice, checkout).expect("a request")
        };
        let command = match case.function.as_str() {
            "createBranch" => super::create_branch(
                vec![word(2)],
                text(3).filter(|at| !at.is_empty()),
                if flag(4) { rules::CREATE_AND_SWITCH } else { 1 },
            ),
            "deleteBranch" => asked(
                Ask::Delete { name: word(2) },
                Vec::new(),
                if flag(3) { rules::FORCE_DELETE } else { 0 },
            ),
            "renameBranch" => asked(Ask::Rename { name: word(2) }, vec![word(3)], 0),
            "publishBranch" => super::publish_command(
                word(2),
                word(3),
                Destination {
                    remote: text(5).filter(|remote| !remote.is_empty()),
                    expected: text(4).filter(|oid| !oid.is_empty()),
                },
            ),
            "deleteRemoteBranch" => asked(
                Ask::DeleteRemote {
                    name: word(2),
                    oid: word(3),
                },
                Vec::new(),
                0,
            ),
            "tagCommit" => asked(Ask::Tag { sha: word(3) }, vec![word(2), word(4)], 0),
            "deleteTag" => asked(Ask::DeleteTag { name: word(2) }, Vec::new(), 0),
            "checkoutCommit" => asked(Ask::CheckoutCommit { target: word(2) }, Vec::new(), 0),
            "archive" => super::archive_command(word(2), word(3)),
            "cherryPick" => asked(Ask::Pick { sha: word(2) }, Vec::new(), 0),
            "revertCommit" => asked(Ask::Revert { sha: word(2) }, Vec::new(), 0),
            "merge" | "rebase" => {
                let (target, label) = (word(2), word(2));
                let ask = if case.function == "merge" {
                    Ask::Merge { target, label }
                } else {
                    Ask::Rebase { target, label }
                };
                asked(ask, Vec::new(), 0)
            }
            "reset" => {
                let mode = ["soft", "mixed", "hard"]
                    .iter()
                    .position(|mode| *mode == word(3));
                asked(
                    Ask::Reset { sha: word(2) },
                    Vec::new(),
                    mode.unwrap() as u32,
                )
            }
            "resume" => {
                let step = match word(2).as_str() {
                    "continue" => ResumeStep::Continue,
                    "skip" => ResumeStep::Skip,
                    _ => ResumeStep::Abort,
                };
                super::resume_command(step, word(3))
            }
            _ => continue,
        };
        let roots: Vec<String> = serde_json::from_value(given[0].clone()).unwrap();
        let ours = Request::new(&roots, command)
            .on([word(1)])
            .encode()
            .unwrap();
        let theirs: Vec<String> = serde_json::from_value(case.result.clone()).unwrap();
        // The encoder leaves out the engine's default mode, which the interface spelled.
        let mut theirs = flag_groups(&theirs);
        theirs.retain(|group| group[..] != ["--reset-mode", "mixed"]);
        assert_eq!(flag_groups(&ours), theirs, "{key}");
        compared += 1;
    }
    assert_eq!(compared, 36, "every history case the interface recorded");
}
