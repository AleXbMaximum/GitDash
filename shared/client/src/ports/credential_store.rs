//! Outbound boundary for credential storage: the cache the engine owns.

use std::sync::Arc;

/// One stored account as the store reports it, without its secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredAccount {
    pub scope: String,
    pub username: String,
}

/// The credential cache the engine owns.
///
/// Every method crosses a process boundary to the engine, which is deliberate: the store
/// format and its at-rest encryption have exactly one implementation, and it is the one Git
/// itself calls. A second reader here would be a second thing to keep in step.
pub trait CredentialStore: Send + Sync {
    fn list(&self) -> Result<Vec<StoredAccount>, String>;

    /// Write one credential. `secret` is moved in and must not be retained by the caller.
    fn save(
        &self,
        protocol: &str,
        host: &str,
        owner: Option<&str>,
        username: &str,
        secret: &str,
    ) -> Result<(), String>;

    fn forget(&self, scope: &str) -> Result<(), String>;
}

pub type SharedCredentialStore = Arc<dyn CredentialStore>;
