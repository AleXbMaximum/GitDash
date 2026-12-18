use crate::api::credentials::CredentialsIntent;
use crate::api::patch::PlatformEffect;
use crate::api::remote_sync::RemoteSyncIntent;
use crate::ports::credential_issuer::DevicePoll;
use crate::ports::credential_store::StoredAccount;
use crate::store::fake_hosts::{DEVICE_CODE, GRANTED};
use crate::store::testing::{list, repo, result, Rig};
use gitdash_rules::credentials::sign_in::SignInView;
use gitdash_rules::credentials::GroupSignIn;
use std::time::Duration;

const PASTED: &str = "pasted-secret-for-tests";

fn sign_in(account: &str) -> CredentialsIntent {
    CredentialsIntent::SignIn {
        account: account.to_string(),
    }
}

fn view(rig: &Rig) -> SignInView {
    rig.seen().sign_in.clone().expect("an open sign-in")
}

fn waiting_code(rig: &Rig) -> Option<String> {
    let view = rig.seen().sign_in.clone()?;
    view.waiting.map(|waiting| waiting.user_code)
}

/// Open a sign-in for Ada and start the browser route up to the shown code.
fn waiting() -> Rig {
    let rig = Rig::new();
    rig.run(sign_in("github.com/ada"));
    rig.run(CredentialsIntent::StartBrowserSignIn);
    rig
}

fn polls(rig: &Rig) -> usize {
    rig.hosts.polled_with.lock().unwrap().len()
}

fn granted() -> Result<DevicePoll, String> {
    Ok(DevicePoll::Granted {
        token: GRANTED.to_string(),
    })
}

#[test]
fn a_browser_sign_in_waits_for_approval_and_files_the_token_under_the_confirmed_account() {
    let rig = waiting();
    assert_eq!(waiting_code(&rig).as_deref(), Some("WXYZ-0000"));
    assert!(!view(&rig).dismiss_on_backdrop);
    let opened = rig.sink.effects.lock().unwrap().clone();
    let page = "https://github.com/login/device".to_string();
    assert_eq!(opened, [PlatformEffect::OpenUrl { url: page }]);

    // Never faster than the floor, and a slow_down lengthens every wait after it.
    rig.hosts.polls.lock().unwrap().extend([
        Ok(DevicePoll::Pending),
        Ok(DevicePoll::SlowDown {
            interval_seconds: 10,
        }),
        granted(),
    ]);
    let steps = [(4, 0), (1, 1), (5, 2), (9, 2), (1, 3)];
    for (seconds, expected) in steps {
        rig.advance(Duration::from_secs(seconds));
        rig.finish_work();
        assert_eq!(polls(&rig), expected, "after {seconds} more seconds");
    }

    assert_eq!(rig.hosts.polled_with.lock().unwrap()[0], DEVICE_CODE);
    let stored = rig.hosts.saved.lock().unwrap().clone();
    assert_eq!(stored, [("Ada".to_string(), GRANTED.to_string())]);
    let done = view(&rig).done.expect("signed in");
    assert!(
        done.starts_with("Signed in to github.com as Ada."),
        "{done}"
    );
    assert_eq!(
        rig.seen()
            .sign_in
            .as_ref()
            .and_then(|view| view.waiting.clone()),
        None
    );
}

#[test]
fn a_code_expires_counted_from_when_it_was_issued() {
    let rig = waiting();
    for _ in 0..11 {
        rig.advance(Duration::from_secs(5));
        rig.finish_work();
        // What happens on screen meanwhile does not restart the count.
        rig.run(CredentialsIntent::OpenVerificationPage);
    }
    assert_eq!(polls(&rig), 11);
    rig.advance(Duration::from_secs(5));
    rig.finish_work();
    assert_eq!(polls(&rig), 11, "the twelfth wait reaches the 60 seconds");
    let error = view(&rig).error.expect("expired");
    assert!(error.starts_with("The sign-in code expired"), "{error}");
}

#[test]
fn an_abandoned_sign_in_stops_and_nothing_of_it_lands_in_the_next() {
    type Abandon = fn(&Rig);
    let cases: [(&str, Abandon); 3] = [
        ("closed", |rig| rig.run(CredentialsIntent::CloseSignIn)),
        ("another opened", |rig| rig.run(sign_in("github.com/grace"))),
        ("the app stopped", |rig| rig.stop()),
    ];
    for (label, abandon) in cases {
        let rig = waiting();
        rig.hosts.polls.lock().unwrap().push_back(granted());
        // The poll is on its way when the user moves on.
        rig.advance(Duration::from_secs(5));
        abandon(&rig);
        rig.finish_work();
        rig.advance(Duration::from_secs(60));
        rig.finish_work();
        assert!(polls(&rig) <= 1, "{label}: no poll after it");

        let after = rig.seen().sign_in.clone();
        let landed = after.as_ref().is_some_and(|view| view.done.is_some());
        assert!(!landed, "{label}: the old answer reached what is open now");
        if label == "another opened" {
            assert_eq!(
                after.map(|view| view.title).as_deref(),
                Some("Sign in to github.com/grace")
            );
        }
    }
}

#[test]
fn a_pasted_token_is_trimmed_checked_and_never_kept_after_a_failure() {
    let rig = Rig::new();
    rig.run(sign_in("gitlab.example/ada"));
    let token = view(&rig).token.expect("the token field");
    assert_eq!(token.label, "Paste an access token");

    rig.run(CredentialsIntent::SaveToken {
        token: "   ".to_string(),
    });
    assert_eq!(view(&rig).error.as_deref(), Some("Enter an access token."));

    *rig.hosts.identity.lock().unwrap() = Err("The host refused it.".to_string());
    rig.send(CredentialsIntent::SaveToken {
        token: PASTED.to_string(),
    });
    assert!(view(&rig).token.expect("still asked").verifying);
    rig.finish_work();
    assert_eq!(view(&rig).error.as_deref(), Some("The host refused it."));
    assert!(rig.hosts.saved.lock().unwrap().is_empty());

    *rig.hosts.identity.lock().unwrap() = Ok("Ada".to_string());
    rig.run(CredentialsIntent::SaveToken {
        token: format!("  {PASTED}  "),
    });
    let stored = rig.hosts.saved.lock().unwrap().clone();
    assert_eq!(stored, [("Ada".to_string(), PASTED.to_string())]);
    let done = view(&rig).done.expect("signed in");
    assert!(
        done.starts_with("Signed in to gitlab.example as Ada."),
        "{done}"
    );
}

#[test]
fn no_secret_reaches_a_patch_an_effect_or_a_debug_line() {
    let rig = waiting();
    rig.hosts.polls.lock().unwrap().push_back(granted());
    rig.advance(Duration::from_secs(5));
    rig.finish_work();
    rig.run(sign_in("gitlab.example/ada"));
    rig.run(CredentialsIntent::SaveToken {
        token: PASTED.to_string(),
    });
    *rig.hosts.identity.lock().unwrap() = Err("rejected".to_string());
    rig.run(CredentialsIntent::SaveToken {
        token: PASTED.to_string(),
    });

    let patches = rig.sink.patches.lock().unwrap();
    let effects = rig.sink.effects.lock().unwrap();
    let mut seen: Vec<String> = patches
        .iter()
        .map(|patch| serde_json::to_string(patch).unwrap())
        .collect();
    seen.extend(
        effects
            .iter()
            .map(|effect| serde_json::to_string(effect).unwrap()),
    );
    seen.push(format!(
        "{:?}",
        CredentialsIntent::SaveToken {
            token: PASTED.to_string()
        }
    ));
    assert!(
        seen.iter().any(|line| line.contains("WXYZ-0000")),
        "the user code is shown"
    );
    for secret in [DEVICE_CODE, GRANTED, PASTED] {
        let leaks: Vec<&String> = seen.iter().filter(|line| line.contains(secret)).collect();
        assert!(leaks.is_empty(), "{secret} in {leaks:?}");
    }
}

#[test]
fn opening_a_sign_in_leaves_a_plan_on_its_way_out_of_date() {
    let rig = Rig::new();
    let plan = rig.start(|ctx| async move { ctx.update(|state| state.dialogs.begin_plan()) });
    let plan = plan.take().unwrap();
    rig.run(sign_in("github.com/ada"));
    let current =
        rig.start(move |ctx| async move { ctx.read(|state| state.dialogs.is_current(plan)) });
    assert_eq!(current.take(), Some(false));
}

#[test]
fn the_list_follows_the_store_and_rereads_it_when_a_remote_refuses() {
    let rig = Rig::with_repos(&[repo("app")]);
    let signed_out = |rig: &Rig| {
        let seen = rig.seen();
        let row = &seen.rows["/code/app"];
        row.signed_out.is_some()
    };
    let heading = |rig: &Rig| rig.seen().listing().groups[0].sign_in.clone();
    assert!(signed_out(&rig));
    assert!(matches!(heading(&rig), Some(GroupSignIn::SignedOut { .. })));

    // The CLI signed in meanwhile; a fetch refused for want of a credential is what tells.
    *rig.hosts.accounts.lock().unwrap() = Ok(vec![StoredAccount {
        scope: "https://github.com/ada".to_string(),
        username: "Ada".to_string(),
    }]);
    let refused =
        result("/code/app", "failed").replace("\"headOid\"", "\"reason\":\"auth\",\"headOid\"");
    rig.engine.streams(&[&refused]);
    rig.engine.prints(&list(&[repo("app")]));
    rig.engine.prints("[]");
    rig.send(crate::api::repository_filter::FilterIntent::SelectVisible { on: true });
    let generation = rig.seen().listing().batch_generation;
    rig.run(RemoteSyncIntent::FetchSelection { generation });
    assert!(!signed_out(&rig));
    let Some(GroupSignIn::SignedIn { sign_out, scope }) = heading(&rig) else {
        panic!("signed in");
    };
    assert_eq!(sign_out, "Sign out of Ada");

    rig.run(CredentialsIntent::SignOut { scope });
    assert_eq!(rig.hosts.forgotten.lock().unwrap().len(), 1);
    assert!(signed_out(&rig));
}

#[test]
fn only_known_pages_are_opened() {
    let rig = Rig::new();
    rig.run(sign_in("gitlab.example/ada"));
    rig.run(CredentialsIntent::OpenTokenPage);
    rig.run(CredentialsIntent::OpenRegistrationPage);
    rig.run(CredentialsIntent::OpenVerificationPage);
    assert!(rig.sink.effects.lock().unwrap().is_empty());

    rig.run(sign_in("github.com/ada"));
    rig.run(CredentialsIntent::OpenTokenPage);
    let opened = rig.sink.effects.lock().unwrap().clone();
    let PlatformEffect::OpenUrl { url } = &opened[0] else {
        panic!("a page");
    };
    assert!(url.starts_with("https://github.com/settings/tokens/new"));
}
