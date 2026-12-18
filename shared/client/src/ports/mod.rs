//! What the client needs from the outside world, one module per outside thing. Adapters
//! implement these; the client names nothing beyond them.

pub mod agent_keys;
pub mod agent_provider;
pub mod assistant_locks;
pub mod clock;
pub mod credential_issuer;
pub mod credential_store;
pub mod desktop;
pub mod engine;
pub mod external_open;
pub mod repository_publishing;
pub mod storage;
pub mod terminal;
pub mod watcher;
pub mod working_file;

use agent_keys::SharedCredentials;
use agent_provider::SharedCatalog;
use assistant_locks::SharedAssistantLocks;
use clock::Clock;
use credential_issuer::SharedHostCredentialIssuer;
use credential_store::SharedCredentialStore;
use engine::EnginePort;
use repository_publishing::SharedRepositoryPublishingProvider;
use std::sync::Arc;
use storage::SharedStorage;
use terminal::SharedTerminal;
use watcher::WatchPort;
use working_file::SharedWorkingFile;

/// What the store itself uses, handed over once when a client starts. A port joins it when its
/// capability moves into the store; until then the shell gives it to that capability's service.
#[derive(Clone)]
pub struct Ports {
    pub clock: Arc<dyn Clock>,
    pub engine: Arc<dyn EnginePort>,
    pub storage: SharedStorage,
    pub watcher: Arc<dyn WatchPort>,
    pub agents: SharedCatalog,
    pub agent_keys: SharedCredentials,
    pub terminal: SharedTerminal,
    /// Holds a repository against agents in other GitDash processes.
    pub assistant_locks: SharedAssistantLocks,
    pub working_file: SharedWorkingFile,
    pub credential_store: SharedCredentialStore,
    pub credential_issuer: SharedHostCredentialIssuer,
    /// Every provider hosted repositories can be created with, told apart by their id.
    pub publishing: Vec<SharedRepositoryPublishingProvider>,
    /// Where to look for repositories until the user has said.
    pub default_folder: String,
}
