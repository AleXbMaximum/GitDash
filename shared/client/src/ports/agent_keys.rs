//! Where agent provider API keys are kept.

use std::sync::Arc;

pub trait CredentialStore: Send + Sync {
    fn get(&self, provider: &str) -> Option<String>;
    fn set(&self, provider: &str, key: &str) -> Result<(), String>;

    fn present(&self, provider: &str) -> bool {
        self.get(provider).is_some()
    }
}

pub type SharedCredentials = Arc<dyn CredentialStore>;
