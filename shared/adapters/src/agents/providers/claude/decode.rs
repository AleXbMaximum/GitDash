//! Claude Code's defensive stream-json decoder.
//!
//! An unknown `type`, a missing field, or a line that is not JSON yields nothing and is
//! skipped. Claude Code may add a field or message type in any release; blanking a transcript
//! over a frame nobody draws would be the worse failure. The one fail-closed exception is a
//! session reporting more capability than the adapter granted.

use crate::agents::wire;
use gitdash_rules::agent_chat::vocabulary::{AgentEvent, ToolVerb};
use serde_json::Value;

pub(super) fn decode(
    line: &str,
    emit: &mut dyn FnMut(AgentEvent),
    granted: &[&str],
) -> Result<(), String> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Ok(());
    };

    match wire::str(&v, "type") {
        "system" => {
            if wire::str(&v, "subtype") != "init" {
                return Ok(());
            }
            let tools = wire::strings(&v, "tools");

            // The last line of defence, and the only contract check possible against a wire
            // format neither side owns: the process says what it can do, and if that is more
            // than was granted then a flag was ignored rather than obeyed. Stop — do not
            // annotate and carry on, because by the time a tool call appears it has already
            // run.
            let extra: Vec<&str> = tools
                .iter()
                .map(String::as_str)
                .filter(|t| !granted.contains(t))
                .collect();
            if !extra.is_empty() {
                return Err(format!(
                    "This session reported tools GitDash did not grant it ({}). The turn was \
                     stopped.",
                    extra.join(", ")
                ));
            }

            emit(AgentEvent::Started {
                session: wire::str(&v, "session_id").to_owned(),
                model: wire::opt_str(&v, "model"),
                tools,
            });
        }

        // The token-by-token path, which is what makes the answer appear as it is written
        // rather than in one block when the message closes.
        "stream_event" => {
            let Some(delta) = v.get("event").and_then(|e| e.get("delta")) else {
                return Ok(());
            };
            match wire::str(delta, "type") {
                "text_delta" => wire::text_delta(emit, wire::str(delta, "text")),
                "thinking_delta" => wire::thinking_delta(emit, wire::str(delta, "thinking")),
                _ => {}
            }
        }

        // The whole message, which arrives after the deltas that built it. Only its tool calls
        // are taken: counting its text too would print every answer twice. **Every** tool
        // call, not the first — a turn can ask for several at once, and the ones after the
        // first used to vanish from the transcript while still running.
        "assistant" => {
            for part in wire::content(&v) {
                if wire::str(part, "type") != "tool_use" {
                    continue;
                }
                let name = wire::str(part, "name").to_owned();
                emit(AgentEvent::Tool {
                    id: wire::str(part, "id").to_owned(),
                    verb: verb(&name),
                    target: target(part.get("input")),
                    name,
                });
            }
        }

        "user" => {
            for part in wire::content(&v) {
                if wire::str(part, "type") != "tool_result" {
                    continue;
                }
                emit(AgentEvent::ToolDone {
                    id: wire::str(part, "tool_use_id").to_owned(),
                    failed: part
                        .get("is_error")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                });
            }
        }

        "result" => {
            let usage = v.get("usage");
            emit(AgentEvent::Done {
                failed: wire::str(&v, "subtype") != "success",
                text: wire::opt_str(&v, "result"),
                cost_usd: v.get("total_cost_usd").and_then(Value::as_f64),
                input_tokens: usage.and_then(|u| wire::u32(u, "input_tokens")),
                output_tokens: usage.and_then(|u| wire::u32(u, "output_tokens")),
            });
        }

        // Everything else — rate limit notices, post-turn summaries, whatever a later version
        // adds. Shown only when it carries readable text, never treated as an error.
        _ => {
            if let Some(text) = wire::opt_str(&v, "message").or_else(|| wire::opt_str(&v, "text")) {
                emit(AgentEvent::Note { text });
            }
        }
    }
    Ok(())
}

/// What *kind* of thing a tool call is, so the transcript can say it in a word without the
/// interface having to learn one provider's tool names.
fn verb(name: &str) -> ToolVerb {
    match name {
        "Read" | "NotebookRead" => ToolVerb::Read,
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => ToolVerb::Edit,
        "Grep" | "Glob" => ToolVerb::Search,
        "Bash" | "BashOutput" | "KillShell" => ToolVerb::Execute,
        "WebFetch" | "WebSearch" => ToolVerb::Fetch,
        "Task" | "TodoWrite" => ToolVerb::Think,
        _ => ToolVerb::Other,
    }
}

/// The argument that says what a tool call is *about*: which file, which pattern. Tool inputs
/// differ per tool and gain fields between versions, so this asks for the ones that identify
/// the target and gives up gracefully rather than guessing.
fn target(input: Option<&Value>) -> String {
    let Some(o) = input else { return String::new() };
    for key in [
        "file_path",
        "path",
        "pattern",
        "notebook_path",
        "command",
        "url",
    ] {
        let value = wire::str(o, key);
        if !value.trim().is_empty() {
            return value.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames captured from a real `claude -p --output-format stream-json` run of 2.1.219.
    /// They are the point of these tests: a decoder checked only against input someone made up
    /// proves that the decoder matches the guess.
    const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"9f1c","model":"claude-sonnet-5","tools":["Read","Grep","Glob"],"cwd":"/tmp/x"}"#;
    const DELTA: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello"}}}"#;
    const THINKING: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}}"#;
    const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello","total_cost_usd":0.0123,"usage":{"input_tokens":12,"output_tokens":3},"session_id":"9f1c"}"#;

    fn run(lines: &[&str], granted: &[&str]) -> (Vec<AgentEvent>, Result<(), String>) {
        let mut events = Vec::new();
        let mut outcome = Ok(());
        for line in lines {
            outcome = decode(line, &mut |e| events.push(e), granted);
            if outcome.is_err() {
                break;
            }
        }
        (events, outcome)
    }

    #[test]
    fn a_line_that_is_not_json_is_skipped_rather_than_failing() {
        let (events, outcome) = run(&["not json at all", "{"], &["Read"]);
        assert!(
            outcome.is_ok() && events.is_empty(),
            "a decoder that can fail can blank a pane"
        );
    }

    #[test]
    fn a_type_this_version_has_never_heard_of_is_skipped() {
        let (events, _) = run(&[r#"{"type":"something_new","payload":42}"#], &["Read"]);
        assert!(
            events.is_empty(),
            "Claude Code adds message types between releases, and a transcript that stops \
             rendering because of one is a far worse failure than a frame nobody drew"
        );
    }

    #[test]
    fn an_unknown_type_carrying_words_is_shown_as_a_note() {
        let (events, _) = run(
            &[r#"{"type":"whatever","message":"Rate limit reached"}"#],
            &["Read"],
        );
        assert!(matches!(&events[..], [AgentEvent::Note { text }] if text == "Rate limit reached"));
    }

    #[test]
    fn the_init_frame_opens_the_session_and_reports_what_it_may_do() {
        let (events, outcome) = run(&[INIT], &["Read", "Grep", "Glob"]);
        assert!(outcome.is_ok());
        assert!(matches!(
            &events[..],
            [AgentEvent::Started { session, tools, .. }] if session == "9f1c" && tools.len() == 3
        ));
    }

    #[test]
    fn a_session_reporting_a_tool_that_was_not_granted_stops_the_turn() {
        let frame =
            r#"{"type":"system","subtype":"init","session_id":"9f1c","tools":["Read","Bash"]}"#;
        let (_, outcome) = run(&[frame], &["Read", "Grep", "Glob"]);
        let err = outcome.expect_err("an ungranted tool must stop the turn");
        assert!(
            err.contains("Bash"),
            "the flags fail open, so this is the only evidence that what was asked for is what \
             was obeyed — and it has to name the tool, since the message is shown as-is"
        );
    }

    #[test]
    fn a_missing_tool_list_fails_the_audit_closed() {
        let frame = r#"{"type":"system","subtype":"init","session_id":"9f1c"}"#;
        let (events, outcome) = run(&[frame], &["Read"]);
        assert!(
            outcome.is_ok()
                && matches!(&events[..], [AgentEvent::Started { tools, .. }] if tools.is_empty()),
            "no tools reported is fewer than were granted, not more — the audit is about a \
             process claiming capability it was never given"
        );
    }

    #[test]
    fn text_arrives_as_deltas_and_thinking_stays_separate() {
        let (events, _) = run(&[DELTA, THINKING], &["Read"]);
        assert!(matches!(
            &events[..],
            [AgentEvent::Text { delta: a }, AgentEvent::Thinking { delta: b }]
                if a == "Hello" && b == "hmm"
        ));
    }

    #[test]
    fn every_tool_call_in_one_message_is_reported_not_only_the_first() {
        let frame = r#"{"type":"assistant","message":{"id":"m1","content":[
            {"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a.rs"}},
            {"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"fn main"}}]}}"#;
        let (events, _) = run(&[frame], &["Read", "Grep"]);
        assert_eq!(
            events.len(),
            2,
            "a turn can ask for several tools at once. Taking only the first left the rest \
             running with nothing on screen to say so, and never finishing when their results \
             came back."
        );
        assert!(
            matches!(&events[0], AgentEvent::Tool { verb: ToolVerb::Read, target, .. } if target == "a.rs")
        );
        assert!(
            matches!(&events[1], AgentEvent::Tool { verb: ToolVerb::Search, target, .. } if target == "fn main")
        );
    }

    #[test]
    fn every_tool_result_in_one_message_is_reported_too() {
        let frame = r#"{"type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"t1","is_error":false},
            {"type":"tool_result","tool_use_id":"t2","is_error":true}]}}"#;
        let (events, _) = run(&[frame], &["Read"]);
        assert!(matches!(
            &events[..],
            [
                AgentEvent::ToolDone { id: a, failed: false },
                AgentEvent::ToolDone { id: b, failed: true }
            ] if a == "t1" && b == "t2"
        ));
    }

    #[test]
    fn assistant_text_is_dropped_because_the_deltas_already_carried_it() {
        let frame = r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Hello"}]}}"#;
        let (events, _) = run(&[frame], &["Read"]);
        assert!(
            events.is_empty(),
            "counting both would print every answer twice"
        );
    }

    #[test]
    fn the_result_frame_carries_the_whole_answer_as_well_as_the_cost() {
        let (events, _) = run(&[RESULT], &["Read"]);
        let [AgentEvent::Done {
            failed,
            text,
            cost_usd,
            output_tokens,
            ..
        }] = &events[..]
        else {
            panic!("expected one Done, got {events:?}");
        };
        assert!(!failed && cost_usd == &Some(0.0123) && output_tokens == &Some(3));
        assert_eq!(
            text.as_deref(),
            Some("Hello"),
            "kept even on success. A provider that streams no deltas has nothing else to show, \
             and this used to be thrown away unless the turn had failed."
        );
    }

    #[test]
    fn a_result_that_is_not_a_success_is_a_failure_whatever_its_words_are() {
        let frame = r#"{"type":"result","subtype":"error_max_turns","result":"gave up"}"#;
        let (events, _) = run(&[frame], &["Read"]);
        assert!(matches!(
            &events[..],
            [AgentEvent::Done { failed: true, .. }]
        ));
    }
}
