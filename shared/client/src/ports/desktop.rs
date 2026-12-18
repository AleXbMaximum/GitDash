//! The desktop this app runs on.

use gitdash_rules::platform::DesktopPlatform;
use serde::Serialize;
use std::sync::Arc;

/// What an interface has to know about the desktop before it draws anything.
#[derive(Serialize, specta::Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DesktopEnvironment {
    pub platform: DesktopPlatform,
}

impl DesktopEnvironment {
    /// The system this was compiled for, which decides what things are called and which keys are
    /// used. How the interface looks is a separate matter.
    pub fn current() -> Self {
        Self {
            platform: match std::env::consts::OS {
                "macos" => DesktopPlatform::Macos,
                "windows" => DesktopPlatform::Windows,
                "linux" => DesktopPlatform::Linux,
                _ => DesktopPlatform::Other,
            },
        }
    }
}

pub trait DesktopPort: Send + Sync {
    fn set_badge(&self, count: u32) -> Result<(), String>;
}

/// The one spelling of this port's managed type; see `SharedStorage`.
pub type SharedDesktop = Arc<dyn DesktopPort>;
