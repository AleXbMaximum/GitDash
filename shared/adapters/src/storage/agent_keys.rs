//! Owner-only filesystem credential store for direct API providers.

use crate::platform::file;
use gitdash_client::ports::agent_keys::CredentialStore;
use serde_json::{Map, Value};
use std::path::PathBuf;

pub struct AgentKeyFile {
    config_dir: Result<PathBuf, String>,
}

impl AgentKeyFile {
    pub fn new(config_dir: Result<PathBuf, String>) -> Self {
        Self { config_dir }
    }

    fn file(&self) -> Result<PathBuf, String> {
        let dir = self.config_dir.as_ref().map_err(Clone::clone)?;
        file::ensure_dir(dir)?;
        Ok(dir.join("agent-keys.json"))
    }

    fn read(&self) -> Map<String, Value> {
        let Ok(path) = self.file() else {
            return Map::new();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Map::new();
        };
        serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default()
    }

    fn write(&self, keys: &Map<String, Value>) -> Result<(), String> {
        let path = self.file()?;
        let text = serde_json::to_string_pretty(&Value::Object(keys.clone()))
            .map_err(|error| format!("Serialization failed: {error}"))?;
        file::replace_atomically_private(&path, &text)
    }
}

impl CredentialStore for AgentKeyFile {
    fn get(&self, provider: &str) -> Option<String> {
        self.read()
            .get(provider)
            .and_then(Value::as_str)
            .filter(|key| !key.trim().is_empty())
            .map(ToOwned::to_owned)
    }

    fn set(&self, provider: &str, key: &str) -> Result<(), String> {
        let mut keys = self.read();
        let key = key.trim().to_owned();
        if key.is_empty() {
            keys.remove(provider);
        } else {
            keys.insert(provider.to_owned(), Value::String(key));
        }
        self.write(&keys)
    }
}
