//! GitDash host composition root.

use crate::adapters::tauri::desktop;
use crate::ipc::page::Page;
use gitdash_client::api::Client;
use gitdash_client::ports::agent_keys::SharedCredentials;
use gitdash_client::ports::agent_provider::SharedCatalog;
use gitdash_client::ports::assistant_locks::SharedAssistantLocks;
use gitdash_client::ports::credential_issuer::SharedHostCredentialIssuer;
use gitdash_client::ports::credential_store::SharedCredentialStore;
use gitdash_client::ports::desktop::SharedDesktop;
use gitdash_client::ports::external_open::SharedExternalOpen;
use gitdash_client::ports::repository_publishing::SharedRepositoryPublishingProvider;
use gitdash_client::ports::storage::SharedStorage;
use gitdash_client::ports::terminal::SharedTerminal;
use gitdash_client::ports::working_file::SharedWorkingFile;
use gitdash_client::ports::Ports;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;

// Some capabilities are managed as their port rather than behind a service, because for those
// there is nothing for a service to do: every method would forward to the port with the same
// name and the same arguments. The remaining services each hold a real use case, which is what
// a service is for.
//
// Each direct port is bound through its `Shared*` alias, and that is load-bearing
// rather than decorative. Tauri pairs `manage` with `state` by type at *runtime*: writing
// `manage(Arc::new(x))` infers the concrete `Arc<Adapter>`, compiles, and then leaves
// `state::<Arc<dyn Port>>()` finding nothing and panicking on first use. Naming the type once,
// where the port is declared, is what stops the two sides being written separately at all.

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    desktop::setup(app)?;
    app.manage(desktop::window::Termination::default());
    let resource_dir = app.path().resource_dir().ok();
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("Couldn't find the config directory: {error}"));
    let catalog: SharedCatalog = Arc::new(gitdash_adapters::agents::providers::Catalog);
    let credentials: SharedCredentials = Arc::new(
        gitdash_adapters::storage::agent_keys::AgentKeyFile::new(config_dir.clone()),
    );
    let terminal: SharedTerminal = Arc::new(gitdash_adapters::terminal::TerminalAdapter::default());
    let assistant_locks: SharedAssistantLocks = Arc::new(
        gitdash_adapters::storage::assistant_locks::AssistantLockFiles::new(
            gitdash_core::shared_folder(),
        ),
    );
    let badge: SharedDesktop = Arc::new(crate::adapters::tauri::desktop::badge::TauriDesktop::new(
        app.handle().clone(),
    ));
    app.manage(badge);
    // One sidecar, shared. The credential store is reached by running the same engine binary
    // the rest of the host runs, so locating it must not become a second implementation.
    let sidecar = Arc::new(gitdash_adapters::engine_sidecar::EngineSidecar::new(
        resource_dir,
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../core/target/release"),
    ));
    // Built before the credential issuer, which reads the OAuth client identifier out of it on
    // every call so that saving one takes effect without a restart.
    let storage: SharedStorage = Arc::new(gitdash_adapters::storage::files::FileStorage::new(
        config_dir,
    ));
    let credential_store: SharedCredentialStore =
        Arc::new(gitdash_adapters::credentials::engine_store::EngineCredentialStore::new(
            sidecar.clone(),
        ));
    let credential_issuer: SharedHostCredentialIssuer = Arc::new(
        gitdash_adapters::credentials::github_device::GitHubDeviceFlow::new(storage.clone()),
    );
    let publishing: SharedRepositoryPublishingProvider = Arc::new(
        gitdash_adapters::repository_publishing::github_cli::GitHubCliPublisher::default(),
    );
    let page = Arc::new(Page::default());
    let working_file: SharedWorkingFile =
        Arc::new(gitdash_adapters::working_file::FilesystemWorkingFile::default());
    app.manage(Client::start(
        Ports {
            clock: Arc::new(gitdash_adapters::clock::SystemClock::default()),
            engine: sidecar.clone(),
            storage: storage.clone(),
            watcher: Arc::new(gitdash_adapters::watcher::notify::NotifyWatcher::default()),
            agents: catalog,
            agent_keys: credentials,
            terminal: terminal.clone(),
            assistant_locks,
            working_file,
            credential_store,
            credential_issuer,
            publishing: vec![publishing],
            default_folder: app.path().home_dir()?.join("Code").display().to_string(),
        },
        page.clone(),
    ));
    app.manage(page);
    app.manage(terminal);
    Ok(())
}

pub(crate) fn run() {
    let builder = tauri::Builder::default();

    // Registered before anything else, as the plugin requires: it has to see the launch and
    // hand off to the running copy before the rest of the app starts building state.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
        desktop::window::present(app);
    }));

    let builder = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init());

    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_window_state::Builder::default().build());

    let external_open: SharedExternalOpen =
        Arc::new(gitdash_adapters::external_open::SystemExternalOpen);
    let builder = builder
        .manage(external_open)
        .invoke_handler(crate::ipc::commands().invoke_handler());

    desktop::configure(builder)
        .setup(setup)
        .build(tauri::generate_context!())
        .expect("GitDash failed to start")
        .run(|app, event| {
            // What a quit has to stop belongs to whoever started it. The client stops the agent
            // turns it started; the terminals are the host's.
            if let tauri::RunEvent::ExitRequested { api, .. } = &event {
                if desktop::window::defer_exit(app, true) {
                    api.prevent_exit();
                }
            }
            if let tauri::RunEvent::Exit = event {
                app.state::<Client>().stop();
                app.state::<SharedTerminal>().close_all();
            }
        });
}
