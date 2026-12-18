//! Outbound boundary for native editor and terminal launchers.

use std::sync::Arc;

pub trait ExternalOpenPort: Send + Sync {
    fn has_editor(&self) -> bool;
    fn has_terminal(&self) -> bool;
    fn open_in_editor(&self, path: String) -> Result<(), String>;
    fn open_in_terminal(&self, path: String) -> Result<(), String>;
}

/// The one spelling of this port's managed type; see `SharedStorage`.
pub type SharedExternalOpen = Arc<dyn ExternalOpenPort>;
