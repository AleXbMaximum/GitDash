//! Conversations with an agent about one repository: which provider answers, what it may do
//! there, and the transcript each turn adds to.
//!
//! What a tier allows is decided in `gitdash_rules::agent_chat::tiers`; this keeps the choices
//! and makes sure none that brings a shell is reached without its confirmation. The last word on
//! what a process may do stays in the adapter, beside each provider's flags.

pub(crate) mod native_cli;
pub(crate) mod occupancy;
mod providers;
mod sessions;
#[cfg(test)]
mod tests;
mod turns;

pub(crate) use providers::{
    add_endpoint, close_config, configure, list_models, probe, save_config, set_exe, start,
};
pub(crate) use turns::{send, stop};

use crate::api::agent_chat::AgentView;
use crate::api::patch::Change;
use crate::api::window::DialogKind;
use crate::dialogs::{self, Dialog};
use crate::ports::agent_provider::{ProviderConfig, TurnControl};
use crate::store::{Ctx, State};
use gitdash_core::Repo;
use gitdash_rules::agent_chat::pane::{self, AgentConfig, AgentMark, AgentPane, ConfigInput};
use gitdash_rules::agent_chat::tiers::{self, starting_tier, switched_tier};
use gitdash_rules::agent_chat::transcript::{self, Activity, Told, Transcript, TurnSoFar};
use gitdash_rules::agent_chat::vocabulary::{Probe, ProviderCaps, Tier};
use gitdash_rules::platform::DesktopPlatform;
use occupancy::Occupancy;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const DEFAULT_PROVIDER: &str = "claude";

#[derive(Default)]
pub(crate) struct AgentChat {
    pub(crate) occupancy: Occupancy,
    /// Every provider there is, once the catalog has answered.
    providers: Option<Vec<ProviderCaps>>,
    probes: HashMap<String, Probe>,
    /// The providers with a key stored. The client never holds the key itself.
    keyed: HashSet<String>,
    exes: BTreeMap<String, String>,
    default_provider: String,
    endpoints: BTreeMap<String, Endpoint>,
    custom: Vec<CustomEndpoint>,
    threads: HashMap<String, Thread>,
    /// Restored conversations whose tier has not been checked against their provider yet.
    unvetted: HashSet<String>,
    configuring: Option<Configuring>,
    /// A native CLI launch is under way. Another is not started meanwhile.
    launching: bool,
    /// What the list shows of each repository an agent is busy in or failed in.
    activity: HashMap<String, Activity>,
    changed: bool,
    told: Telling,
    log_version: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Endpoint {
    base_url: String,
    model: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CustomEndpoint {
    id: String,
    label: String,
}

struct Thread {
    provider: String,
    transcript: Transcript,
    streaming: bool,
    session: Option<String>,
    tier: Tier,
    project_settings: bool,
    /// When it was last used, in milliseconds since 1970.
    at: i64,
    /// The turn running, to be stopped through.
    control: Option<Arc<TurnControl>>,
    /// The user pressed Stop during this turn: what follows is not a failure, and nothing is
    /// tried again.
    stopping: bool,
    so_far: TurnSoFar,
}

struct Configuring {
    provider: String,
    models: Vec<String>,
    listing: bool,
    listed: Option<String>,
}

/// What the interface has.
#[derive(Default)]
struct Telling {
    view: Option<AgentView>,
    marks: HashMap<String, AgentMark>,
    transcript: Option<Told>,
}

impl AgentChat {
    fn caps(&self, provider: &str) -> ProviderCaps {
        self.known(provider)
            .cloned()
            .unwrap_or_else(|| tiers::unknown_provider(provider))
    }

    /// Nothing until the catalog has answered, or for a provider it does not have.
    fn known(&self, provider: &str) -> Option<&ProviderCaps> {
        let providers = self.providers.as_ref()?;
        providers.iter().find(|caps| caps.id == provider)
    }

    fn config(&self, provider: &str) -> ProviderConfig {
        let endpoint = self.endpoints.get(provider);
        let filled = |text: &str| (!text.is_empty()).then(|| text.to_string());
        ProviderConfig {
            exe: self.exes.get(provider).cloned(),
            base_url: endpoint.and_then(|endpoint| filled(&endpoint.base_url)),
            model: endpoint.and_then(|endpoint| filled(&endpoint.model)),
        }
    }

    fn starting_tier(&self, provider: &str) -> Tier {
        starting_tier(&self.caps(provider))
    }

    /// The conversation in a repository, begun with the default provider if there is none yet.
    fn thread(&mut self, path: &str, now: i64) -> &mut Thread {
        if !self.threads.contains_key(path) {
            self.unvetted.remove(path);
            let provider = self.default_provider.clone();
            let tier = self.starting_tier(&provider);
            self.threads
                .insert(path.to_string(), Thread::new(provider, tier, now));
        }
        self.changed = true;
        self.threads.get_mut(path).expect("it was just made")
    }

    /// Hold restored tiers that bring a shell to where a conversation starts, for every provider
    /// the catalog now knows.
    fn vet_restored(&mut self) {
        let unvetted: Vec<String> = self.unvetted.iter().cloned().collect();
        for path in unvetted {
            let Some(provider) = self
                .threads
                .get(&path)
                .map(|thread| thread.provider.clone())
            else {
                self.unvetted.remove(&path);
                continue;
            };
            if self.known(&provider).is_some() {
                self.vet(&path);
            }
        }
    }

    fn vet(&mut self, path: &str) {
        if !self.unvetted.remove(path) {
            return;
        }
        let Some(provider) = self.threads.get(path).map(|thread| thread.provider.clone()) else {
            return;
        };
        let caps = self.known(&provider).cloned();
        if let Some(thread) = self.threads.get_mut(path) {
            thread.tier = tiers::restored_tier(caps.as_ref(), thread.tier);
            self.changed = true;
        }
    }

    /// The list's mark for one repository, after its conversation changed.
    fn note_activity(&mut self, path: &str) {
        let thread = self.threads.get(path);
        let now =
            thread.and_then(|thread| Activity::of(thread.streaming, thread.transcript.blocks()));
        match now {
            Some(activity) => self.activity.insert(path.to_string(), activity),
            None => self.activity.remove(path),
        };
    }

    pub(crate) fn touch_all(&mut self) {
        self.told = Telling::default();
        self.changed = true;
    }

    /// What changed for an interface, with `open` the repository Details shows.
    pub(crate) fn take_changes(
        &mut self,
        open: Option<&Repo>,
        platform: DesktopPlatform,
    ) -> Vec<Change> {
        let mut changes = Vec::new();
        if let Some(marks) = self.tell_marks() {
            changes.push(marks);
        }
        if std::mem::take(&mut self.changed) || open.is_some() {
            let view = self.view(open, platform);
            if self.told.view.as_ref() != Some(&view) {
                self.told.view = Some(view.clone());
                changes.push(Change::Agent { view });
            }
        }
        if let Some(repo) = open {
            changes.extend(self.tell_transcript(&repo.path));
        }
        changes
    }

    fn tell_marks(&mut self) -> Option<Change> {
        let told = &mut self.told.marks;
        let mut removed: Vec<String> = told
            .keys()
            .filter(|path| !self.activity.contains_key(*path))
            .cloned()
            .collect();
        removed.sort();
        for path in &removed {
            told.remove(path);
        }
        let mut changed = Vec::new();
        for (path, activity) in &self.activity {
            let mark = AgentMark::of(path, *activity);
            if told.get(path) != Some(&mark) {
                told.insert(path.clone(), mark.clone());
                changed.push(mark);
            }
        }
        changed.sort_by(|a, b| a.path.cmp(&b.path));
        (!changed.is_empty() || !removed.is_empty())
            .then_some(Change::AgentMarks { changed, removed })
    }

    fn tell_transcript(&mut self, path: &str) -> Option<Change> {
        let told = self.told.transcript.take();
        let mut empty = Transcript::default();
        let transcript = match self.threads.get_mut(path) {
            Some(thread) => &mut thread.transcript,
            None => &mut empty,
        };
        let (change, now) = transcript::tell(told.as_ref(), path, transcript);
        self.told.transcript = Some(now);
        change.map(|change| Change::Transcript { change })
    }

    fn view(&self, open: Option<&Repo>, platform: DesktopPlatform) -> AgentView {
        let providers = self.providers.as_deref().unwrap_or_default();
        let chat_with = providers
            .iter()
            .filter(|caps| caps.interactive_cli)
            .map(|caps| crate::api::agent_chat::ChatWith {
                provider: caps.id.clone(),
                label: caps.label.clone(),
                title: gitdash_rules::agent_chat::native_cli::menu_title(&caps.label),
            })
            .collect();
        let pane = open.map(|repo| {
            let thread = self.threads.get(&repo.path);
            let provider = thread.map_or(self.default_provider.as_str(), |thread| &thread.provider);
            let caps = self.caps(provider);
            AgentPane::of(&pane::Input {
                path: &repo.path,
                rel: &repo.rel,
                providers,
                caps: &caps,
                probe: self.probes.get(provider),
                tier: thread.map_or_else(|| self.starting_tier(provider), |thread| thread.tier),
                project_settings: thread.is_some_and(|thread| thread.project_settings),
                streaming: thread.is_some_and(|thread| thread.streaming),
                has_blocks: thread.is_some_and(|thread| !thread.transcript.is_empty()),
                platform,
            })
        });
        let config = self.configuring.as_ref().map(|configuring| {
            let caps = self.caps(&configuring.provider);
            let endpoint = self.endpoints.get(&caps.id).cloned().unwrap_or_default();
            AgentConfig::of(&ConfigInput {
                caps: &caps,
                probe: self.probes.get(&caps.id),
                base_url: &endpoint.base_url,
                model: &endpoint.model,
                has_key: self.keyed.contains(&caps.id),
                models: &configuring.models,
                listing: configuring.listing,
                listed: configuring.listed.as_deref(),
            })
        });
        AgentView {
            pane,
            config,
            chat_with,
        }
    }

    /// What a native CLI launch needs to know of a provider: nothing unless it has one.
    pub(crate) fn interactive(&self, provider: &str) -> Option<(ProviderCaps, ProviderConfig)> {
        let caps = self.known(provider).filter(|caps| caps.interactive_cli)?;
        Some((caps.clone(), self.config(provider)))
    }
}

impl Thread {
    fn new(provider: String, tier: Tier, now: i64) -> Self {
        Self {
            provider,
            transcript: Transcript::default(),
            streaming: false,
            session: None,
            tier,
            project_settings: false,
            at: now,
            control: None,
            stopping: false,
            so_far: TurnSoFar::default(),
        }
    }
}

/// The entries that can be read. The whole section is written back at the next save, so one bad
/// entry must not cost the others.
fn readable<T: DeserializeOwned>(saved: Option<BTreeMap<String, Value>>) -> BTreeMap<String, T> {
    let entries = saved.unwrap_or_default().into_iter();
    entries
        .filter_map(|(key, value)| Some((key, serde_json::from_value(value).ok()?)))
        .collect()
}

/// Take what the settings say.
pub(crate) fn restore(state: &mut State) {
    let settings = &state.settings;
    let chat = &mut state.agent_chat;
    chat.exes = readable(settings.get("agentExes"));
    chat.default_provider = settings
        .get("agentDefault")
        .unwrap_or_else(|| DEFAULT_PROVIDER.to_string());
    chat.endpoints = readable(settings.get("agentEndpoints"));
    let custom: Vec<Value> = settings.get("agentCustom").unwrap_or_default();
    chat.custom = custom
        .into_iter()
        .filter_map(|entry| serde_json::from_value::<CustomEndpoint>(entry).ok())
        .filter(|entry| entry.id.starts_with("custom:"))
        .collect();
    chat.threads.clear();
    chat.unvetted.clear();
    for (path, saved) in sessions::restored(settings) {
        let mut thread = Thread::new(saved.provider, saved.tier, saved.at);
        thread.session = saved.session;
        thread.project_settings = saved.project_settings;
        chat.threads.insert(path.clone(), thread);
        chat.unvetted.insert(path);
    }
    chat.changed = true;
}

fn now(ctx: &Ctx) -> i64 {
    ctx.ports().clock.wall_millis()
}

/// Providers do not share sessions or transcripts, so switching starts a new conversation.
pub(crate) fn set_provider(ctx: &Ctx, path: &str, provider: &str) {
    let now = now(ctx);
    let switched = ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let thread = chat.thread(path, now);
        if thread.provider == provider || thread.streaming {
            return false;
        }
        chat.unvetted.remove(path);
        let caps = chat.caps(provider);
        let thread = chat.thread(path, now);
        thread.provider = provider.to_string();
        thread.transcript.clear();
        thread.session = None;
        thread.tier = switched_tier(&caps, thread.tier);
        thread.at = now;
        chat.note_activity(path);
        chat.default_provider = provider.to_string();
        true
    });
    if switched {
        providers::save(ctx);
        sessions::save(ctx);
        sessions::save_log(ctx);
        probe(ctx, provider);
    }
}

/// A tier that brings a shell is set only by the answer to its confirmation.
pub(crate) fn set_tier(ctx: &Ctx, path: &str, tier: Tier) {
    let now = now(ctx);
    let asked = ctx.update(|state| {
        let rel = state.catalog.repo(path).map(|repo| repo.rel.clone());
        let chat = &mut state.agent_chat;
        let provider = chat.thread(path, now).provider.clone();
        let caps = chat.caps(&provider);
        if !caps.tiers.contains(&tier) {
            return None;
        }
        match pane::command_grant(&caps, rel.as_deref().unwrap_or(path), tier) {
            Some(confirmation) => Some((provider, confirmation)),
            None => {
                grant_tier(chat, path, tier);
                None
            }
        }
    });
    match asked {
        Some((provider, confirmation)) => {
            let path = path.to_string();
            dialogs::ask(ctx, move |_| {
                Some(Dialog::confirm(
                    DialogKind::AgentCommands,
                    confirmation,
                    move |ctx| {
                        let granted = ctx.update(|state| {
                            let chat = &mut state.agent_chat;
                            // The grant was for this provider, in this conversation.
                            let same = chat.threads.get(&path).is_some_and(|thread| {
                                thread.provider == provider
                                    && chat.caps(&provider).tiers.contains(&tier)
                            });
                            if same {
                                grant_tier(chat, &path, tier);
                            }
                            same
                        });
                        if granted {
                            sessions::save(ctx);
                        }
                    },
                ))
            });
        }
        None => sessions::save(ctx),
    }
}

fn grant_tier(chat: &mut AgentChat, path: &str, tier: Tier) {
    if let Some(thread) = chat.threads.get_mut(path) {
        thread.tier = tier;
        chat.unvetted.remove(path);
        chat.changed = true;
    }
}

/// Loading the repository's own configuration can run its hooks, so it is turned on only by the
/// answer to its confirmation. Turning it off needs none.
pub(crate) fn set_project_settings(ctx: &Ctx, path: &str, on: bool) {
    let now = now(ctx);
    if !on {
        ctx.update(|state| state.agent_chat.thread(path, now).project_settings = false);
        return sessions::save(ctx);
    }
    let path = path.to_string();
    dialogs::ask(ctx, move |state| {
        let chat = &state.agent_chat;
        let provider = chat
            .threads
            .get(&path)
            .map_or(chat.default_provider.clone(), |thread| {
                thread.provider.clone()
            });
        let caps = chat.caps(&provider);
        if !caps.project_settings {
            return None;
        }
        let rel = state
            .catalog
            .repo(&path)
            .map_or(path.clone(), |repo| repo.rel.clone());
        let confirmation = pane::project_settings_grant(&caps, &rel);
        Some(Dialog::confirm(
            DialogKind::AgentProjectSettings,
            confirmation,
            move |ctx| {
                let granted = ctx.update(|state| {
                    let threads = &mut state.agent_chat.threads;
                    // The question named this provider.
                    let thread = threads.get_mut(&path).filter(|t| t.provider == provider);
                    thread.map(|thread| thread.project_settings = true).is_some()
                });
                if granted {
                    sessions::save(ctx);
                }
            },
        ))
    });
}

/// Forget the conversation and begin again with the same provider.
pub(crate) fn new_conversation(ctx: &Ctx, path: &str) {
    let now = now(ctx);
    let cleared = ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let thread = chat.thread(path, now);
        if thread.streaming {
            return false;
        }
        thread.transcript.clear();
        thread.session = None;
        thread.at = now;
        chat.note_activity(path);
        true
    });
    if cleared {
        sessions::save(ctx);
        sessions::save_log(ctx);
    }
}
