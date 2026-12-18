//! Defensive decoding for the two streaming chat wire formats.
//!
//! Unknown event names, fields, and malformed chunks are skipped. A reply that closes without
//! a terminal frame is still finished by the caller so the interface cannot spin forever.

use super::http;
use crate::agents::wire;
use gitdash_rules::agent_chat::vocabulary::AgentEvent;
use serde_json::Value;

/// What has been seen so far in one reply.
#[derive(Default)]
pub(super) struct Reply {
    input: Option<u32>,
    output: Option<u32>,
    failed: bool,
    done: bool,
}

impl Reply {
    pub(super) fn finish(&mut self, emit: &mut dyn FnMut(AgentEvent)) {
        if self.done {
            return;
        }
        self.done = true;
        emit(AgentEvent::Done {
            failed: self.failed,
            text: None,
            cost_usd: None,
            input_tokens: self.input,
            output_tokens: self.output,
        });
    }
}

/// Anthropic names its events, and the name is the reliable part — the payload's own `type`
/// agrees with it, but only the name is guaranteed to be there.
pub(super) fn anthropic(event: &http::Event, emit: &mut dyn FnMut(AgentEvent), reply: &mut Reply) {
    let Ok(v) = serde_json::from_str::<Value>(&event.data) else {
        return;
    };
    match event.name.as_str() {
        "message_start" => {
            reply.input = v
                .get("message")
                .and_then(|m| m.get("usage"))
                .and_then(|u| wire::u32(u, "input_tokens"));
        }
        "content_block_delta" => {
            let Some(delta) = v.get("delta") else { return };
            match wire::str(delta, "type") {
                "text_delta" => wire::text_delta(emit, wire::str(delta, "text")),
                "thinking_delta" => wire::thinking_delta(emit, wire::str(delta, "thinking")),
                _ => {}
            }
        }
        "message_delta" => {
            if let Some(usage) = v.get("usage") {
                reply.output = wire::u32(usage, "output_tokens").or(reply.output);
            }
            // A refusal arrives as a stop reason on an otherwise successful response. Saying so
            // is the difference between an empty answer and an explained one.
            if v.get("delta").map(|d| wire::str(d, "stop_reason")) == Some("refusal") {
                emit(AgentEvent::Note {
                    text: "The model declined to answer this.".into(),
                });
                reply.failed = true;
            }
        }
        "message_stop" => reply.finish(emit),
        "error" => {
            let message = v
                .get("error")
                .and_then(|e| wire::opt_str(e, "message"))
                .unwrap_or_else(|| event.data.clone());
            emit(AgentEvent::Note { text: message });
            reply.failed = true;
            reply.finish(emit);
        }
        _ => {}
    }
}

/// OpenAI's shape names nothing and ends with a sentinel that is not JSON.
pub(super) fn openai(event: &http::Event, emit: &mut dyn FnMut(AgentEvent), reply: &mut Reply) {
    if event.data.trim() == "[DONE]" {
        reply.finish(emit);
        return;
    }
    let Ok(v) = serde_json::from_str::<Value>(&event.data) else {
        return;
    };

    // An error inside a stream that opened with 200. OpenRouter does this, and so does anything
    // proxying an upstream failure it only learned about after the headers had gone out.
    if let Some(error) = v.get("error").filter(|e| !e.is_null()) {
        let message = wire::opt_str(error, "message").unwrap_or_else(|| error.to_string());
        emit(AgentEvent::Note { text: message });
        reply.failed = true;
        reply.finish(emit);
        return;
    }

    if let Some(usage) = v.get("usage").filter(|u| !u.is_null()) {
        reply.input = wire::u32(usage, "prompt_tokens").or(reply.input);
        reply.output = wire::u32(usage, "completion_tokens").or(reply.output);
    }

    let Some(delta) = v
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("delta"))
    else {
        return;
    };
    wire::text_delta(emit, wire::str(delta, "content"));
    // Not in OpenAI's own schema. Several compatible servers put a reasoning model's thinking
    // here, and it reads far better beside the answer than folded into it.
    wire::thinking_delta(emit, wire::str(delta, "reasoning_content"));
}

#[cfg(test)]
mod tests {
    use super::super::Dialect;
    use super::*;

    fn events(dialect: Dialect, wire: &[(&str, &str)]) -> Vec<AgentEvent> {
        let mut out = Vec::new();
        let mut reply = Reply::default();
        for (name, data) in wire {
            let event = http::Event {
                name: (*name).to_owned(),
                data: (*data).to_owned(),
            };
            let emit = &mut |e| out.push(e);
            match dialect {
                Dialect::Anthropic => anthropic(&event, emit, &mut reply),
                Dialect::OpenAi => openai(&event, emit, &mut reply),
            }
        }
        out
    }

    fn said(events: &[AgentEvent]) -> String {
        events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta } => Some(delta.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_anthropic_stream_becomes_text_then_one_done() {
        let events = events(
            Dialect::Anthropic,
            &[
                (
                    "message_start",
                    r#"{"message":{"usage":{"input_tokens":9}}}"#,
                ),
                (
                    "content_block_delta",
                    r#"{"delta":{"type":"text_delta","text":"Hel"}}"#,
                ),
                (
                    "content_block_delta",
                    r#"{"delta":{"type":"text_delta","text":"lo"}}"#,
                ),
                (
                    "message_delta",
                    r#"{"delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":2}}"#,
                ),
                ("message_stop", "{}"),
            ],
        );
        assert_eq!(said(&events), "Hello");
        assert!(matches!(
            events.last(),
            Some(AgentEvent::Done {
                failed: false,
                input_tokens: Some(9),
                output_tokens: Some(2),
                ..
            })
        ));
    }

    #[test]
    fn an_anthropic_ping_says_nothing_and_breaks_nothing() {
        assert!(events(Dialect::Anthropic, &[("ping", "{}")]).is_empty());
    }

    #[test]
    fn a_refusal_is_explained_rather_than_arriving_as_an_empty_answer() {
        let events = events(
            Dialect::Anthropic,
            &[
                (
                    "message_delta",
                    r#"{"delta":{"stop_reason":"refusal"},"usage":{}}"#,
                ),
                ("message_stop", "{}"),
            ],
        );
        assert!(matches!(&events[0], AgentEvent::Note { .. }));
        assert!(matches!(
            events.last(),
            Some(AgentEvent::Done { failed: true, .. })
        ));
    }

    #[test]
    fn an_openai_stream_ends_at_the_sentinel_that_is_not_json() {
        let events = events(
            Dialect::OpenAi,
            &[
                ("", r#"{"choices":[{"delta":{"content":"Hi"}}]}"#),
                (
                    "",
                    r#"{"choices":[],"usage":{"prompt_tokens":4,"completion_tokens":1}}"#,
                ),
                ("", "[DONE]"),
            ],
        );
        assert_eq!(said(&events), "Hi");
        assert!(matches!(
            events.last(),
            Some(AgentEvent::Done {
                input_tokens: Some(4),
                output_tokens: Some(1),
                ..
            })
        ));
    }

    #[test]
    fn a_reasoning_field_no_schema_mentions_is_still_kept_apart_from_the_answer() {
        let events = events(
            Dialect::OpenAi,
            &[(
                "",
                r#"{"choices":[{"delta":{"reasoning_content":"hmm","content":"ok"}}]}"#,
            )],
        );
        assert!(matches!(&events[0], AgentEvent::Text { delta } if delta == "ok"));
        assert!(matches!(&events[1], AgentEvent::Thinking { delta } if delta == "hmm"));
    }

    #[test]
    fn an_error_delivered_inside_a_successful_stream_still_ends_the_turn() {
        let events = events(
            Dialect::OpenAi,
            &[("", r#"{"error":{"message":"upstream is down"}}"#)],
        );
        assert!(matches!(&events[0], AgentEvent::Note { text } if text == "upstream is down"));
        assert!(
            matches!(events.last(), Some(AgentEvent::Done { failed: true, .. })),
            "the headers said 200 and the body said no. Without the Done the pane spins forever."
        );
    }

    #[test]
    fn a_chunk_that_is_not_json_is_skipped_rather_than_ending_the_turn() {
        assert!(events(Dialect::OpenAi, &[("", "not json")]).is_empty());
    }

    #[test]
    fn the_turn_ends_once_however_many_times_it_is_told_to() {
        let events = events(Dialect::OpenAi, &[("", "[DONE]"), ("", "[DONE]")]);
        assert_eq!(
            events.len(),
            1,
            "two foot lines for one answer reads as two answers"
        );
    }
}
