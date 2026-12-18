//! Holding a repository against agents that other GitDash processes start.
//!
//! One agent per repository is kept inside a process by the client. Another process (the other
//! desktop app, or a second copy) sees it only through this port.

use std::sync::Arc;

pub trait AssistantLocks: Send + Sync {
    /// Hold the repository until the returned value is dropped, or `None` while another process
    /// holds it. A holder that has died holds nothing.
    fn hold(&self, repo: &str) -> Result<Option<Box<dyn HeldRepository>>, String>;
}

/// Lets go of the repository when dropped.
pub trait HeldRepository: Send + Sync {}

pub type SharedAssistantLocks = Arc<dyn AssistantLocks>;
