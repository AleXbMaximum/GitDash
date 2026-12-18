//! Noticing that files changed.

use std::sync::Arc;

/// What changed since the last one. Changes that come close together are one.
#[derive(Clone)]
pub struct Change {
    /// Paths of the repositories that moved, spelled exactly as the engine gave them.
    pub repos: Vec<String>,
    /// Repositories whose **ignore rules** may have changed, because a file defining them was
    /// touched.
    ///
    /// A watch is built with what Git ignored at the time, and that goes stale in the dangerous
    /// direction: delete a line of a `.gitignore` and the paths it covered are ordinary changes
    /// again, while the watch keeps leaving them out. Nothing else would report those until the
    /// next scan, which can be hours away.
    pub rules_changed: Vec<String>,
}

/// One repository to watch, and what to leave alone in it. Only Git knows what it ignores, so the
/// list is its own answer and never decided here.
pub struct WatchTarget {
    pub path: String,
    /// Repository-relative paths git ignores, spelled as git spells them (a directory keeps
    /// its trailing `/`). Empty means this repository ignores nothing — or that git could
    /// not be asked, which fails towards reacting to everything rather than to nothing.
    pub ignored: Vec<String>,
}

pub trait ChangeSink: Send + Sync {
    fn send(&self, change: Change);
}

/// Watches repositories and nothing around them: a change outside every repository has nowhere to
/// go, and a new repository is found by the next scan.
pub trait WatchPort: Send + Sync {
    /// Watch exactly these from now on. The same ones again leave the watch as it is, so that the
    /// changes it is collecting are not lost.
    fn start(&self, repos: Vec<WatchTarget>, sink: Arc<dyn ChangeSink>) -> Result<(), String>;
    fn stop(&self) -> Result<(), String>;
}
