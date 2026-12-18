//! The settings file's format.
//!
//! One JSON object: `version`, and one key per setting. Keys this version does not know are kept,
//! so opening the file with an older GitDash loses nothing it did not change. Version 0 is the
//! same object without `version`, and may still hold two keys that were renamed before it.

use serde_json::{json, Map, Value};

const VERSION: u64 = 1;
const VERSION_KEY: &str = "version";

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Document(Map<String, Value>);

#[derive(Debug, PartialEq)]
pub(super) enum Opened {
    Current(Document),
    Older(Document),
    Newer(Document),
    Damaged,
}

impl Document {
    pub(super) fn open(text: &str) -> Opened {
        let Ok(Value::Object(mut values)) = serde_json::from_str(text) else {
            return Opened::Damaged;
        };
        match values.remove(VERSION_KEY) {
            None => Opened::Older(Self(rename_old_keys(values))),
            Some(version) => match version.as_u64() {
                Some(VERSION) => Opened::Current(Self(values)),
                Some(version) if version > VERSION => Opened::Newer(Self(values)),
                _ => Opened::Damaged,
            },
        }
    }

    pub(super) fn values(&self) -> &Map<String, Value> {
        &self.0
    }

    /// True when anything is different afterwards.
    pub(super) fn merge(&mut self, values: Map<String, Value>) -> bool {
        let mut changed = false;
        for (key, value) in values {
            if key != VERSION_KEY && self.0.get(&key) != Some(&value) {
                self.0.insert(key, value);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn text(&self) -> String {
        let mut file = Map::new();
        file.insert(VERSION_KEY.to_string(), VERSION.into());
        file.extend(self.0.clone());
        format!("{:#}", Value::Object(file))
    }
}

/// Nothing can remove a key later, so an old one left here would keep overruling the user.
fn rename_old_keys(mut values: Map<String, Value>) -> Map<String, Value> {
    if let Some(root) = take_text(&mut values, "root") {
        values.entry("roots").or_insert_with(|| json!([root]));
    }
    // The one agent of that time was Claude Code.
    if let Some(program) = take_text(&mut values, "agentExe") {
        let programs = values.entry("agentExes").or_insert_with(|| json!({}));
        if let Value::Object(programs) = programs {
            let chosen = programs.get("claude").and_then(Value::as_str);
            if chosen.is_none_or(str::is_empty) {
                programs.insert("claude".to_string(), program.into());
            }
        }
    }
    values
}

fn take_text(values: &mut Map<String, Value>, key: &str) -> Option<String> {
    match values.remove(key)? {
        Value::String(text) if !text.is_empty() => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(text: &str) -> Map<String, Value> {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_file_opens_by_its_version() {
        let values = Document(object(r#"{"roots":["/code"]}"#));
        for (text, opened) in [
            (r#"{"roots":["/code"]}"#, Opened::Older(values.clone())),
            (
                r#"{"version":1,"roots":["/code"]}"#,
                Opened::Current(values.clone()),
            ),
            (r#"{"version":2,"roots":["/code"]}"#, Opened::Newer(values)),
            (r#"{"version":"1"}"#, Opened::Damaged),
            (r#"{"version":0}"#, Opened::Damaged),
            (r#"{"roots":["/co"#, Opened::Damaged),
            ("[]", Opened::Damaged),
            ("", Opened::Damaged),
        ] {
            assert_eq!(Document::open(text), opened, "{text}");
        }
    }

    #[test]
    fn renamed_keys_move_to_their_new_place_once() {
        for (before, after) in [
            (
                r#"{"root":"/code","agentExe":"/bin/claude"}"#,
                r#"{"roots":["/code"],"agentExes":{"claude":"/bin/claude"}}"#,
            ),
            (
                r#"{"root":"/old","roots":["/new"],"agentExe":"/old","agentExes":{"claude":"/new"}}"#,
                r#"{"roots":["/new"],"agentExes":{"claude":"/new"}}"#,
            ),
            (
                r#"{"agentExe":"/bin/claude","agentExes":{"codex":"/bin/codex"}}"#,
                r#"{"agentExes":{"codex":"/bin/codex","claude":"/bin/claude"}}"#,
            ),
        ] {
            assert_eq!(
                Document::open(before),
                Opened::Older(Document(object(after))),
                "{before}"
            );
        }
    }

    #[test]
    fn a_merge_keeps_what_it_does_not_mention() {
        let mut document = Document(object(r#"{"future":{"a":1},"autoPull":false}"#));
        assert!(document.merge(object(r#"{"autoPull":true,"version":9}"#)));
        assert!(!document.merge(object(r#"{"autoPull":true}"#)));
        assert_eq!(
            Document::open(&document.text()),
            Opened::Current(Document(object(r#"{"future":{"a":1},"autoPull":true}"#)))
        );
    }
}
