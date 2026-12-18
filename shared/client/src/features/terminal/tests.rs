use crate::api::agent_chat::AgentChatIntent;
use crate::api::details::DetailsIntent;
use crate::api::terminal::TerminalIntent;
use crate::api::window::{DialogKind, WindowIntent};
use crate::features::agent_chat::start;
use crate::store::testing::{repo, Rig};

const A: &str = "/code/a";

fn rig() -> Rig {
    let rig = Rig::with_repos(&[repo("a")]);
    rig.start(start);
    rig.finish_work();
    rig.engine.prints("{}");
    rig.engine.prints("");
    rig.engine.prints("");
    rig.run(DetailsIntent::OpenDetails { path: A.into() });
    rig
}

fn answer(rig: &Rig) {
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
fn a_native_cli_starts_only_after_its_confirmation_and_shows_the_terminal() {
    let rig = rig();
    let mount = rig.seen().terminal.clone().unwrap().mount;
    rig.send(AgentChatIntent::ChatWith {
        path: A.into(),
        provider: "claude".into(),
    });
    assert_eq!(rig.seen().dialog().kind, DialogKind::NativeCli);
    assert!(rig.terminal.queued.lock().unwrap().is_empty());
    answer(&rig);
    assert!(
        rig.seen().dialog.is_none(),
        "the launching notice closed itself"
    );
    let terminal = rig.seen().terminal.clone().unwrap();
    assert_eq!(terminal.native_cli.as_deref(), Some("claude"));
    assert!(terminal.mount > mount);
    assert_eq!(terminal.wording.title, "Native CLI — Claude Code");

    rig.run(TerminalIntent::EndTerminalSession {
        handle: crate::ports::terminal::TerminalHandle {
            repo: A.into(),
            session: "1".into(),
            generation: "1".into(),
            provider: None,
        },
        mount: terminal.mount,
    });
    assert_eq!(*rig.terminal.closed.lock().unwrap(), [A]);
    assert_eq!(rig.seen().terminal.clone().unwrap().native_cli, None);
}

#[test]
fn a_launch_the_terminal_refuses_is_reported() {
    let rig = rig();
    *rig.terminal.refuses.lock().unwrap() = Some("no pty".into());
    rig.send(AgentChatIntent::ChatWith {
        path: A.into(),
        provider: "claude".into(),
    });
    answer(&rig);
    let dialog = rig.seen().dialog().clone();
    assert_eq!(dialog.kind, DialogKind::NativeCliError);
    // The seat it took is let go with the failed launch.
    rig.agents.answers(Vec::new(), Ok(()));
    rig.send(AgentChatIntent::SendAgent {
        path: A.into(),
        prompt: "hi".into(),
    });
    rig.engine.prints("{}");
    rig.engine.prints("");
    rig.engine.prints("");
    rig.finish_work();
    assert_eq!(rig.agents.requests().len(), 1);
}

#[test]
fn only_a_provider_with_its_own_cli_is_offered() {
    let rig = rig();
    let offered: Vec<String> = rig
        .seen()
        .agent
        .clone()
        .unwrap()
        .chat_with
        .into_iter()
        .map(|c| c.provider)
        .collect();
    assert_eq!(offered, ["claude", "codex"]);
    rig.send(AgentChatIntent::ChatWith {
        path: A.into(),
        provider: "openai".into(),
    });
    assert!(rig.seen().dialog.is_none());
}

fn chat_with(rig: &Rig, path: &str, provider: &str) {
    rig.send(AgentChatIntent::ChatWith {
        path: path.into(),
        provider: provider.into(),
    });
}

/// Answer the confirmation, and leave the launch waiting for its worker.
fn confirm(rig: &Rig) {
    let number = rig.seen().dialog().number;
    rig.send(WindowIntent::AnswerDialog {
        attempt: 0,
        number,
        texts: Vec::new(),
        choice: 0,
    });
}

#[test]
fn no_second_launch_starts_while_one_is_under_way() {
    let rig = rig();
    chat_with(&rig, A, "claude");
    confirm(&rig);
    assert_eq!(rig.seen().dialog().kind, DialogKind::NativeCliLaunching);
    chat_with(&rig, A, "codex");
    assert_eq!(
        rig.seen().dialog().kind,
        DialogKind::NativeCliLaunching,
        "not asked again"
    );
    rig.finish_work();
    assert_eq!(rig.terminal.queued.lock().unwrap().len(), 1);
    chat_with(&rig, A, "codex");
    assert_eq!(
        rig.seen().dialog().kind,
        DialogKind::NativeCli,
        "free again"
    );
}

#[test]
fn a_failed_launch_is_said_after_its_status_was_hidden_but_not_over_another_dialog() {
    // Each: whether the user hid the launching status before the launch failed.
    for hide in [false, true] {
        let rig = rig();
        *rig.terminal.refuses.lock().unwrap() = Some("denied".into());
        chat_with(&rig, A, "claude");
        confirm(&rig);
        if hide {
            let number = rig.seen().dialog().number;
            rig.send(WindowIntent::CloseDialog { attempt: 0, number });
        }
        rig.finish_work();
        let kind = rig.seen().dialog.as_ref().map(|dialog| dialog.kind);
        assert_eq!(kind, Some(DialogKind::NativeCliError), "hidden: {hide}");
    }

    let rig = rig();
    *rig.terminal.refuses.lock().unwrap() = Some("denied".into());
    chat_with(&rig, A, "claude");
    confirm(&rig);
    rig.send(AgentChatIntent::AddAgentEndpoint);
    rig.finish_work();
    assert_eq!(rig.seen().dialog().kind, DialogKind::AddAgentEndpoint);
}

#[test]
fn a_launch_for_another_repository_opens_that_one_with_its_terminal() {
    let rig = Rig::with_repos(&[repo("a"), repo("b")]);
    rig.start(start);
    rig.finish_work();
    rig.engine.prints("{}");
    rig.engine.prints("");
    rig.engine.prints("");
    rig.run(DetailsIntent::OpenDetails { path: A.into() });
    chat_with(&rig, "/code/b", "codex");
    confirm(&rig);
    rig.engine.prints("{}");
    rig.engine.prints("");
    rig.engine.prints("");
    rig.finish_work();
    let details = rig.seen().details().clone();
    assert_eq!(details.path, "/code/b");
    assert!(details.dock.open);
    assert_eq!(
        rig.seen().terminal.clone().unwrap().native_cli.as_deref(),
        Some("codex")
    );
}

#[test]
fn closing_a_terminal_survives_a_launch_in_another_repository() {
    let rig = rig();
    rig.turn(|ctx| super::native_cli_started(ctx, A.into(), "claude".into(), "Claude".into(), 1));
    rig.send(TerminalIntent::EndTerminalSession {
        handle: crate::ports::terminal::TerminalHandle {
            repo: A.into(),
            session: "1".into(),
            generation: "1".into(),
            provider: Some("Claude".into()),
        },
        mount: 1,
    });
    rig.turn(|ctx| {
        super::native_cli_started(ctx, "/code/b".into(), "codex".into(), "Codex".into(), 1)
    });
    rig.finish_work();
    assert_eq!(*rig.terminal.closed.lock().unwrap(), [A]);
    assert_eq!(rig.seen().terminal.as_ref().unwrap().native_cli, None);
}

#[test]
fn failed_launch_can_reconnect_to_the_retained_shell_only_for_its_own_mount() {
    let rig = rig();
    rig.turn(|ctx| super::native_cli_started(ctx, A.into(), "claude".into(), "Claude".into(), 1));
    rig.run(TerminalIntent::ReconnectTerminal {
        path: A.into(),
        mount: 0,
    });
    assert!(rig.seen().terminal.as_ref().unwrap().can_reconnect);
    rig.run(TerminalIntent::ReconnectTerminal {
        path: A.into(),
        mount: 1,
    });
    assert_eq!(rig.seen().terminal.as_ref().unwrap().native_cli, None);
}
