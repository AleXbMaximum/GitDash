//! The Mac app's way into the shared client.
//!
//! Swift sends intents and receives patches and effects, as the Windows app does through Tauri.
//! Every type that crosses is defined in `gitdash-client`'s `api` or in `gitdash-rules`; this crate
//! adds only the handle, the listener Swift implements, and a few fixed lists for the menu bar.

mod outbox;
mod start;

use gitdash_client::api::intent::Intent;
use gitdash_client::api::patch::{Patch, PlatformEffect};
use gitdash_client::api::Client;
use gitdash_client::ports::external_open::SharedExternalOpen;
use gitdash_client::ports::terminal::{SharedTerminal, TerminalHandle, TerminalOutputSink};
use gitdash_rules::commands::{Shortcut, WindowCommand, SHORTCUTS};
use gitdash_rules::platform::DesktopPlatform;
use std::sync::Arc;

uniffi::setup_scaffolding!("bridge");

/// Implemented in Swift. Called on the bridge's own thread, in order: keep what is needed and
/// return, because the next patch waits behind this one.
#[uniffi::export(with_foreign)]
pub trait ClientListener: Send + Sync {
    fn patch(&self, patch: Patch);
    fn effect(&self, effect: PlatformEffect);
}

#[uniffi::export(with_foreign)]
pub trait QuitReply: Send + Sync {
    fn decided(&self, allow: bool);
}

/// Implemented in Swift by a terminal view. Called on the terminal's reader thread with what the
/// process printed, in order: feed it to the view from there, without a hop to the main thread.
#[uniffi::export(with_foreign)]
pub trait TerminalOutput: Send + Sync {
    fn bytes(&self, data: Vec<u8>);
}

/// Why a terminal did not open, in words for the user.
#[derive(Debug, uniffi::Error)]
pub enum TerminalError {
    Refused { message: String },
}

impl std::fmt::Display for TerminalError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { message } => formatter.write_str(message),
        }
    }
}

impl std::error::Error for TerminalError {}

/// Why another program could not be opened, in words for the user.
#[derive(Debug, uniffi::Error)]
pub enum ExternalOpenError {
    Refused { message: String },
}

impl std::fmt::Display for ExternalOpenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { message } => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ExternalOpenError {}

/// The terminal adapter speaks text, which JSON needs; a terminal view takes bytes.
struct ByteSink(Arc<dyn TerminalOutput>);

impl TerminalOutputSink for ByteSink {
    fn send(&self, text: String) {
        self.0.bytes(text.into_bytes());
    }
}

#[derive(uniffi::Object)]
pub struct GitDashClient {
    client: Client,
    /// The same terminals the client's agent turns see. Their bytes never go through patches.
    terminal: SharedTerminal,
    /// Finds and starts the editor and the terminal program; the process stays in Rust.
    external_open: SharedExternalOpen,
}

#[uniffi::export]
impl GitDashClient {
    /// `data_folder` holds the settings. `starting_folder` is where to look for repositories
    /// until the user has said. When `adopt_from` names another app's data folder and this one
    /// has no settings yet, its settings are copied once; nothing is ever written there.
    #[uniffi::constructor]
    pub fn start(
        data_folder: String,
        starting_folder: String,
        adopt_from: Option<String>,
        listener: Arc<dyn ClientListener>,
    ) -> Arc<Self> {
        let (client, terminal, external_open) = start::client(
            data_folder.into(),
            starting_folder,
            adopt_from.map(Into::into),
            outbox::Outbox::start(listener),
        );
        Arc::new(Self {
            client,
            terminal,
            external_open,
        })
    }

    /// Returns at once. What it changes arrives as patches.
    pub fn send(&self, intent: Intent) {
        self.client.send(intent);
    }

    pub fn request_quit(&self, reply: Arc<dyn QuitReply>) {
        self.client.request_quit(move |allow| {
            reply.decided(allow);
            true
        });
    }

    /// Finish what is being saved and stop, and end every terminal. Nothing sent afterwards runs.
    pub fn stop(&self) {
        self.client.stop();
        self.terminal.close_all();
    }

    /// Open a terminal in `repo` and stream everything it prints to `output`.
    ///
    /// One live process per repository: asking again attaches to it, an interactive native CLI
    /// included. A native CLI that cannot start or has ended is reported, never replaced by a
    /// shell. Returns the identity of this attachment and the actual provider label.
    pub fn terminal_open(
        &self,
        repo: String,
        cols: u16,
        rows: u16,
        mount: u32,
        native_cli_provider_id: Option<String>,
        output: Arc<dyn TerminalOutput>,
    ) -> Result<TerminalHandle, TerminalError> {
        self.terminal
            .open(
                repo,
                cols,
                rows,
                mount,
                native_cli_provider_id,
                Box::new(ByteSink(output)),
            )
            .map_err(|message| TerminalError::Refused { message })
    }

    /// Queues what was typed and returns, so a program that is not reading never stalls the
    /// window.
    pub fn terminal_write(&self, handle: TerminalHandle, data: String) {
        self.terminal.write(&handle, data);
    }

    /// The pty's size, which full-screen programs redraw for.
    pub fn terminal_resize(&self, handle: TerminalHandle, cols: u16, rows: u16) {
        self.terminal.resize(&handle, cols, rows);
    }

    pub fn terminal_detach(&self, handle: TerminalHandle) {
        self.terminal.detach(&handle);
    }

    /// Whether an editor program was found. Looks on the disk.
    pub fn has_editor(&self) -> bool {
        self.external_open.has_editor()
    }

    pub fn has_terminal(&self) -> bool {
        self.external_open.has_terminal()
    }

    /// Starts the editor on `path` and returns; the program is not waited for.
    pub fn open_in_editor(&self, path: String) -> Result<(), ExternalOpenError> {
        self.external_open
            .open_in_editor(path)
            .map_err(|message| ExternalOpenError::Refused { message })
    }

    pub fn open_in_terminal(&self, path: String) -> Result<(), ExternalOpenError> {
        self.external_open
            .open_in_terminal(path)
            .map_err(|message| ExternalOpenError::Refused { message })
    }
}

/// Every window command with its shortcut, in the order of the menu bar's own list.
#[uniffi::export]
pub fn window_shortcuts() -> Vec<Shortcut> {
    SHORTCUTS.to_vec()
}

#[uniffi::export]
pub fn window_command_title(command: WindowCommand) -> String {
    command.title().to_string()
}

#[uniffi::export]
pub fn open_in_editor_title() -> String {
    gitdash_rules::platform::OPEN_IN_EDITOR.to_string()
}

#[uniffi::export]
pub fn reveal_title() -> String {
    DesktopPlatform::Macos.reveal().to_string()
}
