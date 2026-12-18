//! Codex CLI's defensive JSONL decoder.
//!
//! Foreign event and item types are optional by design: unknown or malformed frames yield
//! nothing, so a CLI release cannot blank a transcript merely by adding something new.

use crate::agents::wire;
use gitdash_rules::agent_chat::vocabulary::{AgentEvent, ToolVerb};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// What has already been sent on, per streamed item.
///
/// The assistant's message is documented as arriving whole, on `item.completed`; the todo list
/// is documented as being updated as it grows. Rather than encode which is which — a fact this
/// CLI has already changed once — every text-bearing item is treated the same way: remember
/// how much has been emitted and emit only what is new. An item that never updates therefore
/// streams nothing and lands whole, and one that starts updating in a later release begins
/// streaming with no change here.
#[derive(Default)]
pub(super) struct Seen {
    sent: HashMap<String, usize>,
    announced: HashSet<String>,
}

impl Seen {
    fn fresh(&mut self, id: &str, text: &str) -> Option<String> {
        let sent = self.sent.entry(id.to_owned()).or_insert(0);
        // The same length is the ordinary case, not a special one: an item is reported again on
        // completion with exactly the text it already had, and re-sending it would print the
        // answer twice.
        if text.len() == *sent {
            return None;
        }
        // Shorter than last time, or a cut that would land inside a character, means the item
        // was replaced rather than extended. Sending it again whole is the honest answer.
        if text.len() < *sent || !text.is_char_boundary(*sent) {
            *sent = text.len();
            return Some(text.to_owned()).filter(|s| !s.is_empty());
        }
        let fresh = text[*sent..].to_owned();
        *sent = text.len();
        Some(fresh).filter(|s| !s.is_empty())
    }
}

/// Turn one line of stdout into events. Total: an unknown event or item type yields nothing.
pub(super) fn decode(line: &str, emit: &mut dyn FnMut(AgentEvent), seen: &mut Seen) {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return;
    };

    let kind = wire::str(&v, "type");
    match kind {
        "thread.started" => emit(AgentEvent::Started {
            session: wire::str(&v, "thread_id").to_owned(),
            model: None,
            // Codex reports no tool list, and there is none to audit: what it may do was
            // decided by the sandbox it was started in, not by a set it agreed to honour.
            tools: Vec::new(),
        }),

        "turn.completed" => {
            let usage = v.get("usage");
            emit(AgentEvent::Done {
                failed: false,
                text: None,
                cost_usd: None,
                input_tokens: usage.and_then(|u| wire::u32(u, "input_tokens")),
                output_tokens: usage.and_then(|u| wire::u32(u, "output_tokens")),
            });
        }

        "turn.failed" => emit(AgentEvent::Done {
            failed: true,
            text: v.get("error").and_then(|e| wire::opt_str(e, "message")),
            cost_usd: None,
            input_tokens: None,
            output_tokens: None,
        }),

        "error" => {
            if let Some(text) = wire::opt_str(&v, "message") {
                emit(AgentEvent::Note { text });
            }
        }

        "item.started" | "item.updated" | "item.completed" => {
            let Some(item) = v.get("item") else { return };
            let done = kind == "item.completed";
            let id = wire::str(item, "id").to_owned();

            match wire::str(item, "type") {
                // Renamed from `assistant_message` in an earlier release. Both are accepted,
                // because a decoder that knows only the current name turns the next rename into
                // a pane showing tool calls and no answer.
                "agent_message" | "assistant_message" => {
                    if let Some(delta) = seen.fresh(&id, wire::str(item, "text")) {
                        emit(AgentEvent::Text { delta });
                    }
                }

                "reasoning" => {
                    if let Some(delta) = seen.fresh(&id, wire::str(item, "text")) {
                        emit(AgentEvent::Thinking { delta });
                    }
                }

                "command_execution" => tool(
                    emit,
                    seen,
                    done,
                    Call {
                        id: &id,
                        name: "Shell",
                        verb: ToolVerb::Execute,
                        target: wire::str(item, "command"),
                        failed: failed(item),
                    },
                ),

                "file_change" => {
                    let changes = item.get("changes").and_then(Value::as_array);
                    let paths: Vec<&str> = changes
                        .map(|a| a.iter().map(|c| wire::str(c, "path")).collect())
                        .unwrap_or_default();
                    // Only when every change is a removal; a mixed item is an edit, which is
                    // the less alarming of the two words and the one that stays true.
                    let all_gone = changes
                        .filter(|a| !a.is_empty())
                        .is_some_and(|a| a.iter().all(|c| wire::str(c, "kind") == "delete"));
                    let verb = if all_gone {
                        ToolVerb::Delete
                    } else {
                        ToolVerb::Edit
                    };
                    let target = paths.join(", ");
                    tool(
                        emit,
                        seen,
                        done,
                        Call {
                            id: &id,
                            name: "Edit",
                            verb,
                            target: &target,
                            failed: failed(item),
                        },
                    );
                }

                "mcp_tool_call" => {
                    let name = format!("{}/{}", wire::str(item, "server"), wire::str(item, "tool"));
                    tool(
                        emit,
                        seen,
                        done,
                        Call {
                            id: &id,
                            name: &name,
                            verb: ToolVerb::Other,
                            target: "",
                            failed: failed(item),
                        },
                    );
                }

                "web_search" => tool(
                    emit,
                    seen,
                    done,
                    Call {
                        id: &id,
                        name: "Search",
                        verb: ToolVerb::Fetch,
                        target: wire::str(item, "query"),
                        failed: false,
                    },
                ),

                // An item-level warning: something went wrong that did not end the turn.
                "error" if done => {
                    if let Some(text) = wire::opt_str(item, "message") {
                        emit(AgentEvent::Note { text });
                    }
                }

                // `todo_list`, and whatever a later release adds. The transcript has no
                // affordance for a checklist that rewrites itself, and printing each revision
                // as its own line would bury the answer.
                _ => {}
            }
        }

        _ => {}
    }
}

/// One tool call, as the transcript will read it.
///
/// Grouped rather than passed as five more arguments: what the call *is* travels together, and
/// what to do with it — announce it, close it — is the rest of the signature.
struct Call<'a> {
    id: &'a str,
    name: &'a str,
    verb: ToolVerb,
    target: &'a str,
    failed: bool,
}

/// Announce a tool call, and close it if this line is its completion.
///
/// Some item types are reported twice — started, then completed — and some only once. Both read
/// the same way in the transcript because the announcement happens once either way, keyed by
/// the item's own id.
fn tool(emit: &mut dyn FnMut(AgentEvent), seen: &mut Seen, done: bool, call: Call<'_>) {
    if seen.announced.insert(call.id.to_owned()) {
        emit(AgentEvent::Tool {
            id: call.id.to_owned(),
            name: call.name.to_owned(),
            verb: call.verb,
            target: call.target.split_whitespace().collect::<Vec<_>>().join(" "),
        });
    }
    if done {
        emit(AgentEvent::ToolDone {
            id: call.id.to_owned(),
            failed: call.failed,
        });
    }
}

/// Whether a finished item reports having gone wrong. A missing exit code is not a failure —
/// only the item types that run something have one.
fn failed(item: &Value) -> bool {
    wire::str(item, "status") == "failed"
        || item
            .get("exit_code")
            .and_then(Value::as_i64)
            .is_some_and(|c| c != 0)
        || item.get("error").is_some_and(|e| !e.is_null())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lines: &[&str]) -> Vec<AgentEvent> {
        let mut events = Vec::new();
        let mut seen = Seen::default();
        for line in lines {
            decode(line, &mut |e| events.push(e), &mut seen);
        }
        events
    }

    #[test]
    fn a_line_that_is_not_json_is_skipped_rather_than_failing() {
        assert!(run(&["not json", "{", ""]).is_empty());
    }

    #[test]
    fn an_item_type_this_version_has_never_heard_of_is_skipped() {
        let line = r#"{"type":"item.completed","item":{"id":"i1","type":"something_new"}}"#;
        assert!(
            run(&[line]).is_empty(),
            "this CLI has already renamed an item type once; a decoder that treats the next \
             change as an error would blank the pane instead of missing one line"
        );
    }

    #[test]
    fn the_thread_frame_opens_the_session() {
        let line = r#"{"type":"thread.started","thread_id":"t-42"}"#;
        assert!(
            matches!(&run(&[line])[..], [AgentEvent::Started { session, .. }] if session == "t-42")
        );
    }

    #[test]
    fn the_assistants_message_is_taken_under_either_of_its_names() {
        for name in ["agent_message", "assistant_message"] {
            let line = format!(
                r#"{{"type":"item.completed","item":{{"id":"m","type":"{name}","text":"Hi"}}}}"#
            );
            assert!(
                matches!(&run(&[&line])[..], [AgentEvent::Text { delta }] if delta == "Hi"),
                "{name} must decode: the rename already happened once and the old spelling is \
                 still what an older install emits"
            );
        }
    }

    #[test]
    fn text_that_grows_across_updates_is_sent_once_piece_by_piece() {
        let a = r#"{"type":"item.updated","item":{"id":"m","type":"agent_message","text":"Hel"}}"#;
        let b =
            r#"{"type":"item.updated","item":{"id":"m","type":"agent_message","text":"Hello"}}"#;
        let c =
            r#"{"type":"item.completed","item":{"id":"m","type":"agent_message","text":"Hello"}}"#;
        let events = run(&[a, b, c]);
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            text, "Hello",
            "whether this item streams is a property of the release, not of this decoder — \
             sending only what is new means both behaviours read the same"
        );
    }

    #[test]
    fn a_message_replaced_rather_than_extended_is_sent_again_whole() {
        let a = r#"{"type":"item.updated","item":{"id":"m","type":"agent_message","text":"a long first draft"}}"#;
        let b =
            r#"{"type":"item.completed","item":{"id":"m","type":"agent_message","text":"short"}}"#;
        let events = run(&[a, b]);
        assert!(matches!(&events[1], AgentEvent::Text { delta } if delta == "short"));
    }

    #[test]
    fn multibyte_text_is_never_cut_inside_a_character() {
        let a =
            r#"{"type":"item.updated","item":{"id":"m","type":"agent_message","text":"héllo"}}"#;
        let b = r#"{"type":"item.completed","item":{"id":"m","type":"agent_message","text":"héllo world"}}"#;
        let events = run(&[a, b]);
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            text, "héllo world",
            "byte offsets and character boundaries are not the same"
        );
    }

    #[test]
    fn a_command_reported_twice_is_announced_once_and_then_closed() {
        let a = r#"{"type":"item.started","item":{"id":"c1","type":"command_execution","command":"cargo test"}}"#;
        let b = r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","command":"cargo test","exit_code":0,"status":"completed"}}"#;
        let events = run(&[a, b]);
        assert!(matches!(
            &events[..],
            [
                AgentEvent::Tool { verb: ToolVerb::Execute, target, .. },
                AgentEvent::ToolDone { failed: false, .. }
            ] if target == "cargo test"
        ));
    }

    #[test]
    fn a_change_reported_only_once_still_gets_both_halves() {
        let line = r#"{"type":"item.completed","item":{"id":"f1","type":"file_change","status":"completed","changes":[{"path":"a.rs","kind":"update"}]}}"#;
        assert!(
            matches!(
                &run(&[line])[..],
                [
                    AgentEvent::Tool {
                        verb: ToolVerb::Edit,
                        ..
                    },
                    AgentEvent::ToolDone { .. }
                ]
            ),
            "a tool line that never leaves Running reads as an agent that hung"
        );
    }

    #[test]
    fn a_change_that_only_removes_files_says_so() {
        let line = r#"{"type":"item.completed","item":{"id":"f1","type":"file_change","changes":[{"path":"a.rs","kind":"delete"}]}}"#;
        assert!(matches!(
            &run(&[line])[0],
            AgentEvent::Tool {
                verb: ToolVerb::Delete,
                ..
            }
        ));
    }

    #[test]
    fn a_change_that_removes_and_writes_is_an_edit() {
        let line = r#"{"type":"item.completed","item":{"id":"f1","type":"file_change","changes":[{"path":"a.rs","kind":"delete"},{"path":"b.rs","kind":"add"}]}}"#;
        assert!(
            matches!(
                &run(&[line])[0],
                AgentEvent::Tool {
                    verb: ToolVerb::Edit,
                    ..
                }
            ),
            "'Deleted' about a turn that also wrote a file would be the alarming half of a \
             half-truth"
        );
    }

    #[test]
    fn a_non_zero_exit_is_a_failed_tool_line() {
        let line = r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","command":"false","exit_code":1}}"#;
        assert!(matches!(
            &run(&[line])[1],
            AgentEvent::ToolDone { failed: true, .. }
        ));
    }

    #[test]
    fn a_finished_turn_reports_its_tokens_and_no_price() {
        let line = r#"{"type":"turn.completed","usage":{"input_tokens":120,"cached_input_tokens":0,"output_tokens":8}}"#;
        assert!(matches!(
            &run(&[line])[..],
            [AgentEvent::Done {
                failed: false,
                cost_usd: None,
                input_tokens: Some(120),
                output_tokens: Some(8),
                ..
            }]
        ));
    }

    #[test]
    fn a_failed_turn_carries_what_went_wrong() {
        let line = r#"{"type":"turn.failed","error":{"message":"model not found"}}"#;
        assert!(matches!(
            &run(&[line])[..],
            [AgentEvent::Done { failed: true, text: Some(t), .. }] if t == "model not found"
        ));
    }
}
