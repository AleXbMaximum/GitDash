//! Outbound boundary for repository terminal sessions.

use std::path::PathBuf;
use std::sync::Arc;

pub trait TerminalOutputSink: Send + Sync {
    fn send(&self, text: String);
}

/// The repository, held for one native CLI so that no Agent-pane turn runs there beside it.
///
/// Taken by the client before the launch is queued; the terminal only carries it. Until
/// [`NativeCliSeat::started`] it still stands for a launch that may not happen, and letting go of
/// it hands the repository back to the session it was to replace, if that one still runs.
pub trait NativeCliSeat: Send + Sync {
    /// Its process is running.
    fn started(&self);
    /// Its process has ended, or will never start. Saying it twice changes nothing.
    fn release(&self);
}

/// One successful attachment. Session identity survives reattachment, generation does not.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TerminalHandle {
    pub repo: String,
    pub session: String,
    pub generation: String,
    pub provider: Option<String>,
}

/// The adapter owns mount numbers, allocated while changing the registry.
pub struct TerminalMount {
    pub number: u32,
    pub native: Option<(String, String)>,
}

pub trait TerminalPort: Send + Sync {
    fn open(
        &self,
        repo: String,
        cols: u16,
        rows: u16,
        mount: u32,
        native_cli_provider_id: Option<String>,
        output: Box<dyn TerminalOutputSink>,
    ) -> Result<TerminalHandle, String>;

    /// The next [`TerminalPort::open`] of a native CLI in `repo` starts this program. The seat is
    /// let go when that process ends, or when the launch fails, is replaced or is abandoned.
    fn queue_native_cli(
        &self,
        repo: String,
        provider_id: String,
        provider_label: String,
        executable: PathBuf,
        seat: Arc<dyn NativeCliSeat>,
    ) -> Result<u32, String>;

    /// Reconnect only to a retained process or to a fresh shell after a failed open.
    fn recover(&self, repo: &str, mount: u32) -> Option<TerminalMount>;

    /// Queues `data` for the session's process and returns without waiting for it to be read.
    fn write(&self, handle: &TerminalHandle, data: String);
    fn resize(&self, handle: &TerminalHandle, cols: u16, rows: u16);
    fn detach(&self, handle: &TerminalHandle);
    fn close(&self, handle: &TerminalHandle) -> bool;
    fn close_all(&self);
}

/// The one spelling of this port's managed type; see `SharedStorage`.
pub type SharedTerminal = Arc<dyn TerminalPort>;
