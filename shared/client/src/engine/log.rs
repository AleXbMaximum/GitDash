//! The recent engine calls, as the Git output pane shows them.

use super::redact::{self, Redactor};
use crate::api::git_log::EngineLogEntry;
use crate::api::patch::Change;
use gitdash_rules::git_log::{self, Call};
use gitdash_rules::time::LocalTime;
use std::collections::VecDeque;

/// A traced scan writes hundreds of lines, so an unbounded log would grow for as long as the app
/// is open.
const LIMIT: usize = 300;

#[derive(Default)]
pub(crate) struct EngineLog {
    entries: VecDeque<EngineLogEntry>,
    added: Vec<EngineLogEntry>,
    restarted: bool,
    tracing: bool,
    tracing_changed: bool,
}

/// One finished call. `arguments` and `text` still hold secrets; the log entry does not.
pub(crate) struct Finished<'a> {
    pub(crate) arguments: &'a [String],
    pub(crate) redactor: &'a Redactor,
    pub(crate) started_at: i64,
    /// `started_at` on the user's clock, and its second.
    pub(crate) local: (LocalTime, u8),
    pub(crate) millis: u32,
    pub(crate) ok: bool,
    pub(crate) git: &'a [String],
    pub(crate) notes: &'a str,
    /// What [`describe`] said about the answer.
    pub(crate) answer: String,
}

impl EngineLog {
    pub(crate) fn tracing(&self) -> bool {
        self.tracing
    }

    pub(crate) fn set_tracing(&mut self, on: bool) {
        self.tracing = on;
        self.tracing_changed = true;
    }

    pub(crate) fn add(&mut self, call: Finished<'_>) {
        let arguments = redact::arguments(call.arguments);
        let git: Vec<String> = call
            .git
            .iter()
            .map(|line| call.redactor.text(line))
            .collect();
        let notes = call.redactor.text(call.notes);
        let row = git_log::row(&Call {
            arguments: &arguments,
            at: call.local.0,
            second: call.local.1,
            millis: call.millis,
            git: &git,
            notes: &notes,
            out: &call.answer,
        });
        let entry = EngineLogEntry {
            at: call.started_at,
            arguments,
            millis: call.millis,
            ok: call.ok,
            git,
            notes,
            out: call.answer,
            row,
        };
        self.entries.push_back(entry.clone());
        if self.entries.len() > LIMIT {
            self.entries.pop_front();
        }
        self.added.push(entry);
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.added.clear();
        self.restarted = true;
    }

    pub(crate) fn touch_all(&mut self) {
        self.added = self.entries.iter().cloned().collect();
        self.restarted = true;
        self.tracing_changed = true;
    }

    pub(crate) fn take_tracing_change(&mut self) -> Option<Change> {
        std::mem::take(&mut self.tracing_changed).then_some(Change::GitTracing { on: self.tracing })
    }

    pub(crate) fn take_change(&mut self) -> Option<Change> {
        let restarted = std::mem::take(&mut self.restarted);
        let added = std::mem::take(&mut self.added);
        (restarted || !added.is_empty()).then_some(Change::EngineLog {
            restarted,
            added,
            limit: LIMIT as u32,
        })
    }
}

/// Say what kind of answer came back without keeping it: output can hold clone addresses,
/// confirmation tokens, and anything at all from `--exec`.
pub(super) fn describe(stdout: &str) -> String {
    let answer = stdout.trim();
    if answer.is_empty() {
        return String::new();
    }
    let plural = |count: usize| if count == 1 { "" } else { "s" };
    match serde_json::from_str::<serde_json::Value>(answer) {
        Ok(serde_json::Value::Array(items)) => {
            let count = items.len();
            return format!(
                "stdout: JSON array with {count} item{} (content not retained)",
                plural(count)
            );
        }
        Ok(serde_json::Value::Object(_)) => {
            return "stdout: JSON object (content not retained)".to_string()
        }
        Ok(_) => return "stdout: JSON value (content not retained)".to_string(),
        Err(_) => {}
    }
    let mut lines = answer.split('\n').filter(|line| !line.trim().is_empty());
    let count = lines.clone().count();
    if lines.all(|line| serde_json::from_str::<serde::de::IgnoredAny>(line).is_ok()) {
        return format!(
            "stdout: {count} JSON line{} (content not retained)",
            plural(count)
        );
    }
    format!(
        "stdout: {} characters (content not retained)",
        stdout.encode_utf16().count()
    )
}
