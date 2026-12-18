//! Terminal session state, replay, attachment, and lifecycle.

use super::input::Input;
#[cfg(windows)]
use crate::platform::process;
use gitdash_client::ports::terminal::{NativeCliSeat, TerminalHandle, TerminalOutputSink};
use portable_pty::PtySize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const REPLAY_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SessionKind {
    Shell,
    NativeCli {
        provider_id: String,
        provider_label: String,
    },
}

impl SessionKind {
    pub(super) fn native_cli_label(&self) -> Option<String> {
        match self {
            Self::Shell => None,
            Self::NativeCli { provider_label, .. } => Some(provider_label.clone()),
        }
    }

    pub(super) fn start_name(&self) -> &str {
        match self {
            Self::Shell => "a shell",
            Self::NativeCli { provider_label, .. } => provider_label,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum NativeCliStart {
    Reuse,
    Replace,
}

pub(super) fn native_cli_start(
    kind: &SessionKind,
    reusable: bool,
    provider_id: &str,
) -> NativeCliStart {
    match kind {
        SessionKind::NativeCli {
            provider_id: running,
            ..
        } if reusable && running == provider_id => NativeCliStart::Reuse,
        _ => NativeCliStart::Replace,
    }
}

#[derive(Default)]
pub(super) struct Output {
    pub(super) sink: Option<Box<dyn TerminalOutputSink>>,
    pub(super) replay: String,
}

pub(super) struct Session {
    pub(super) id: String,
    pub(super) generation: Option<String>,
    pub(super) kind: SessionKind,
    pub(super) input: Input,
    pub(super) master: Box<dyn portable_pty::MasterPty + Send>,
    pub(super) child: Box<dyn portable_pty::Child + Send + Sync>,
    pub(super) output: Arc<Mutex<Output>>,
    pub(super) reader_closed: Arc<AtomicBool>,
    pub(super) native_cli_seat: Option<Arc<dyn NativeCliSeat>>,
}

pub(super) fn next_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed).to_string()
}

impl Session {
    pub(super) fn bind(&mut self, repo: &str) -> TerminalHandle {
        let generation = next_id();
        self.generation = Some(generation.clone());
        TerminalHandle {
            repo: repo.into(),
            session: self.id.clone(),
            generation,
            provider: self.kind.native_cli_label(),
        }
    }

    pub(super) fn matches(&self, handle: &TerminalHandle) -> bool {
        self.id == handle.session && self.generation.as_ref() == Some(&handle.generation)
    }

    pub(super) fn reusable(&mut self) -> Result<bool, String> {
        session_is_reusable(self.reader_closed.load(Ordering::Acquire), || {
            self.child.try_wait()
        })
    }

    pub(super) fn attach(
        &mut self,
        output_sink: Box<dyn TerminalOutputSink>,
        cols: u16,
        rows: u16,
    ) -> Result<Option<String>, String> {
        let mut output = self
            .output
            .lock()
            .map_err(|_| "the terminal output buffer is poisoned")?;
        let _ = self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
        if !output.replay.is_empty() {
            output_sink.send(output.replay.clone());
        }
        output.sink = Some(output_sink);
        if self.reader_closed.load(Ordering::Acquire) {
            if let Some(sink) = output.sink.as_ref() {
                sink.send(String::new());
            }
        }
        Ok(self.kind.native_cli_label())
    }

    pub(super) fn detach(&mut self) {
        self.generation = None;
        if let Ok(mut output) = self.output.lock() {
            output.sink = None;
        }
    }

    pub(super) fn stop(&mut self) {
        #[cfg(windows)]
        let terminated = self.child.process_id().is_some_and(process::terminate_tree);
        #[cfg(not(windows))]
        let terminated = false;
        if !terminated {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        if let Some(seat) = &self.native_cli_seat {
            seat.release();
        }
    }
}

#[derive(Clone)]
pub(super) struct PendingNativeCli {
    pub(super) provider_id: String,
    pub(super) provider_label: String,
    pub(super) cwd: PathBuf,
    pub(super) executable: PathBuf,
    pub(super) seat: Arc<dyn NativeCliSeat>,
}

#[derive(Default)]
pub(super) struct Registry {
    pub(super) mounts: HashMap<String, u32>,
    pub(super) live: HashMap<String, Session>,
    pub(super) pending_native_cli: HashMap<String, PendingNativeCli>,
}

#[derive(Default)]
pub(super) struct Sessions(pub(super) Mutex<Registry>);

impl Sessions {
    pub(super) fn with<T>(&self, repo: &str, f: impl FnOnce(&mut Session) -> T) -> Option<T> {
        self.0
            .lock()
            .ok()
            .and_then(|mut registry| registry.live.get_mut(repo).map(f))
    }
}

pub(super) fn session_is_reusable(
    reader_closed: bool,
    poll: impl FnOnce() -> std::io::Result<Option<portable_pty::ExitStatus>>,
) -> Result<bool, String> {
    if reader_closed {
        return Ok(false);
    }
    poll()
        .map(|status| status.is_none())
        .map_err(|error| format!("Couldn't check whether the terminal is still running: {error}"))
}

pub(super) fn publish(output: &Arc<Mutex<Output>>, text: String) {
    let Ok(mut output) = output.lock() else {
        return;
    };
    output.replay.push_str(&text);
    if output.replay.len() > REPLAY_BYTES {
        let cut = output.replay.len() - REPLAY_BYTES;
        let at = (cut..output.replay.len())
            .find(|index| output.replay.is_char_boundary(*index))
            .unwrap_or(output.replay.len());
        output.replay.drain(..at);
    }
    if let Some(sink) = output.sink.as_ref() {
        sink.send(text);
    }
}
