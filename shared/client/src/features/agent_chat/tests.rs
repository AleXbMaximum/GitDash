use super::start;
use crate::api::agent_chat::{AgentChatIntent, Secret};
use crate::api::details::DetailsIntent;
use crate::api::window::{DialogKind, WindowIntent};
use crate::store::testing::{list, repo, MemoryStorage, Rig, UNSTORABLE_KEY};
use gitdash_rules::agent_chat::pane::AgentMark;
use gitdash_rules::agent_chat::transcript::{Activity, Shown, EXPIRED, STOPPED};
use gitdash_rules::agent_chat::vocabulary::{AgentEvent, Tier};
use serde_json::{json, Value};
use std::time::Duration;

const A: &str = "/code/a";

fn path() -> String {
    A.to_string()
}

/// A client that knows repository `a` and its providers, with a as `settings` left it.
fn chat_with_settings(settings: Option<Value>, blob: Option<&str>) -> Rig {
    let storage = MemoryStorage::default();
    *storage.file.lock().unwrap() = Ok(settings.map(|value| value.to_string()));
    if let Some(blob) = blob {
        let blobs = &storage.blobs;
        blobs
            .lock()
            .unwrap()
            .insert("agent-threads".into(), blob.into());
    }
    let rig = Rig::with_storage(storage);
    rig.engine.prints(&list(&[repo("a")]));
    rig.engine.prints("[]");
    rig.start(crate::features::repository_catalog::scan::start);
    rig.finish_work();
    rig.start(start);
    rig.finish_work();
    rig
}

fn chat() -> Rig {
    chat_with_settings(None, None)
}

fn open_details(rig: &Rig) {
    details_read(rig);
    rig.run(DetailsIntent::OpenDetails { path: path() });
    rig.engine.calls.lock().unwrap().clear();
}

/// What reading the open repository again asks the engine.
fn details_read(rig: &Rig) {
    rig.engine.prints("{}");
    rig.engine.prints("");
    rig.engine.prints("");
}

fn answer(text: &str) -> Vec<AgentEvent> {
    vec![
        AgentEvent::Started {
            session: "s1".into(),
            model: None,
            tools: Vec::new(),
        },
        AgentEvent::Text { delta: text.into() },
        done(),
    ]
}

fn done() -> AgentEvent {
    AgentEvent::Done {
        failed: false,
        text: None,
        cost_usd: None,
        input_tokens: None,
        output_tokens: None,
    }
}

fn say(rig: &Rig, prompt: &str) {
    rig.send(AgentChatIntent::SendAgent {
        path: path(),
        prompt: prompt.into(),
    });
}

fn use_provider(rig: &Rig, provider: &str) {
    rig.send(AgentChatIntent::SetAgentProvider {
        path: path(),
        provider: provider.into(),
    });
    rig.finish_work();
}

fn tier(rig: &Rig) -> Tier {
    rig.ctx().read(|state| state.agent_chat.threads[A].tier)
}

fn said(rig: &Rig) -> Vec<String> {
    rig.seen()
        .blocks()
        .iter()
        .filter_map(|block| match block {
            Shown::Agent { text } => Some(format!("agent:{text}")),
            Shown::Note { text } => Some(format!("note:{text}")),
            Shown::Error { text } => Some(format!("error:{text}")),
            _ => None,
        })
        .collect()
}

fn answer_dialog(rig: &Rig) {
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: Vec::new(),
        choice: 0,
    });
    rig.finish_work();
}

#[test]
fn an_answer_streams_into_the_transcript_of_the_open_repository() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    rig.agents.answers(answer("Hello"), Ok(()));
    say(&rig, "hi");
    assert!(rig.seen().pane().streaming);
    assert_eq!(
        rig.seen().marks.get(A).map(|mark| mark.activity),
        Some(Activity::Running)
    );
    rig.finish_work();
    assert_eq!(said(&rig), ["agent:Hello"]);
    assert!(!rig.seen().pane().streaming);
    assert!(
        rig.seen().marks.is_empty(),
        "an idle conversation wears no badge"
    );
    assert_eq!(rig.agents.requests()[0].session, None);

    rig.agents.answers(answer("again"), Ok(()));
    say(&rig, "more");
    rig.finish_work();
    assert_eq!(rig.agents.requests()[1].session.as_deref(), Some("s1"));
}

#[test]
fn an_interface_that_attaches_late_receives_the_whole_transcript() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    rig.agents.answers(answer("Hello"), Ok(()));
    say(&rig, "hi");
    rig.finish_work();
    *rig.seen() = Default::default();
    rig.turn(|ctx| {
        ctx.update(|state| state.attach());
    });
    assert_eq!(said(&rig), ["agent:Hello"]);
}

#[test]
fn a_provider_that_remembers_nothing_is_sent_the_conversation() {
    let rig = chat();
    use_provider(&rig, "openai");
    rig.agents.answers(answer("first"), Ok(()));
    say(&rig, "one");
    rig.finish_work();
    rig.agents.answers(answer("second"), Ok(()));
    say(&rig, "two");
    rig.finish_work();
    let history: Vec<(String, String)> = rig.agents.requests()[1]
        .history
        .iter()
        .map(|message| (message.role.clone(), message.text.clone()))
        .collect();
    assert_eq!(
        history,
        [
            ("user".to_string(), "one".to_string()),
            ("assistant".to_string(), "first".to_string())
        ]
    );
}

#[test]
fn an_expired_conversation_is_started_again_once_and_never_after_stop() {
    // Each: whether Stop was pressed during the turn that came back empty.
    for stopped in [false, true] {
        let rig = chat();
        open_details(&rig);
        use_provider(&rig, "codex");
        rig.agents.answers(answer("one"), Ok(()));
        say(&rig, "one");
        rig.finish_work();

        rig.agents.answers(Vec::new(), Ok(()));
        rig.agents.answers(answer("fresh"), Ok(()));
        say(&rig, "two");
        if stopped {
            rig.send(AgentChatIntent::StopAgent { path: path() });
        }
        rig.finish_work();
        let requests = rig.agents.requests();
        if stopped {
            assert_eq!(requests.len(), 2, "no retry after Stop");
            assert_eq!(said(&rig), ["agent:one", &format!("note:{STOPPED}")]);
        } else {
            assert_eq!(requests.len(), 3, "exactly one retry");
            assert_eq!(requests[1].session.as_deref(), Some("s1"));
            assert_eq!(requests[2].session, None);
            assert_eq!(
                said(&rig),
                ["agent:one", &format!("note:{EXPIRED}"), "agent:fresh"]
            );
        }
    }
}

#[test]
fn a_first_message_that_produced_nothing_is_not_tried_again() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    rig.agents.answers(Vec::new(), Ok(()));
    say(&rig, "one");
    rig.finish_work();
    assert_eq!(rig.agents.requests().len(), 1);
}

#[test]
fn a_turn_that_fails_says_why_and_marks_the_row() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    rig.agents.answers(Vec::new(), Err("rate limited".into()));
    say(&rig, "one");
    rig.finish_work();
    assert_eq!(said(&rig), ["error:rate limited"]);
    assert_eq!(
        rig.seen()
            .marks
            .get(A)
            .map(|mark: &AgentMark| mark.activity),
        Some(Activity::Failed)
    );
}

#[test]
fn stop_before_the_turn_has_started_still_stops_it() {
    let rig = chat();
    use_provider(&rig, "codex");
    rig.agents.answers(answer("too late"), Ok(()));
    say(&rig, "one");
    rig.send(AgentChatIntent::StopAgent { path: path() });
    let stopped = rig.ctx().read(|state| {
        let thread = &state.agent_chat.threads[A];
        thread.control.as_ref().map(|control| control.stopped())
    });
    assert_eq!(
        stopped,
        Some(true),
        "the turn's control is stopped before a worker takes it"
    );
    rig.finish_work();
}

#[test]
fn a_second_message_waits_for_the_first() {
    let rig = chat();
    use_provider(&rig, "codex");
    rig.agents.answers(answer("one"), Ok(()));
    say(&rig, "one");
    say(&rig, "two");
    rig.finish_work();
    assert_eq!(rig.agents.requests().len(), 1);
}

#[test]
fn a_tier_that_runs_commands_is_set_only_by_its_confirmation() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    assert_eq!(tier(&rig), Tier::Read, "codex runs commands from edit up");
    rig.send(AgentChatIntent::SetAgentTier {
        path: path(),
        tier: Tier::Edit,
    });
    assert_eq!(rig.seen().dialog().kind, DialogKind::AgentCommands);
    assert_eq!(tier(&rig), Tier::Read, "not before it is answered");
    answer_dialog(&rig);
    assert_eq!(tier(&rig), Tier::Edit);

    // A grant about one provider says nothing about another.
    use_provider(&rig, "claude");
    assert_eq!(tier(&rig), Tier::Edit, "claude's edit has no shell");
    use_provider(&rig, "codex");
    assert_eq!(tier(&rig), Tier::Read);

    // An answer that comes after the provider changed grants nothing.
    rig.send(AgentChatIntent::SetAgentTier {
        path: path(),
        tier: Tier::Full,
    });
    use_provider(&rig, "claude");
    answer_dialog(&rig);
    assert_eq!(tier(&rig), Tier::Read);
}

#[test]
fn a_tier_the_provider_does_not_offer_is_ignored() {
    let rig = chat();
    use_provider(&rig, "openai");
    rig.send(AgentChatIntent::SetAgentTier {
        path: path(),
        tier: Tier::Full,
    });
    assert!(rig.seen().dialog.is_none());
    assert_eq!(tier(&rig), Tier::Read);
}

fn saved_on(provider: &str, tier: &str) -> Value {
    json!({
        "agentDefault": provider,
        "agentSessions": {
            A: {"provider": provider, "session": "s1", "tier": tier, "projectSettings": false, "at": 1}
        }
    })
}

#[test]
fn a_restored_tier_that_runs_commands_comes_back_reduced() {
    let cases = [
        ("codex", "edit", Tier::Read),
        ("claude", "edit", Tier::Edit),
        ("claude", "full", Tier::Read),
    ];
    for (provider, saved, expected) in cases {
        let rig = chat_with_settings(Some(saved_on(provider, saved)), None);
        assert_eq!(tier(&rig), expected, "{provider} {saved}");
    }
}

#[test]
fn a_turn_sent_before_the_providers_are_known_carries_no_shell() {
    let storage = MemoryStorage::default();
    *storage.file.lock().unwrap() = Ok(Some(saved_on("codex", "edit").to_string()));
    let rig = Rig::with_storage(storage);
    rig.agents.answers(vec![done()], Ok(()));
    say(&rig, "hi");
    rig.finish_work();
    assert_eq!(rig.agents.requests()[0].tier, Tier::Read);
}

#[test]
fn conversations_saved_by_the_typescript_pane_come_back() {
    let blob = r#"{"/code/a":[{"kind":"you","text":"hi"},{"kind":"agent","text":"Hello"},{"kind":"tool","id":"t","name":"Read","verb":"read","target":"x.rs","state":"done"},{"kind":"foot","costUsd":0.01,"tokens":12}]}"#;
    let rig = chat_with_settings(Some(saved_on("claude", "edit")), Some(blob));
    open_details(&rig);
    assert_eq!(rig.seen().blocks().len(), 4);
    assert_eq!(said(&rig), ["agent:Hello"]);

    rig.agents.answers(answer("next"), Ok(()));
    say(&rig, "and");
    details_read(&rig);
    rig.finish_work();
    rig.advance(Duration::from_secs(1));
    rig.finish_work();
    assert_eq!(rig.agents.requests()[0].session.as_deref(), Some("s1"));
    let kept = rig.storage.blobs.lock().unwrap()["agent-threads"].clone();
    let kept: Value = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept[A].as_array().map(Vec::len), Some(7));
}

#[test]
fn a_turn_that_could_edit_reads_the_open_repository_again() {
    // Each: the tier the turn ran with, and whether Details is read again after it.
    for (tier_used, read_again) in [(Tier::Read, false), (Tier::Edit, true)] {
        let rig = chat();
        open_details(&rig);
        use_provider(&rig, "claude");
        rig.send(AgentChatIntent::SetAgentTier {
            path: path(),
            tier: tier_used,
        });
        rig.agents.answers(answer("ok"), Ok(()));
        say(&rig, "go");
        if read_again {
            details_read(&rig);
        }
        rig.finish_work();
        assert_eq!(
            rig.engine.call_count(),
            if read_again { 3 } else { 0 },
            "{tier_used:?}"
        );
    }
}

#[test]
fn a_new_conversation_waits_for_the_turn_and_then_forgets() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    rig.agents.answers(answer("one"), Ok(()));
    say(&rig, "one");
    rig.send(AgentChatIntent::NewAgentConversation { path: path() });
    rig.finish_work();
    assert_eq!(said(&rig), ["agent:one"], "refused while it ran");
    rig.send(AgentChatIntent::NewAgentConversation { path: path() });
    assert!(rig.seen().blocks().is_empty());
}

#[test]
fn a_failed_transcript_write_is_said() {
    let rig = chat();
    use_provider(&rig, "codex");
    *rig.storage.refuses.lock().unwrap() = true;
    rig.agents.answers(answer("one"), Ok(()));
    say(&rig, "one");
    rig.finish_work();
    rig.advance(Duration::from_secs(1));
    rig.finish_work();
    assert!(rig
        .sink
        .notices()
        .iter()
        .any(|notice| notice.contains("agent conversations")));
}

#[test]
fn an_api_key_is_stored_and_never_shown() {
    let rig = chat();
    rig.send(AgentChatIntent::ConfigureAgent {
        provider: "openai".into(),
    });
    *rig.agents.script().models.lock().unwrap() = Some(Ok(vec!["m1".into(), "m2".into()]));
    rig.send(AgentChatIntent::ListAgentModels {
        provider: "openai".into(),
        base_url: " http://x ".into(),
        model: "m1".into(),
        key: Some(Secret("sk-made-up".into())),
    });
    rig.finish_work();
    let config = rig.seen().agent.clone().unwrap().config.unwrap();
    assert_eq!(config.models, ["m1", "m2"]);
    assert_eq!(config.key_placeholder, "Saved — type to replace");
    assert_eq!(rig.keys.0.lock().unwrap()["openai"], "sk-made-up");
    let everything = format!("{:?}{}", rig.sink.patches.lock().unwrap(), rig.saved());
    assert!(
        !everything.contains("sk-made-up"),
        "the key appears in no patch and no setting"
    );
    assert_eq!(
        rig.saved()["agentEndpoints"]["openai"]["baseUrl"],
        json!("http://x")
    );
    assert_eq!(format!("{:?}", Secret("sk-made-up".into())), "Secret(…)");
}

#[test]
fn an_endpoint_added_by_name_opens_its_settings() {
    let rig = chat();
    rig.send(AgentChatIntent::AddAgentEndpoint);
    assert_eq!(rig.seen().dialog().kind, DialogKind::AddAgentEndpoint);
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: vec!["Local".into()],
        choice: 0,
    });
    rig.finish_work();
    let config = rig.seen().agent.clone().unwrap().config.unwrap();
    assert!(config.provider.starts_with("custom:"));
    assert_eq!(rig.saved()["agentCustom"][0]["label"], json!("Local"));
}

fn launch_native(rig: &Rig, provider: &str) {
    rig.send(AgentChatIntent::ChatWith {
        path: path(),
        provider: provider.into(),
    });
    assert_eq!(rig.seen().dialog().kind, DialogKind::NativeCli);
    answer_dialog(rig);
}

/// Why a turn sent now is refused, if it is.
fn turn_refusal(rig: &Rig) -> Option<String> {
    let blocks = || {
        rig.ctx().read(|state| {
            let thread = state.agent_chat.threads.get(A);
            let blocks = thread.map(|thread| thread.transcript.blocks().to_vec());
            blocks
                .unwrap_or_default()
                .iter()
                .map(Shown::of)
                .collect::<Vec<_>>()
        })
    };
    let before = blocks().len();
    let asked = rig.agents.requests().len();
    rig.agents.answers(vec![done()], Ok(()));
    say(rig, "hi");
    rig.finish_work();
    if rig.agents.requests().len() > asked {
        return None;
    }
    rig.agents.script().take_unused();
    blocks()[before..].iter().find_map(|block| match block {
        Shown::Error { text } => Some(text.clone()),
        _ => None,
    })
}

#[test]
fn an_agent_turn_and_a_native_cli_never_hold_a_repository_together() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    launch_native(&rig, "claude");
    let queued = rig.terminal.queued.lock().unwrap().len();
    assert_eq!(queued, 1);
    let refusal = turn_refusal(&rig).expect("a turn is refused while the CLI is held");
    assert!(refusal.contains("Claude Code"), "{refusal}");
    assert!(
        rig.agents.requests().is_empty(),
        "the provider was never asked"
    );

    // The terminal starts the CLI, then a second one replaces it.
    let first = rig.terminal.queued.lock().unwrap()[0].2.clone();
    first.started();
    launch_native(&rig, "codex");
    let second = rig.terminal.queued.lock().unwrap()[1].2.clone();
    second.started();
    // The replaced process ends after the new one started: the repository stays held.
    first.release();
    assert!(turn_refusal(&rig).is_some_and(|error| error.contains("Codex")));
    second.release();
    assert_eq!(turn_refusal(&rig), None, "free once the last CLI ended");
}

#[test]
fn a_native_cli_is_refused_while_a_turn_runs() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    let claim = rig.ctx().read(|state| {
        let occupancy = state.agent_chat.occupancy.clone();
        let turn = std::sync::Arc::new(crate::ports::agent_provider::TurnControl::new(
            "Codex".into(),
        ));
        occupancy.claim_turn(A, turn, &*rig.locks)
    });
    let _claim = claim.expect("the repository is free");
    launch_native(&rig, "claude");
    assert_eq!(rig.seen().dialog().kind, DialogKind::NativeCliError);
    assert!(rig.terminal.queued.lock().unwrap().is_empty());
}

#[test]
fn a_repository_held_by_another_gitdash_refuses_turns_and_native_clis() {
    let rig = chat();
    open_details(&rig);
    use_provider(&rig, "codex");
    rig.locks.elsewhere.lock().unwrap().insert(A.into());
    assert!(turn_refusal(&rig).is_some_and(|error| error.contains("another GitDash window")));
    launch_native(&rig, "claude");
    assert_eq!(rig.seen().dialog().kind, DialogKind::NativeCliError);
    assert!(rig.terminal.queued.lock().unwrap().is_empty());
    assert!(!rig.locks.held_here(A));
}

#[test]
fn a_key_that_cannot_be_stored_is_said_in_the_dialog_it_was_typed_in() {
    let rig = chat();
    // Each: the key typed, whether the dialog closes.
    for (key, closes) in [(UNSTORABLE_KEY, false), ("sk-made-up", true)] {
        rig.send(AgentChatIntent::ConfigureAgent {
            provider: "openai".into(),
        });
        rig.send(AgentChatIntent::SaveAgentConfig {
            provider: "openai".into(),
            base_url: "http://x".into(),
            model: "m1".into(),
            key: Some(Secret(key.into())),
        });
        rig.finish_work();
        let config = rig.seen().agent.clone().unwrap().config;
        assert_eq!(config.is_none(), closes, "{key}");
        if let Some(config) = config {
            assert!(config.message.contains("locked"), "{}", config.message);
        }
    }
}

#[test]
fn one_unreadable_provider_entry_costs_only_itself() {
    let settings = json!({
        "agentExes": { "claude": "/opt/claude", "codex": 7 },
        "agentEndpoints": { "openai": { "baseUrl": "http://x" }, "custom:a": 7 },
        "agentCustom": [{ "id": "custom:a", "label": "A" }, { "id": "custom:b" }],
    });
    let rig = chat_with_settings(Some(settings), None);
    use_provider(&rig, "codex");
    let saved = rig.saved();
    assert_eq!(saved["agentExes"], json!({ "claude": "/opt/claude" }));
    assert_eq!(
        saved["agentEndpoints"],
        json!({ "openai": { "baseUrl": "http://x", "model": "" } })
    );
    assert_eq!(
        saved["agentCustom"],
        json!([{ "id": "custom:a", "label": "A" }])
    );
}

#[test]
fn repository_settings_are_granted_to_the_provider_the_question_named() {
    for switched in [false, true] {
        let rig = chat();
        use_provider(&rig, "claude");
        rig.send(AgentChatIntent::SetAgentProjectSettings {
            path: path(),
            on: true,
        });
        if switched {
            use_provider(&rig, "codex");
        }
        answer_dialog(&rig);
        let granted = rig.ctx().read(|state| state.agent_chat.threads[A].project_settings);
        assert_eq!(granted, !switched);
    }
}
