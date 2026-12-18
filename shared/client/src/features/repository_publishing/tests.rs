use super::PublishField;
use crate::api::repository_publishing::PublishingIntent;
use crate::api::window::{DialogContent, WindowIntent};
use crate::ports::repository_publishing::HostedRepositoryCreationOutcome;
use crate::store::testing::{list, recorded, repo, words, Rig};
use gitdash_core::{Command, PublishEligibility, Repo, Request};
use gitdash_rules::repository_publishing::view::{PublishAct, PublishProjectView};
use gitdash_rules::repository_publishing::Destination;
use serde_json::json;

const URL: &str = "git@forge.example:ada/app.git";

/// A committed project that has never had a remote.
fn project() -> Repo {
    Repo {
        upstream: String::new(),
        remote: String::new(),
        head_oid: "1".repeat(40),
        publish_eligibility: PublishEligibility::Project,
        ..repo("app")
    }
}

/// The same project once the engine has attached `url` and pushed.
fn published(url: &str) -> Repo {
    Repo {
        remotes: vec!["origin".to_string()],
        remote_url: url.to_string(),
        upstream: "origin/main".to_string(),
        upstream_remote: "origin".to_string(),
        upstream_remote_ref: "refs/heads/main".to_string(),
        upstream_oid: "1".repeat(40),
        publish_eligibility: PublishEligibility::default(),
        ..project()
    }
}

fn view(rig: &Rig) -> PublishProjectView {
    rig.seen()
        .publish_project
        .clone()
        .expect("the wizard's view")
}

fn phase(rig: &Rig) -> String {
    view(rig).title
}

fn text(field: PublishField, value: &str) -> PublishingIntent {
    PublishingIntent::SetPublishText {
        field,
        value: value.to_string(),
    }
}

fn press(act: PublishAct) -> PublishingIntent {
    PublishingIntent::PressPublishAction { act }
}

fn opened() -> Rig {
    let rig = Rig::with_repos(&[project()]);
    rig.run(PublishingIntent::OpenPublishProject {
        path: Some("/code/app".to_string()),
    });
    rig
}

/// The wizard set to create `ada/app` on GitHub, its account checked.
fn on_github() -> Rig {
    let rig = opened();
    rig.run(PublishingIntent::SetPublishDestination {
        destination: Destination::GithubCli,
    });
    rig.run(PublishingIntent::CheckPublishAccount);
    rig
}

fn pushed(message: &str) -> String {
    json!({
        "path": "/code/app", "rel": "app", "status": "pushed",
        "message": message, "count": 1, "headOid": "1".repeat(40),
    })
    .to_string()
}

/// What the engine answers to one publish, and to the look at the repository after it.
fn engine_publishes(rig: &Rig, result: &str, after: Repo) {
    rig.engine.streams(&[result]);
    rig.engine.prints(&list(&[after]));
}

#[test]
fn the_engine_is_asked_exactly_as_the_recorded_cases_say() {
    for case in recorded("argv") {
        if case.function != "publishProject" {
            continue;
        }
        let given = |at: usize| case.given[at].as_str().unwrap().to_string();
        let roots = words(&case.given[0]);
        let command = Command::PublishProject {
            branch: given(2),
            remote: given(4),
            remote_url: given(3),
            expected_head: given(5),
        };
        let request = Request::new(&roots, command).on([given(1)]);
        assert_eq!(
            request.encode().unwrap(),
            words(&case.result),
            "{}",
            case.name
        );
    }
}

#[test]
fn an_empty_remote_is_attached_and_the_receipt_never_names_it() {
    let rig = opened();
    assert!(matches!(
        rig.seen().dialog.as_ref().map(|dialog| &dialog.content),
        Some(DialogContent::PublishProject)
    ));
    assert_eq!(
        view(&rig).target.map(|target| target.branch).as_deref(),
        Some("main")
    );

    rig.run(press(PublishAct::Publish));
    assert_eq!(
        view(&rig).error.as_deref(),
        Some("Enter the clone URL of an empty remote repository.")
    );

    rig.run(text(PublishField::RemoteUrl, &format!(" {URL} ")));
    assert_eq!(view(&rig).error, None);
    engine_publishes(
        &rig,
        &pushed(&format!("Pushed main to {URL}")),
        published(URL),
    );
    rig.run(press(PublishAct::Publish));

    assert_eq!(
        rig.engine
            .asked(&["--publish-project", "main", "--remote-url", URL]),
        1
    );
    assert_eq!(phase(&rig), "Project published");
    let receipt = rig.seen().receipts["/code/app"].message.clone();
    assert!(receipt.starts_with("Pushed main to <redacted"), "{receipt}");
}

#[test]
fn a_hosted_repository_is_created_only_after_its_account_is_checked() {
    let rig = opened();
    rig.run(PublishingIntent::SetPublishDestination {
        destination: Destination::GithubCli,
    });
    rig.run(press(PublishAct::Publish));
    let refused = view(&rig).error.unwrap();
    assert!(refused.starts_with("Enter the GitHub owner"), "{refused}");
    rig.run(text(PublishField::Owner, "ada"));
    rig.run(press(PublishAct::Publish));
    assert!(view(&rig)
        .error
        .unwrap()
        .starts_with("Check gh for this exact host"));

    rig.run(PublishingIntent::CheckPublishAccount);
    let github = view(&rig).configure.unwrap().github;
    assert_eq!(
        github.probe.map(|probe| probe.text).as_deref(),
        Some("Signed in as ada on github.com")
    );

    let created = "git@github.com:ada/app.git";
    engine_publishes(&rig, &pushed("Pushed main"), published(created));
    rig.run(press(PublishAct::Publish));
    assert_eq!(rig.hosts.created.lock().unwrap().len(), 1);
    assert_eq!(rig.engine.asked(&["--remote-url", created]), 1);
    assert_eq!(phase(&rig), "Project published");
    assert_eq!(view(&rig).hosted.unwrap().location, "github.com/ada/app");
}

#[test]
fn a_target_whose_creation_is_unresolved_is_never_asked_for_again() {
    let unresolved = [
        HostedRepositoryCreationOutcome::OutcomeUnknown {
            message: "The provider did not answer.".to_string(),
            web_url: None,
        },
        HostedRepositoryCreationOutcome::CreatedButNotAttachable {
            message: "It is not empty.".to_string(),
            web_url: Some("https://github.com/ada/app".to_string()),
        },
    ];
    for outcome in unresolved {
        let rig = on_github();
        rig.hosts.outcomes.lock().unwrap().push_back(outcome);
        rig.run(press(PublishAct::Publish));
        assert_eq!(phase(&rig), "Hosted repository needs inspection");
        assert!(view(&rig).issue.is_some());

        // Not by Publish again, not after closing, a reload or starting over, however spelled.
        rig.run(press(PublishAct::Publish));
        rig.run(press(PublishAct::Reset));
        assert_eq!(phase(&rig), "Hosted repository needs inspection");
        rig.run(press(PublishAct::Acknowledge));
        assert!(view(&rig)
            .error
            .unwrap()
            .starts_with("The inspected host/owner/name remains"));
        let number = rig.seen().dialog.as_ref().unwrap().number;
        rig.run(WindowIntent::CloseDialog { attempt: 0, number });
        rig.turn(|ctx| {
            ctx.update(|state| state.attach());
        });
        rig.run(PublishingIntent::OpenPublishProject { path: None });
        rig.run(PublishingIntent::ChoosePublishRepository {
            path: "/code/app".to_string(),
        });
        rig.run(PublishingIntent::SetPublishDestination {
            destination: Destination::GithubCli,
        });
        rig.run(text(PublishField::Owner, " ADA "));
        rig.run(text(PublishField::Name, "App"));
        rig.run(PublishingIntent::CheckPublishAccount);
        rig.run(press(PublishAct::Publish));
        assert!(view(&rig)
            .error
            .unwrap()
            .starts_with("GitDash will not repeat a create request"));
        assert_eq!(rig.hosts.created.lock().unwrap().len(), 1);

        // Another name is another repository.
        rig.run(text(PublishField::Name, "app-2"));
        engine_publishes(
            &rig,
            &pushed("Pushed"),
            published("git@github.com:ADA/app-2.git"),
        );
        rig.run(press(PublishAct::Publish));
        assert_eq!(rig.hosts.created.lock().unwrap().len(), 2);
    }
}

#[test]
fn only_a_creation_proven_not_to_have_happened_may_be_tried_again() {
    let rig = on_github();
    let message = "The name is taken.".to_string();
    let not_created = HostedRepositoryCreationOutcome::NotCreated { message };
    rig.hosts.outcomes.lock().unwrap().push_back(not_created);
    rig.run(press(PublishAct::Publish));
    assert_eq!(phase(&rig), "Publish local project");
    assert_eq!(view(&rig).error.as_deref(), Some("The name is taken."));

    engine_publishes(
        &rig,
        &pushed("Pushed"),
        published("git@github.com:ada/app.git"),
    );
    rig.run(press(PublishAct::Publish));
    assert_eq!(rig.hosts.created.lock().unwrap().len(), 2);
    assert_eq!(phase(&rig), "Project published");
}

#[test]
fn a_repository_that_changed_or_went_since_the_review_is_left_alone() {
    let changes: [(&str, Vec<Repo>); 2] = [
        (
            "moved on",
            vec![Repo {
                head_oid: "2".repeat(40),
                ..project()
            }],
        ),
        ("gone", Vec::new()),
    ];
    for (label, now) in changes {
        let rig = opened();
        rig.run(text(PublishField::RemoteUrl, URL));
        rig.engine.prints(&list(&now));
        rig.engine.prints("[]");
        rig.run(crate::api::repository_catalog::CatalogIntent::Rescan);
        rig.run(press(PublishAct::Publish));
        assert_eq!(rig.engine.asked(&["--publish-project"]), 0, "{label}");
        let error = view(&rig).error.unwrap();
        assert!(
            error.starts_with("The branch, HEAD, upstream"),
            "{label}: {error}"
        );
        assert_eq!(phase(&rig), "Publish local project", "{label}");
    }
}

/// The publish belongs to the workflow that started it, not to the page that pressed.
#[test]
fn a_reload_while_creating_lets_the_publish_finish() {
    let rig = on_github();
    let created = "git@github.com:ada/app.git";
    engine_publishes(&rig, &pushed("Pushed main"), published(created));
    rig.send(press(PublishAct::Publish));
    assert!(view(&rig).busy);
    rig.turn(|ctx| ctx.update(|state| state.attach()));
    rig.finish_work();
    assert_eq!(rig.hosts.created.lock().unwrap().len(), 1);
    assert_eq!(rig.engine.asked(&["--remote-url", created]), 1);
    assert_eq!(phase(&rig), "Project published");
}

#[test]
fn a_publish_that_fails_after_creating_is_retried_without_creating_again() {
    let rig = on_github();
    let refused = json!({
        "path": "/code/app", "rel": "app", "status": "failed",
        "message": "rejected", "count": 0, "headOid": "",
    })
    .to_string();
    engine_publishes(&rig, &refused, project());
    rig.run(press(PublishAct::Publish));
    assert_eq!(phase(&rig), "Publishing needs attention");
    let error = view(&rig).error.unwrap();
    assert!(
        error.starts_with("GitHub created ada/app. Publishing did not finish"),
        "{error}"
    );

    // Retry pushes to what was created, and does not create again.
    let created = "git@github.com:ada/app.git";
    engine_publishes(&rig, &pushed("Pushed"), published(created));
    rig.run(press(PublishAct::Publish));
    assert_eq!(rig.hosts.created.lock().unwrap().len(), 1);
    assert_eq!(rig.engine.asked(&["--remote-url", created]), 2);
    assert_eq!(phase(&rig), "Project published");
}

#[test]
fn a_draft_that_needs_attention_outlives_its_dialog() {
    let rig = Rig::with_repos(&[
        project(),
        Repo {
            path: "/code/b".to_string(),
            rel: "b".to_string(),
            ..project()
        },
    ]);
    rig.run(PublishingIntent::OpenPublishProject {
        path: Some("/code/app".to_string()),
    });
    rig.run(text(PublishField::RemoteUrl, URL));
    // The engine leaves no receipt, and the repository still has no remote.
    rig.engine.streams(&[]);
    rig.engine.prints(&list(&[project()]));
    rig.run(press(PublishAct::Publish));
    assert_eq!(phase(&rig), "Publishing needs attention");
    assert!(view(&rig).menu.available);
    let receipt = rig.seen().receipts["/code/app"].message.clone();
    assert_eq!(receipt, "The engine returned no publish receipt.");

    let number = rig.seen().dialog.as_ref().unwrap().number;
    rig.run(WindowIntent::CloseDialog { attempt: 0, number });
    rig.run(PublishingIntent::OpenPublishProject { path: None });
    assert_eq!(phase(&rig), "Publishing needs attention");
    rig.run(PublishingIntent::OpenPublishProject {
        path: Some("/code/b".to_string()),
    });
    let error = view(&rig).error.unwrap();
    assert_eq!(
        error,
        "Finish or review the incomplete publish for app before starting another."
    );
}

#[test]
fn only_the_newest_account_check_lands() {
    let rig = opened();
    rig.run(PublishingIntent::SetPublishDestination {
        destination: Destination::GithubCli,
    });
    rig.send(PublishingIntent::CheckPublishAccount);
    assert_eq!(
        view(&rig).configure.unwrap().github.check.label,
        "Checking gh…"
    );
    rig.run(text(PublishField::Host, "ghe.example"));
    let github = view(&rig).configure.unwrap().github;
    assert_eq!((github.host.as_str(), github.probe), ("ghe.example", None));
    assert_eq!(github.owner, "");
}

#[test]
fn nothing_is_published_while_something_else_runs_or_the_phase_forbids_it() {
    let rig = opened();
    rig.run(text(PublishField::RemoteUrl, URL));
    rig.turn(|ctx| {
        let lease =
            crate::operations::run::Lease::take(ctx, None, crate::operations::Holding::Transaction);
        // Held past this turn, as another operation would hold it.
        let _ = lease.map(crate::operations::run::Lease::into_id);
    });
    rig.run(press(PublishAct::Publish));
    assert_eq!(rig.engine.asked(&["--publish-project"]), 0);
    assert_eq!(phase(&rig), "Publish local project");
    assert_eq!(view(&rig).actions[0].label, "Attach and publish");
}
