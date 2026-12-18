//! What is kept of each repository's conversation between runs.
//!
//! Two files: the settings hold which provider, which conversation to resume and what it may do
//! (`agentSessions`), and a file of their own holds the newest transcripts (`agent-threads`),
//! because those are large and change with every turn.

use super::transcript::Block;
use super::vocabulary::Tier;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The file the transcripts are kept in.
pub const LOG: &str = "agent-threads";
/// The repositories whose transcripts are kept, newest first.
const LOG_REPOS: usize = 20;
/// The newest blocks kept of each.
const LOG_BLOCKS: usize = 120;
/// The conversations whose settings are kept, newest first.
const SESSION_LIMIT: usize = 200;

/// Conversations that settings files written before providers were added to GitDash belonged to.
const LEGACY_PROVIDER: &str = "claude";

/// One repository's conversation, as the settings keep it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub provider: String,
    /// The conversation to resume.
    pub session: Option<String>,
    pub tier: Tier,
    pub project_settings: bool,
    /// When it was last used, in milliseconds since 1970.
    pub at: i64,
}

/// What `agentSessions` holds, entry by entry. One that cannot be read costs only itself.
pub fn restore(value: Option<&Value>) -> Vec<(String, Saved)> {
    let Some(Value::Object(entries)) = value else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|(path, saved)| Some((path.clone(), restore_one(saved)?)))
        .collect()
}

fn restore_one(saved: &Value) -> Option<Saved> {
    let saved = saved.as_object()?;
    let text = |key: &str| saved.get(key).and_then(Value::as_str).map(str::to_string);
    Some(Saved {
        provider: text("provider").unwrap_or_else(|| LEGACY_PROVIDER.to_string()),
        // `id` is how the conversation handle was once spelled.
        session: text("session").or_else(|| text("id")),
        // Nothing that runs commands comes back from a file: the most it says is "edit".
        tier: if text("tier").as_deref() == Some("edit") {
            Tier::Edit
        } else {
            Tier::Read
        },
        project_settings: saved.get("projectSettings") == Some(&Value::Bool(true)),
        at: saved.get("at").and_then(Value::as_f64).map_or(0, |at| at as i64),
    })
}

/// Whether a conversation says anything a new one would not: one to resume, or a choice made for
/// this repository.
pub fn worth_keeping(saved: &Saved, default_provider: &str, starting_tier: Tier) -> bool {
    saved.session.is_some()
        || saved.provider != default_provider
        || saved.tier != starting_tier
        || saved.project_settings
}

/// `agentSessions` for the conversations worth keeping, the newest first.
pub fn store(mut kept: Vec<(String, Saved)>) -> Value {
    kept.sort_by_key(|entry| std::cmp::Reverse(entry.1.at));
    kept.truncate(SESSION_LIMIT);
    let entries = kept
        .into_iter()
        .map(|(path, saved)| (path, serde_json::to_value(saved).unwrap_or_default()));
    Value::Object(entries.collect::<Map<String, Value>>())
}

/// The transcripts file, read back. A repository whose blocks cannot be read is left out.
pub fn read_log(text: &str) -> HashMap<String, Vec<Block>> {
    let Ok(Value::Object(entries)) = serde_json::from_str::<Value>(text) else {
        return HashMap::new();
    };
    entries
        .into_iter()
        .filter_map(|(path, blocks)| Some((path, serde_json::from_value(blocks).ok()?)))
        .collect()
}

/// The transcripts file: the newest few, each to its newest blocks. `used` is each repository's
/// last use.
pub fn write_log<'a>(transcripts: impl Iterator<Item = (&'a str, i64, &'a [Block])>) -> String {
    let mut worth: Vec<_> = transcripts
        .filter(|(_, _, blocks)| !blocks.is_empty())
        .collect();
    worth.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    worth.truncate(LOG_REPOS);
    let entries = worth.into_iter().map(|(path, _, blocks)| {
        let newest = &blocks[blocks.len().saturating_sub(LOG_BLOCKS)..];
        (
            path.to_string(),
            serde_json::to_value(newest).unwrap_or_default(),
        )
    });
    Value::Object(entries.collect::<Map<String, Value>>()).to_string()
}

/// Said when the transcripts could not be written.
pub fn log_not_kept(error: &str) -> String {
    format!("GitDash couldn't keep the agent conversations. {error}")
}
