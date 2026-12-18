//! Signing accounts in and publishing a project: the rules the TypeScript tests used to hold.

use gitdash_core::Repo;
use gitdash_rules::credentials::sign_in::{self, Capabilities, Input, SignInView, Stage};
use gitdash_rules::credentials::{
    account_for, scope_of, CredentialAccount, GroupSignIn, SignedOut,
};
use gitdash_rules::repository_publishing::{
    creation_target_key, refusal, repository_name, Destination, Phase, ProbeCheck, Request,
};

fn repo(remote: &str, remote_url: &str) -> Repo {
    Repo {
        path: "/code/app".to_string(),
        rel: "app".to_string(),
        remote: remote.to_string(),
        remote_url: remote_url.to_string(),
        branch: "main".to_string(),
        upstream: "origin/main".to_string(),
        head_oid: "a".repeat(40),
        ..Repo::default()
    }
}

#[test]
fn polling_never_outruns_the_server() {
    let cases = [
        (
            "a reported interval below the floor",
            sign_in::next_delay(1),
            5,
        ),
        ("a longer one is kept", sign_in::next_delay(12), 12),
        ("slow_down lengthens", sign_in::slowed(5, 10), 10),
        // Polling faster than the server allows earns another slow_down, so a smaller reported
        // interval must not speed the loop back up.
        ("slow_down never shortens", sign_in::slowed(10, 5), 10),
    ];
    for (label, delay, seconds) in cases {
        assert_eq!(delay, seconds, "{label}");
    }
    assert!(!sign_in::has_expired(900, 899));
    assert!(sign_in::has_expired(900, 900));
}

#[test]
fn an_account_is_found_however_its_remote_spelled_it() {
    // The engine folds when it writes; a lookup that did not would miss every entry.
    assert_eq!(scope_of("GitHub.com", "Ada"), "https://github.com/ada");
    assert_eq!(scope_of("ghe.internal", "  "), "https://ghe.internal");

    let accounts = [
        CredentialAccount::of("https://github.com/ada", "Ada"),
        CredentialAccount::of("https://ghe.internal", "builder"),
    ];
    let cases = [
        ("the exact account", "github.com/ada", Some("Ada")),
        ("another case", "GitHub.com/ADA", Some("Ada")),
        ("another account on the host", "github.com/grace", None),
        ("a whole-host sign-in", "ghe.internal/team", Some("builder")),
    ];
    for (label, wanted, found) in cases {
        let username = account_for(&accounts, wanted).map(|account| account.username.as_str());
        assert_eq!(username, found, "{label}");
    }
    assert_eq!(accounts[0].owner.as_deref(), Some("ada"));
    assert_eq!(accounts[1].owner, None);
}

#[test]
fn a_row_says_signed_out_only_where_a_credential_could_help() {
    let ada = [CredentialAccount::of("https://github.com/ada", "Ada")];
    let cases = [
        (
            "signed in",
            repo("github.com/ada/app", "https://github.com/ada/app.git"),
            true,
        ),
        (
            "another owner",
            repo("github.com/grace/app", "https://github.com/grace/app.git"),
            false,
        ),
        (
            "no remote",
            Repo {
                upstream: String::new(),
                ..repo("", "")
            },
            true,
        ),
        ("a local folder", repo("srv/git/app", "/srv/git/app"), true),
        (
            "a file URL",
            repo("/srv/git/app", "file:///srv/git/app.git"),
            true,
        ),
        ("a Windows folder", repo("C/git/app", "C:\\git\\app"), true),
        ("a relative folder", repo("../app", "../app"), true),
        (
            "scp-style ssh",
            repo("github.com/grace/app", "git@github.com:grace/app.git"),
            false,
        ),
    ];
    for (label, repo, covered) in cases {
        let badge = SignedOut::of(&repo, &ada);
        assert_eq!(badge.is_none(), covered, "{label}");
    }
    let badge = SignedOut::of(&repo("github.com/grace/app", ""), &ada).expect("signed out");
    assert!(badge
        .help
        .starts_with("GitDash has no credential for github.com/grace."));
}

#[test]
fn a_heading_offers_sign_in_or_sign_out() {
    let ada = [CredentialAccount::of("https://github.com/ada", "Ada")];
    let signed_in = GroupSignIn::of("github.com/ada", "github.com/ada", &ada);
    assert_eq!(
        signed_in,
        GroupSignIn::SignedIn {
            sign_out: "Sign out of Ada".to_string(),
            scope: "https://github.com/ada".to_string(),
        }
    );
    let GroupSignIn::SignedOut { label, help } = GroupSignIn::of("github.com/grace", "grace", &ada)
    else {
        panic!("grace has no credential");
    };
    assert_eq!(label, "Sign in…");
    assert!(help.starts_with("GitDash has no credential for grace."));
}

#[test]
fn the_sign_in_dialog_follows_its_stage() {
    let browser = Capabilities {
        device_flow_available: true,
        device_flow_problem: None,
        client_registration: Some("Iv1.example".to_string()),
    };
    let unregistered = Capabilities {
        device_flow_available: false,
        ..browser.clone()
    };
    let waiting = Stage::Waiting {
        user_code: "WXYZ-0000".to_string(),
        verification_uri: "https://github.com/login/device".to_string(),
        expires_in_seconds: 899,
    };
    let view = |host, stage: &Stage, capabilities: Option<&Capabilities>| {
        SignInView::of(&Input {
            host,
            owner: Some("ada"),
            stage,
            capabilities,
            saving_client: false,
        })
    };

    let idle = view("github.com", &Stage::Idle, Some(&browser));
    assert_eq!(idle.title, "Sign in to github.com/ada");
    assert_eq!(
        idle.browser.map(|button| button.label).as_deref(),
        Some("Sign in with GitHub")
    );
    assert_eq!(
        idle.token.map(|token| token.label).as_deref(),
        Some("Or paste an access token")
    );
    assert!(idle.registration.is_none());

    let waits = view("github.com", &waiting, Some(&browser));
    let shown = waits.waiting.expect("the code");
    assert_eq!(shown.user_code, "WXYZ-0000");
    assert_eq!(
        shown.note,
        "Waiting for approval. This code expires in 15 minutes."
    );
    assert!(!waits.dismiss_on_backdrop && waits.browser.is_none() && waits.token.is_none());

    let register = view("github.com", &Stage::Idle, Some(&unregistered));
    assert_eq!(
        register.registration.expect("the field").initial,
        "Iv1.example"
    );

    let elsewhere = view("gitlab.example", &Stage::Idle, Some(&unregistered));
    let token = elsewhere.token.expect("the token field");
    assert!(elsewhere.registration.is_none() && token.create.is_none());
    assert_eq!(token.label, "Paste an access token");

    let done = Stage::Done {
        message: sign_in::signed_in("github.com", "Ada"),
    };
    let finished = view("github.com", &done, Some(&browser));
    assert!(finished.done.is_some() && finished.token.is_none());

    assert_eq!(sign_in::token_page("gitlab.example"), None);
    assert!(sign_in::token_page("GitHub.com").is_some());
}

#[test]
fn a_project_publishes_only_from_a_complete_request() {
    let target = Repo {
        path: "/code/app".to_string(),
        rel: "app".to_string(),
        branch: "main".to_string(),
        head_oid: "b".repeat(40),
        publish_eligibility: gitdash_core::PublishEligibility::Project,
        ..Repo::default()
    };
    let probe = ProbeCheck {
        host: "github.com",
        available: true,
        authenticated: true,
    };
    let base = || Request {
        target: Some(&target),
        phase: Phase::Configure,
        destination: Destination::GithubCli,
        provided_remote_url: "",
        host: "github.com",
        owner: "ada",
        name: "app",
        unresolved: false,
        hosted: false,
        probe: Some(ProbeCheck { ..probe }),
    };
    let cases: [(&str, Request, Option<&str>); 6] = [
        ("complete", base(), None),
        (
            "no target",
            Request {
                target: None,
                ..base()
            },
            Some("Choose a committed"),
        ),
        (
            "no owner",
            Request {
                owner: " ",
                ..base()
            },
            Some("Enter the GitHub owner"),
        ),
        (
            "unresolved",
            Request {
                unresolved: true,
                ..base()
            },
            Some("GitDash will not repeat"),
        ),
        (
            "not checked",
            Request {
                probe: None,
                ..base()
            },
            Some("Check gh for this exact host"),
        ),
        (
            "a URL is empty",
            Request {
                destination: Destination::ProvidedRemoteUrl,
                ..base()
            },
            Some("Enter the clone URL"),
        ),
    ];
    for (label, request, refused) in cases {
        let given = refusal(&request);
        match refused {
            None => assert_eq!(given, None, "{label}"),
            Some(start) => assert!(given.is_some_and(|text| text.starts_with(start)), "{label}"),
        }
    }
}

#[test]
fn a_creation_target_is_one_however_it_is_spelled() {
    assert_eq!(
        creation_target_key("github", "GitHub.com ", "Ada", "App"),
        creation_target_key("github", "github.com", "ada", " app")
    );
    let names = [
        ("/code/app", "app"),
        ("/code/app.git/", "app"),
        ("C:\\code\\Tool.GIT", "Tool"),
        ("/", ""),
    ];
    for (path, name) in names {
        assert_eq!(repository_name(path), name, "{path}");
    }
}
