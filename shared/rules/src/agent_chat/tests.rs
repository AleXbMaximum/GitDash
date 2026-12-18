use super::occupancy;
use super::pane::{self, AgentConfig, AgentPane, ConfigInput, Fix, Input};
use super::sessions::{self, Saved};
use super::tiers::{restored_tier, starting_tier, switched_tier, tier_help, unknown_provider};
use super::transcript::{self, fold, history, Activity, Block, Shown, Speaker, ToolState};
use super::transcript::{Transcript, TranscriptChange, TurnSoFar, BLOCK_LIMIT};
use super::vocabulary::{
    AgentEvent, CommandPolicy, EndpointAddress, Probe, Problem, ProviderCaps, Tier, ToolVerb,
};
use crate::platform::DesktopPlatform;
use serde_json::json;

fn claude() -> ProviderCaps {
    ProviderCaps {
        id: "claude".into(),
        label: "Claude Code".into(),
        tiers: vec![Tier::Read, Tier::Edit, Tier::Full],
        runs_commands: vec![Tier::Full],
        command_policy: CommandPolicy::DenyMutatingGit,
        project_settings: true,
        needs_exe: true,
        interactive_cli: true,
        needs_key: false,
        endpoint_address: EndpointAddress::None,
        resumable: true,
    }
}

fn codex() -> ProviderCaps {
    ProviderCaps {
        id: "codex".into(),
        label: "Codex".into(),
        runs_commands: vec![Tier::Edit, Tier::Full],
        command_policy: CommandPolicy::RepositorySandbox,
        ..claude()
    }
}

/// One whose *read* tier is the one with the shell. None looks like this today; the answer must
/// not depend on that staying true.
fn odd() -> ProviderCaps {
    ProviderCaps {
        id: "odd".into(),
        runs_commands: vec![Tier::Read],
        ..claude()
    }
}

fn endpoint() -> ProviderCaps {
    ProviderCaps {
        id: "custom:1".into(),
        label: "Local".into(),
        tiers: Vec::new(),
        runs_commands: Vec::new(),
        command_policy: CommandPolicy::None,
        project_settings: false,
        needs_exe: false,
        interactive_cli: false,
        needs_key: true,
        endpoint_address: EndpointAddress::Editable,
        resumable: false,
    }
}

#[test]
fn a_conversation_never_starts_with_a_shell() {
    let cases = [
        ("a shell only at full", claude(), Tier::Edit),
        ("commands from edit up", codex(), Tier::Read),
        ("a shell at read", odd(), Tier::Edit),
        ("no tiers at all", endpoint(), Tier::Read),
    ];
    for (label, caps, tier) in cases {
        assert_eq!(starting_tier(&caps), tier, "{label}");
    }
}

#[test]
fn a_tier_that_runs_commands_is_never_carried_over() {
    let cases = [
        (
            "restored, no shell",
            restored_tier(Some(&claude()), Tier::Edit),
            Tier::Edit,
        ),
        (
            "restored with a shell",
            restored_tier(Some(&codex()), Tier::Edit),
            Tier::Read,
        ),
        (
            "restored, provider unknown",
            restored_tier(None, Tier::Edit),
            Tier::Read,
        ),
        (
            "switched to one where it runs commands",
            switched_tier(&codex(), Tier::Edit),
            Tier::Read,
        ),
        (
            "switched to one where it does not",
            switched_tier(&claude(), Tier::Edit),
            Tier::Edit,
        ),
        (
            "switched to one without it",
            switched_tier(&endpoint(), Tier::Edit),
            Tier::Read,
        ),
        (
            "switched with a shell",
            switched_tier(&claude(), Tier::Full),
            Tier::Edit,
        ),
    ];
    for (label, got, expected) in cases {
        assert_eq!(got, expected, "{label}");
    }
}

#[test]
fn each_tier_says_what_it_allows_for_this_provider() {
    let cases = [
        (claude(), Tier::Edit, "Read and edit files here. No shell, so it cannot reach git"),
        (claude(), Tier::Full, "Run tests, builds, and read git history with mutating git commands refused"),
        (codex(), Tier::Edit, "Read, edit, and run commands inside a repository-only sandbox"),
        (odd(), Tier::Read, "Read files and answer questions using commands with mutating git commands refused; change nothing"),
        (unknown_provider("gone"), Tier::Read, "Read files and answer questions; change nothing"),
    ];
    for (caps, tier, said) in cases {
        assert_eq!(tier_help(&caps, tier), said, "{} {tier:?}", caps.id);
    }
}

fn done(text: Option<&str>, failed: bool) -> AgentEvent {
    AgentEvent::Done {
        failed,
        text: text.map(str::to_string),
        cost_usd: None,
        input_tokens: None,
        output_tokens: None,
    }
}

fn text(delta: &str) -> AgentEvent {
    AgentEvent::Text {
        delta: delta.into(),
    }
}

fn tool(id: &str) -> AgentEvent {
    AgentEvent::Tool {
        id: id.into(),
        name: "Read".into(),
        verb: ToolVerb::Read,
        target: format!("{id}.rs"),
    }
}

fn folded(events: Vec<AgentEvent>) -> (Transcript, TurnSoFar, Option<String>) {
    let mut transcript = Transcript::default();
    let mut turn = TurnSoFar::default();
    let mut session = None;
    for event in events {
        session = fold(&mut transcript, event, &mut turn).or(session);
    }
    (transcript, turn, session)
}

fn kinds(transcript: &Transcript) -> Vec<String> {
    let shown = transcript.blocks().iter().map(Shown::of);
    shown
        .map(|shown| match shown {
            Shown::Agent { text } => format!("agent:{text}"),
            Shown::Thinking { text } => format!("thinking:{text}"),
            Shown::Tool { target, state, .. } => format!("tool:{target}:{state:?}"),
            Shown::Error { text } => format!("error:{text}"),
            Shown::Note { text } => format!("note:{text}"),
            Shown::Foot { text } => format!("foot:{text}"),
            Shown::You { text } => format!("you:{text}"),
        })
        .collect()
}

#[test]
fn events_become_the_transcript() {
    let started = || AgentEvent::Started {
        session: "s1".into(),
        model: None,
        tools: Vec::new(),
    };
    let cases: Vec<(&str, Vec<AgentEvent>, Vec<&str>)> = vec![
        (
            "an answer in pieces",
            vec![
                started(),
                text("Hel"),
                text("lo"),
                done(Some("Hello"), false),
            ],
            vec!["agent:Hello", "foot:Done"],
        ),
        (
            "an answer all at once",
            vec![started(), done(Some("All at once"), false)],
            vec!["agent:All at once", "foot:Done"],
        ),
        (
            "a failure with no reason",
            vec![done(None, true)],
            vec!["error:The agent stopped without saying why.", "foot:Done"],
        ),
        (
            "a failure with one",
            vec![done(Some("rate limited"), true)],
            vec!["error:rate limited", "foot:Done"],
        ),
        (
            "reasoning kept apart",
            vec![
                AgentEvent::Thinking {
                    delta: "let me see".into(),
                },
                text("Yes"),
                done(None, false),
            ],
            vec!["thinking:let me see", "agent:Yes", "foot:Done"],
        ),
        (
            "the tool that finished, not the latest",
            vec![
                tool("a"),
                tool("b"),
                AgentEvent::ToolDone {
                    id: "a".into(),
                    failed: false,
                },
            ],
            vec!["tool:a.rs:Done", "tool:b.rs:Running"],
        ),
        (
            "what it cost",
            vec![AgentEvent::Done {
                failed: false,
                text: None,
                cost_usd: Some(0.0125),
                input_tokens: Some(1200),
                output_tokens: Some(34),
            }],
            vec!["foot:Done · $0.013 · 1,234 tokens"],
        ),
        (
            "tokens from one side only",
            vec![AgentEvent::Done {
                failed: false,
                text: None,
                cost_usd: None,
                input_tokens: None,
                output_tokens: Some(7),
            }],
            vec!["foot:Done · 7 tokens"],
        ),
    ];
    for (label, events, expected) in cases {
        let (transcript, _, _) = folded(events);
        assert_eq!(kinds(&transcript), expected, "{label}");
    }
    let (_, turn, session) = folded(vec![started()]);
    assert_eq!(session.as_deref(), Some("s1"), "the handle that resumes it");
    assert!(turn.heard, "a turn that said anything was heard");
}

#[test]
fn history_is_what_was_said_without_the_prompt_being_sent() {
    let blocks = vec![
        Block::You { text: "one".into() },
        Block::Agent {
            text: "first".into(),
        },
        Block::Note { text: "x".into() },
        Block::You { text: "two".into() },
    ];
    assert_eq!(
        history(&blocks),
        vec![
            (Speaker::User, "one".to_string()),
            (Speaker::Assistant, "first".to_string())
        ]
    );
}

#[test]
fn the_list_shows_an_agent_at_work_or_one_that_failed() {
    let foot = || Block::Foot {
        cost_usd: None,
        tokens: None,
    };
    let error = || Block::Error {
        text: "boom".into(),
    };
    let cases = [
        (
            "failed, read past the cost line",
            false,
            vec![error(), foot()],
            Some(Activity::Failed),
        ),
        (
            "stopped by the user",
            false,
            vec![
                foot(),
                Block::Note {
                    text: "Stopped.".into(),
                },
            ],
            None,
        ),
        (
            "idle",
            false,
            vec![
                Block::Agent {
                    text: "fine".into(),
                },
                foot(),
            ],
            None,
        ),
        (
            "running outranks the last error",
            true,
            vec![error()],
            Some(Activity::Running),
        ),
        ("nothing said yet", false, Vec::new(), None),
    ];
    for (label, streaming, blocks, expected) in cases {
        assert_eq!(Activity::of(streaming, &blocks), expected, "{label}");
    }
}

/// What an interface holds after applying every change, the way it has to.
fn apply(held: &mut Vec<Shown>, change: TranscriptChange) -> usize {
    let size = serde_json::to_string(&change).unwrap().len();
    match change {
        TranscriptChange::Whole { blocks, .. } => *held = blocks,
        TranscriptChange::Grew {
            skip,
            keep,
            extend,
            added,
            ..
        } => {
            held.drain(..skip as usize);
            held.truncate(keep as usize);
            if !extend.is_empty() {
                match held.last_mut() {
                    Some(Shown::Agent { text } | Shown::Thinking { text }) => {
                        text.push_str(&extend)
                    }
                    other => panic!("{other:?} cannot grow"),
                }
            }
            held.extend(added);
        }
    }
    size
}

#[test]
fn an_interface_that_applies_each_change_holds_the_transcript() {
    let mut transcript = Transcript::default();
    let mut turn = TurnSoFar::default();
    let mut held = Vec::new();
    let mut told = None;
    type Step = Box<dyn Fn(&mut Transcript, &mut TurnSoFar)>;
    let steps: Vec<Step> = vec![
        Box::new(|t, _| t.push(Block::You { text: "go".into() })),
        Box::new(|t, s| drop(fold(t, text("Hel"), s))),
        Box::new(|t, s| drop(fold(t, text("lo"), s))),
        Box::new(|t, s| drop(fold(t, tool("a"), s))),
        Box::new(|t, s| drop(fold(t, tool("b"), s))),
        Box::new(|t, s| {
            drop(fold(
                t,
                AgentEvent::ToolDone {
                    id: "a".into(),
                    failed: true,
                },
                s,
            ))
        }),
        Box::new(|t, s| drop(fold(t, text(" again"), s))),
        Box::new(|_, _| {}),
        Box::new(|t, _| t.clear()),
        Box::new(|t, _| {
            t.push(Block::You {
                text: "anew".into(),
            })
        }),
    ];
    for (at, step) in steps.iter().enumerate() {
        step(&mut transcript, &mut turn);
        let (change, now) = transcript::tell(told.as_ref(), "/r", &mut transcript);
        if let Some(change) = change {
            apply(&mut held, change);
        }
        told = Some(now);
        let whole: Vec<Shown> = transcript.blocks().iter().map(Shown::of).collect();
        assert_eq!(held, whole, "after step {at}");
    }
    let (change, _) = transcript::tell(told.as_ref(), "/other", &mut transcript);
    assert!(
        matches!(change, Some(TranscriptChange::Whole { .. })),
        "another repository"
    );
}

#[test]
fn a_long_answer_sends_each_piece_once() {
    let mut transcript = Transcript::default();
    let mut turn = TurnSoFar::default();
    let (_, mut told) = transcript::tell(None, "/r", &mut transcript);
    let mut held = Vec::new();
    let piece = "word ";
    let mut largest = 0;
    for _ in 0..5000 {
        fold(&mut transcript, text(piece), &mut turn);
        let (change, now) = transcript::tell(Some(&told), "/r", &mut transcript);
        largest = largest.max(apply(&mut held, change.expect("each piece is news")));
        told = now;
    }
    assert!(
        largest < 120,
        "a change of {largest} bytes for a piece of {}: the answer so far was sent again",
        piece.len()
    );
    assert_eq!(
        held,
        vec![Shown::Agent {
            text: piece.repeat(5000)
        }]
    );
}

#[test]
fn the_oldest_blocks_go_once_a_conversation_is_long() {
    let mut transcript = Transcript::default();
    let (_, mut told) = transcript::tell(None, "/r", &mut transcript);
    let mut held = Vec::new();
    for at in 0..BLOCK_LIMIT + 3 {
        transcript.push(Block::Note {
            text: at.to_string(),
        });
        let (change, now) = transcript::tell(Some(&told), "/r", &mut transcript);
        let change = change.unwrap();
        assert!(
            matches!(change, TranscriptChange::Grew { .. }),
            "never the whole of it again"
        );
        apply(&mut held, change);
        told = now;
    }
    assert_eq!(held.len(), BLOCK_LIMIT);
    assert_eq!(held[0], Shown::Note { text: "3".into() });
}

#[test]
fn saved_conversations_come_back_and_go_out_as_they_did() {
    let saved = json!({
        "/a": {"provider": "codex", "session": "s1", "tier": "edit", "projectSettings": true, "at": 5},
        "/legacy": {"id": "old", "tier": "full"},
        "/broken": "not an object",
    });
    let mut restored = sessions::restore(Some(&saved));
    restored.sort_by(|a, b| a.0.cmp(&b.0));
    let expected = vec![
        (
            "/a".to_string(),
            Saved {
                provider: "codex".into(),
                session: Some("s1".into()),
                tier: Tier::Edit,
                project_settings: true,
                at: 5,
            },
        ),
        (
            "/legacy".to_string(),
            Saved {
                provider: "claude".into(),
                session: Some("old".into()),
                tier: Tier::Read,
                project_settings: false,
                at: 0,
            },
        ),
    ];
    assert_eq!(restored, expected);

    let plain = |at| Saved {
        provider: "claude".into(),
        session: None,
        tier: Tier::Edit,
        project_settings: false,
        at,
    };
    let worth = [
        ("nothing to say", plain(1), false),
        (
            "a session",
            Saved {
                session: Some("s".into()),
                ..plain(1)
            },
            true,
        ),
        (
            "another provider",
            Saved {
                provider: "codex".into(),
                ..plain(1)
            },
            true,
        ),
        (
            "another tier",
            Saved {
                tier: Tier::Read,
                ..plain(1)
            },
            true,
        ),
        (
            "project settings",
            Saved {
                project_settings: true,
                ..plain(1)
            },
            true,
        ),
    ];
    for (label, saved, keep) in worth {
        assert_eq!(
            sessions::worth_keeping(&saved, "claude", Tier::Edit),
            keep,
            "{label}"
        );
    }

    let many = (0..205).map(|at| (format!("/r{at}"), plain(at))).collect();
    let stored = sessions::store(many);
    let stored = stored.as_object().unwrap();
    assert_eq!(stored.len(), 200);
    assert!(
        stored.contains_key("/r204") && !stored.contains_key("/r4"),
        "the newest are kept"
    );
    assert_eq!(stored["/r9"]["projectSettings"], json!(false));
}

#[test]
fn the_transcripts_file_keeps_the_newest_of_each() {
    let blocks: Vec<Block> = (0..130)
        .map(|at| Block::Note {
            text: at.to_string(),
        })
        .collect();
    let empty: Vec<Block> = Vec::new();
    let mut all: Vec<(String, i64, &[Block])> = (0..22)
        .map(|at| (format!("/r{at}"), at as i64, blocks.as_slice()))
        .collect();
    all.push(("/empty".into(), 99, empty.as_slice()));
    let text = sessions::write_log(
        all.iter()
            .map(|(path, at, blocks)| (path.as_str(), *at, *blocks)),
    );
    let read = sessions::read_log(&text);
    assert_eq!(read.len(), 20);
    assert!(!read.contains_key("/r0") && !read.contains_key("/empty"));
    assert_eq!(read["/r21"].len(), 120);
    assert_eq!(read["/r21"][0], Block::Note { text: "10".into() });
    let typescript = r#"{"/r":[{"kind":"tool","id":"a","name":"Read","verb":"read","target":"x","state":"done"},{"kind":"foot","costUsd":null,"tokens":3}]}"#;
    assert_eq!(
        sessions::read_log(typescript)["/r"].len(),
        2,
        "what the TypeScript pane kept"
    );
}

fn probe(problem: Option<Problem>) -> Probe {
    Probe {
        caps: claude(),
        origin: "/bin/claude".into(),
        version: "2.1".into(),
        detail: "signed in".into(),
        problem,
    }
}

fn pane_for(caps: &ProviderCaps, probe: Option<&Probe>, platform: DesktopPlatform) -> AgentPane {
    let providers = [claude(), codex(), endpoint()];
    AgentPane::of(&Input {
        path: "/code/app",
        rel: "app",
        providers: &providers,
        caps,
        probe,
        tier: Tier::Edit,
        project_settings: false,
        streaming: false,
        has_blocks: false,
        platform,
    })
}

#[test]
fn the_pane_draws_what_the_provider_offers() {
    let pane = pane_for(&claude(), Some(&probe(None)), DesktopPlatform::Macos);
    assert_eq!(pane.tiers.as_ref().map(|bar| bar.choices.len()), Some(3));
    assert_eq!(pane.version.as_ref().map(|v| v.text.as_str()), Some("2.1"));
    assert_eq!(pane.composer.send_title, "Send (⌘⏎)");
    assert_eq!(pane.composer.placeholder, "Ask Claude Code about app…");
    assert!(!pane.new_conversation.enabled, "nothing to forget yet");
    assert_eq!(
        pane.picker.items.iter().filter(|item| item.checked).count(),
        1
    );

    let pane = pane_for(&endpoint(), None, DesktopPlatform::Windows);
    assert!(pane.tiers.is_none() && pane.project_settings.is_none());
    assert_eq!(pane.picker.configure.as_deref(), Some("Configure Local…"));
    assert_eq!(pane.composer.send_title, "Send (Ctrl+⏎)");

    let cases = [
        (
            Problem::Missing {
                message: "m".into(),
            },
            "Claude Code isn't installed",
            Some("Choose the executable…"),
        ),
        (
            Problem::SignedOut {
                message: "m".into(),
                command: "claude login".into(),
            },
            "Claude Code isn't signed in",
            Some("Copy `claude login`"),
        ),
        (
            Problem::Unconfigured {
                message: "m".into(),
            },
            "Claude Code isn't set up yet",
            Some("Configure…"),
        ),
        (
            Problem::Broken {
                message: "m".into(),
            },
            "Claude Code isn't answering",
            None,
        ),
    ];
    for (problem, title, fix) in cases {
        let probe = probe(Some(problem));
        let pane = pane_for(&claude(), Some(&probe), DesktopPlatform::Macos);
        let shown = pane.problem.unwrap();
        assert_eq!(shown.title, title);
        let label = shown.fix.map(|fix| match fix {
            Fix::ChooseExecutable { label } | Fix::Configure { label } => label,
            Fix::CopyCommand { label, .. } => label,
        });
        assert_eq!(label.as_deref(), fix, "{title}");
        assert!(
            pane.version.is_none(),
            "{title}: no version beside a problem"
        );
    }
}

#[test]
fn a_shell_is_granted_only_through_its_confirmation() {
    assert!(pane::command_grant(&claude(), "app", Tier::Edit).is_none());
    let asked = pane::command_grant(&codex(), "app", Tier::Edit).unwrap();
    assert_eq!(asked.title, "Let Codex run commands in app?");
    assert!(asked.actions[0].danger && asked.message.contains("sandbox"));
}

#[test]
fn an_endpoint_shows_only_the_fields_worth_changing() {
    let probe = probe(None);
    let config = |caps: &ProviderCaps, has_key| {
        AgentConfig::of(&ConfigInput {
            caps,
            probe: Some(&probe),
            base_url: "http://x",
            model: "m",
            has_key,
            models: &[],
            listing: false,
            listed: None,
        })
    };
    let fixed = ProviderCaps {
        endpoint_address: EndpointAddress::Fixed,
        ..endpoint()
    };
    assert_eq!(
        config(&fixed, true).address,
        pane::Address::Fixed {
            origin: "/bin/claude".into()
        }
    );
    let editable = config(&endpoint(), false);
    assert!(
        matches!(editable.address, pane::Address::Editable { ref value, .. } if value == "http://x")
    );
    assert_eq!(editable.key_placeholder, "Not set");
    assert_eq!(
        config(&endpoint(), true).key_placeholder,
        "Saved — type to replace"
    );
    assert_eq!(editable.list_label, "List models");
}

#[test]
fn a_tool_line_says_what_happened_in_a_word() {
    let block = Block::Tool {
        id: "a".into(),
        name: "rm".into(),
        verb: ToolVerb::Delete,
        target: "x".into(),
        state: ToolState::Failed,
    };
    assert_eq!(
        Shown::of(&block),
        Shown::Tool {
            verb: "Deleted".into(),
            name: "rm".into(),
            target: "x".into(),
            state: ToolState::Failed,
            state_word: "Failed".into()
        }
    );
}

#[test]
fn a_refused_agent_is_told_who_holds_the_repository() {
    // Each: the sentence, and the words the user has always been shown.
    for (said, expected) in [
        (
            occupancy::turn_refused("Codex"),
            "An agent session is already running in this repository (Codex).",
        ),
        (
            occupancy::native_cli_refused("Codex"),
            "An Agent-pane turn is already running in this repository (Codex). Stop it before \
             opening a native CLI.",
        ),
    ] {
        assert_eq!(said, expected);
    }
}
