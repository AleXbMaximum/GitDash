//! Workspaces: the user's own named parts of the repository list.

pub mod bar;
pub mod dialogs;

use crate::repository::identity;
use gitdash_core::Repo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::BTreeSet;

/// Which repositories belong by description rather than by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct WorkspaceRules {
    /// As `identity::owner` gives them.
    pub owners: Vec<String>,
    /// Folders, relative to a scan folder.
    pub prefixes: Vec<String>,
    pub contains: String,
}

/// The repositories named in `members` and those its rules describe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    /// Repository paths.
    pub members: BTreeSet<String>,
    pub rules: Option<WorkspaceRules>,
}

impl WorkspaceRules {
    pub fn is_empty(&self) -> bool {
        self.owners.is_empty() && self.prefixes.is_empty() && self.contains.trim().is_empty()
    }

    /// Every kind of rule that was filled in has to match. Empty rules match nothing, so that an
    /// untouched editor does not make a workspace of everything.
    pub fn describe(&self, repo: &Repo) -> bool {
        let under = |prefix: &String| {
            let below = repo.rel.strip_prefix(prefix.as_str());
            below.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        let text = self.contains.trim().to_lowercase();
        !self.is_empty()
            && (self.owners.is_empty() || self.owners.contains(&identity::owner(repo)))
            && (self.prefixes.is_empty() || self.prefixes.iter().any(under))
            && (repo.rel.to_lowercase().contains(&text)
                || repo.remote.to_lowercase().contains(&text))
    }

    fn read(raw: &Value) -> Option<Self> {
        let rules = Self {
            owners: texts(&raw["owners"]),
            prefixes: texts(&raw["prefixes"]),
            contains: raw["contains"].as_str().unwrap_or_default().to_string(),
        };
        (!rules.is_empty()).then_some(rules)
    }
}

impl Workspace {
    pub fn holds(&self, repo: &Repo) -> bool {
        self.members.contains(&repo.path) || self.describes(repo)
    }

    pub fn describes(&self, repo: &Repo) -> bool {
        let rules = self.rules.as_ref();
        rules.is_some_and(|rules| rules.describe(repo))
    }

    fn read(raw: &Value) -> Option<Self> {
        let id = raw["id"].as_str().filter(|id| !id.is_empty())?;
        Some(Self {
            id: id.to_string(),
            name: raw["name"].as_str()?.to_string(),
            members: texts(&raw["members"]).into_iter().collect(),
            rules: WorkspaceRules::read(&raw["rules"]),
        })
    }
}

/// The workspaces in the settings file, which a person may have edited. What cannot be used is
/// left out, and so is a second workspace with the same id.
pub fn read(raw: &Value) -> Vec<Workspace> {
    let mut workspaces: Vec<Workspace> = Vec::new();
    for found in raw
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Workspace::read)
    {
        if workspaces.iter().all(|known| known.id != found.id) {
            workspaces.push(found);
        }
    }
    workspaces
}

/// A list in which every item is text, or nothing.
fn texts(raw: &Value) -> Vec<String> {
    let items = raw.as_array().map(Vec::as_slice).unwrap_or_default();
    let texts: Option<Vec<_>> = items
        .iter()
        .map(|item| item.as_str().map(String::from))
        .collect();
    texts.unwrap_or_default()
}
