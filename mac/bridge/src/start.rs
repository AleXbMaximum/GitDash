//! The one place that names the adapters the Mac app runs on, as the other host's bootstrap does
//! for it.

use gitdash_client::api::patch::ClientSink;
use gitdash_client::api::Client;
use gitdash_client::ports::external_open::SharedExternalOpen;
use gitdash_client::ports::terminal::SharedTerminal;
use gitdash_client::ports::Ports;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SETTINGS: &str = "settings.json";

pub(crate) fn client(
    data_folder: PathBuf,
    starting_folder: String,
    adopt_from: Option<PathBuf>,
    sink: Arc<dyn ClientSink>,
) -> (Client, SharedTerminal, SharedExternalOpen) {
    if let Some(other) = adopt_from {
        adopt_settings(&other, &data_folder);
    }
    // In the app bundle the engine sits beside the app's own executable. A build run from Xcode
    // without one falls back to the checkout's engine. The credential store runs the same engine.
    let engine = Arc::new(gitdash_adapters::engine_sidecar::EngineSidecar::new(
        None,
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../core/target/release"),
    ));
    // The credential issuer reads the OAuth client identifier from storage on every call.
    let storage = Arc::new(gitdash_adapters::storage::files::FileStorage::new(Ok(
        data_folder.clone(),
    )));
    let terminal: SharedTerminal = Arc::new(gitdash_adapters::terminal::TerminalAdapter::default());
    let external_open: SharedExternalOpen =
        Arc::new(gitdash_adapters::external_open::SystemExternalOpen);
    let client = Client::start(
        Ports {
            clock: Arc::new(gitdash_adapters::clock::SystemClock::default()),
            engine: engine.clone(),
            storage: storage.clone(),
            watcher: Arc::new(gitdash_adapters::watcher::notify::NotifyWatcher::default()),
            agents: Arc::new(gitdash_adapters::agents::providers::Catalog),
            agent_keys: Arc::new(gitdash_adapters::storage::agent_keys::AgentKeyFile::new(
                Ok(data_folder),
            )),
            terminal: terminal.clone(),
            // Shared with every GitDash on this machine, so that two never run an agent in one
            // repository at once.
            assistant_locks: Arc::new(
                gitdash_adapters::storage::assistant_locks::AssistantLockFiles::new(
                    gitdash_core::shared_folder(),
                ),
            ),
            working_file: Arc::new(
                gitdash_adapters::working_file::FilesystemWorkingFile::default(),
            ),
            credential_store: Arc::new(
                gitdash_adapters::credentials::engine_store::EngineCredentialStore::new(engine),
            ),
            credential_issuer: Arc::new(
                gitdash_adapters::credentials::github_device::GitHubDeviceFlow::new(storage),
            ),
            publishing: vec![Arc::new(
                gitdash_adapters::repository_publishing::github_cli::GitHubCliPublisher::default(),
            )],
            default_folder: starting_folder,
        },
        sink,
    );
    (client, terminal, external_open)
}

/// Start from the other app's settings the first time, and never write to its folder. A copy
/// that fails leaves this app on its defaults, as on any first launch.
fn adopt_settings(other: &Path, data_folder: &Path) {
    let ours = data_folder.join(SETTINGS);
    if ours.exists() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(other.join(SETTINGS)) else {
        return;
    };
    if std::fs::create_dir_all(data_folder).is_ok() {
        let _ = std::fs::write(&ours, text);
    }
}
