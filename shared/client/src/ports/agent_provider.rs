//! What an agent provider is to the client: something to ask, and a live turn it reports through
//! and is stopped through. What it says is `gitdash_rules::agent_chat::vocabulary`.

use crate::ports::agent_keys::CredentialStore;
use gitdash_rules::agent_chat::vocabulary::{AgentEvent, Probe, ProviderCaps, Tier};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Where a provider gets its address from.
///
/// Passed down per call rather than held by the adapter. The client owns these settings, and a
/// copy on this side would be a second place for them to be wrong.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderConfig {
    /// An executable chosen by hand, when the search could not find one.
    pub exe: Option<String>,
    /// Where an API provider answers. Ignored by the CLI ones.
    pub base_url: Option<String>,
    pub model: Option<String>,
}

/// One message in a conversation GitDash is keeping itself.
///
/// Only the API providers need this: a CLI agent holds its own transcript and is asked to
/// continue it by name, so handing it one would replay the conversation into itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    /// `user` or `assistant`.
    pub role: String,
    pub text: String,
}

/// One message, and everything that decides how it is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnRequest {
    pub repo: String,
    pub prompt: String,
    pub tier: Tier,
    /// The conversation to continue. `None` starts one.
    pub session: Option<String>,
    /// Whether to load the repository's own agent configuration. Off unless the user turned
    /// it on for this repository — `floor.rs` says why that is not a detail.
    pub project_settings: bool,
    /// What was said so far, for providers that remember nothing. Empty for the CLI ones.
    pub history: Vec<ChatMessage>,
}

pub trait AgentEventSink: Send + Sync {
    fn send(&self, event: AgentEvent);
}

pub trait CancelHandle: Send + Sync {
    fn cancel(&self) -> bool;
}

pub trait Provider: Send + Sync {
    fn caps(&self) -> ProviderCaps;
    fn interactive_executable(&self, config: &ProviderConfig) -> Result<PathBuf, String>;
    fn probe(&self, config: &ProviderConfig, credentials: &dyn CredentialStore) -> Probe;
    fn run(
        &self,
        config: &ProviderConfig,
        request: &TurnRequest,
        credentials: &dyn CredentialStore,
        turn: &Turn,
    ) -> Result<(), String>;

    fn models(
        &self,
        _config: &ProviderConfig,
        _credentials: &dyn CredentialStore,
    ) -> Result<Vec<String>, String> {
        Err(format!("`{}` has no model list.", self.caps().id))
    }
}

pub trait ProviderCatalog: Send + Sync {
    fn lookup(&self, id: &str) -> Result<Box<dyn Provider>, String>;
    fn caps(&self) -> Vec<ProviderCaps>;
}

pub type SharedCatalog = Arc<dyn ProviderCatalog>;

pub(crate) struct TurnControl {
    label: String,
    stopped: AtomicBool,
    cancel: Mutex<Option<Arc<dyn CancelHandle>>>,
}

impl TurnControl {
    pub(crate) fn new(label: String) -> Self {
        Self {
            label,
            stopped: AtomicBool::new(false),
            cancel: Mutex::new(None),
        }
    }

    pub(crate) fn label(&self) -> &str {
        &self.label
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn register(&self, handle: Arc<dyn CancelHandle>) {
        let Ok(mut slot) = self.cancel.lock() else {
            let _ = handle.cancel();
            return;
        };
        if self.stopped() {
            drop(slot);
            let _ = handle.cancel();
            return;
        }
        *slot = Some(handle);
    }

    /// Without waiting on the process: whatever registers or starts after this stops at once.
    pub(crate) fn mark_stopped(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub(crate) fn stop(&self) -> bool {
        self.stopped.store(true, Ordering::Release);
        self.cancel
            .lock()
            .map(|slot| slot.as_ref().map(|handle| handle.cancel()).unwrap_or(true))
            .unwrap_or(true)
    }
}

pub struct Turn {
    events: Arc<dyn AgentEventSink>,
    control: Arc<TurnControl>,
}

impl Turn {
    pub(crate) fn new(events: Arc<dyn AgentEventSink>, control: Arc<TurnControl>) -> Self {
        Self { events, control }
    }

    pub fn emit(&self, event: AgentEvent) {
        self.events.send(event);
    }

    pub fn stopped(&self) -> bool {
        self.control.stopped()
    }

    pub fn register_cancel(&self, handle: Arc<dyn CancelHandle>) {
        self.control.register(handle);
    }
}
