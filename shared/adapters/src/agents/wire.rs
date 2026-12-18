//! Defensive access to JSON owned by another program, and the deltas read out of it.
//!
//! Every accessor answers with a default rather than an error, and that is what makes the
//! decoders total. A missing field, a field of the wrong type, and a field nobody has added
//! yet are the same thing here — none of them is worth blanking a transcript over.
//!
//! The two emit helpers close the same loop from the other end: a provider that spells its
//! delta differently still reaches the transcript through one rule about what an empty one
//! means.

use gitdash_rules::agent_chat::vocabulary::AgentEvent;
use serde_json::Value;

pub(super) fn str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(super) fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned)
}

pub(super) fn u32(v: &Value, key: &str) -> Option<u32> {
    v.get(key)
        .and_then(Value::as_u64)
        .map(|n| n.min(u32::MAX as u64) as u32)
}

pub(super) fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The content blocks of an Anthropic-shaped message, which is how Claude Code wraps both
/// the assistant's turn and the tool results coming back.
pub(super) fn content(v: &Value) -> &[Value] {
    v.get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// Report a slice of the answer, unless there is nothing in it. An empty delta is a keep-alive
/// or a frame that only carried metadata, and emitting it would punctuate the transcript with
/// nothing.
pub(super) fn text_delta(emit: &mut dyn FnMut(AgentEvent), delta: &str) {
    if !delta.is_empty() {
        emit(AgentEvent::Text {
            delta: delta.to_owned(),
        });
    }
}

/// The same, for the thinking shown beside the answer.
pub(super) fn thinking_delta(emit: &mut dyn FnMut(AgentEvent), delta: &str) {
    if !delta.is_empty() {
        emit(AgentEvent::Thinking {
            delta: delta.to_owned(),
        });
    }
}
