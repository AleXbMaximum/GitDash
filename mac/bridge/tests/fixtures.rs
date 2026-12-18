//! The patches a real client sends, as the Mac app receives them, for its Swift tests.
//!
//! A client runs over fixed repositories, a fixed clock and no disk, and every patch it sends is
//! written in UniFFI's own encoding, with what the list must then show beside it as JSON. The
//! Swift tests decode both, so the Mac cache is tested against what Rust says rather than against
//! a copy of it. `GITDASH_WRITE_FIXTURES=1` writes the files (`npm run bindings` does); otherwise
//! the test fails when they are out of date.

use gitdash_client::api::intent::Intent;
use gitdash_client::api::patch::{Change, ClientSink, Patch, PlatformEffect};
use gitdash_client::api::repository_filter::{FilterIntent, ListingView};
use gitdash_client::api::Client;
use gitdash_client::ports::clock::Clock;
use gitdash_client::ports::credential_issuer::{
    DeviceAuthorization, DevicePoll, HostCredentialIssuer,
};
use gitdash_client::ports::credential_store::{CredentialStore, StoredAccount};
use gitdash_client::ports::engine::{EngineOutput, EnginePort, ObjectSink};
use gitdash_client::ports::storage::StoragePort;
use gitdash_client::ports::watcher::{ChangeSink, WatchPort, WatchTarget};
use gitdash_client::ports::Ports;
use gitdash_core::Repo;
use gitdash_rules::time::LocalTime;
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const NOW_MILLIS: i64 = 1_700_000_000_000;

fn repo(owner: &str, name: &str, branch: &str) -> Repo {
    Repo {
        path: format!("/code/{name}"),
        rel: name.to_string(),
        branch: branch.to_string(),
        upstream: format!("origin/{branch}"),
        remote: format!("github.com/{owner}/{name}"),
        last_commit: NOW_MILLIS / 1000 - 3 * 3600,
        ..Repo::default()
    }
}

fn repositories() -> Vec<Repo> {
    let mut ahead = repo(
        "ada",
        "beacon",
        "feature/long-branch-name-for-the-first-line",
    );
    ahead.ahead = 2;
    let mut behind = repo("ada", "anchor", "main");
    behind.behind = 3;
    let mut changed = repo("bob", "compass", "main");
    changed.unstaged = 4;
    changed.changed_files = 4;
    changed.modified_files = 4;
    changed.stash = 1;
    changed.stash_summaries = vec!["WIP on main: tidy".to_string()];
    let clean = repo("bob", "delta", "develop");
    vec![ahead, behind, changed, clean]
}

struct Engine {
    scan: String,
}

impl EnginePort for Engine {
    fn run(&self, args: &[String], _: Option<&dyn ObjectSink>) -> Result<EngineOutput, String> {
        let scans = args.iter().any(|arg| arg == "--root");
        Ok(EngineOutput {
            stdout: if args.iter().any(|arg| arg == "--scan-report") {
                format!(r#"{{"repositories":{},"unavailable":[]}}"#, self.scan)
            } else if scans {
                self.scan.clone()
            } else {
                "[]".to_string()
            },
            stderr: String::new(),
            ok: true,
        })
    }

    fn cancel(&self) -> u32 {
        0
    }
}

struct Storage;

impl StoragePort for Storage {
    fn read_settings(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn write_settings(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn keep_settings(&self, label: &str) -> Result<String, String> {
        Ok(label.to_string())
    }
    fn load_blob(&self, _: String) -> String {
        String::new()
    }
    fn save_blob(&self, _: String, _: String) -> Result<(), String> {
        Ok(())
    }
}

struct Watcher;

impl WatchPort for Watcher {
    fn start(&self, _: Vec<WatchTarget>, _: Arc<dyn ChangeSink>) -> Result<(), String> {
        Ok(())
    }
    fn stop(&self) -> Result<(), String> {
        Ok(())
    }
}

/// No saved sign-ins, and none can be made.
struct NoCredentials;

const NO_SIGN_IN: &str = "the fixtures sign in nowhere";

impl CredentialStore for NoCredentials {
    fn list(&self) -> Result<Vec<StoredAccount>, String> {
        Ok(Vec::new())
    }

    fn save(&self, _: &str, _: &str, _: Option<&str>, _: &str, _: &str) -> Result<(), String> {
        Err(NO_SIGN_IN.to_string())
    }

    fn forget(&self, _: &str) -> Result<(), String> {
        Err(NO_SIGN_IN.to_string())
    }
}

impl HostCredentialIssuer for NoCredentials {
    fn supports_host(&self, _: &str) -> bool {
        false
    }

    fn unavailable_reason(&self, _: &str) -> Option<String> {
        Some(NO_SIGN_IN.to_string())
    }

    fn start(&self, _: &str) -> Result<DeviceAuthorization, String> {
        Err(NO_SIGN_IN.to_string())
    }

    fn poll(&self, _: &str, _: &str) -> Result<DevicePoll, String> {
        Err(NO_SIGN_IN.to_string())
    }

    fn identify(&self, _: &str, _: &str) -> Result<String, String> {
        Err(NO_SIGN_IN.to_string())
    }

    fn client_registration(&self, _: &str) -> Option<String> {
        None
    }

    fn set_client_registration(&self, _: &str, _: &str) -> Result<(), String> {
        Err(NO_SIGN_IN.to_string())
    }
}

struct FixedClock;

impl Clock for FixedClock {
    fn elapsed(&self) -> Duration {
        Duration::ZERO
    }
    fn wall_millis(&self) -> i64 {
        NOW_MILLIS
    }
    fn local_time(&self, _: i64) -> LocalTime {
        LocalTime {
            year: 2023,
            month: 11,
            day: 14,
            hour: 22,
            minute: 13,
        }
    }
}

#[derive(Default)]
struct Recorder {
    patches: Mutex<Vec<Patch>>,
    arrived: Condvar,
}

impl ClientSink for Recorder {
    fn patch(&self, patch: Patch) {
        self.patches.lock().unwrap().push(patch);
        self.arrived.notify_all();
    }
    fn effect(&self, _: PlatformEffect) {}
}

impl Recorder {
    /// Wait until the patches so far satisfy `done`.
    fn wait(&self, done: impl Fn(&[Patch]) -> bool) {
        let patches = self.patches.lock().unwrap();
        let (_patches, timeout) = self
            .arrived
            .wait_timeout_while(patches, Duration::from_secs(10), |patches| !done(patches))
            .unwrap();
        assert!(
            !timeout.timed_out(),
            "the client stopped short of what the test waits for"
        );
    }
}

fn latest_listing(patches: &[Patch]) -> Option<&ListingView> {
    let changes = patches.iter().flat_map(|patch| &patch.changes);
    changes.rev().find_map(|change| match change {
        Change::Listing { view } => Some(view),
        _ => None,
    })
}

fn scanned(patches: &[Patch]) -> bool {
    let changes = patches.iter().flat_map(|patch| &patch.changes);
    let catalog = changes.rev().find_map(|change| match change {
        Change::Catalog { view } => Some(view),
        _ => None,
    });
    catalog.is_some_and(|view| view.scanned && !view.scanning)
        && latest_listing(patches).is_some_and(|listing| !listing.groups.is_empty())
}

/// The patches without the engine log, numbered again from 1. The log's lines come in the order
/// the engine's threads happen to start, and so do the patches that carry nothing else, which
/// would make the file differ from one run to the next.
fn without_log(patches: &[Patch]) -> Vec<Patch> {
    let mut kept = Vec::new();
    for patch in patches {
        let mut patch = patch.clone();
        patch
            .changes
            .retain(|change| !matches!(change, Change::EngineLog { .. }));
        if patch.complete || !patch.changes.is_empty() {
            patch.revision = kept.len() as u64 + 1;
            kept.push(patch);
        }
    }
    kept
}

/// UniFFI's encoding of each patch, after their number as a big-endian `i32`.
fn encode(patches: &[Patch]) -> Vec<u8> {
    let mut bytes = (patches.len() as i32).to_be_bytes().to_vec();
    for patch in patches {
        <Patch as uniffi::Lower<gitdash_client::UniFfiTag>>::write(patch.clone(), &mut bytes);
    }
    bytes
}

/// What the list shows once every patch is applied.
fn expected(patches: &[Patch]) -> serde_json::Value {
    let listing = latest_listing(patches).expect("a listing was sent");
    let groups: Vec<_> = listing
        .groups
        .iter()
        .map(|group| json!({ "title": group.title, "paths": group.paths }))
        .collect();
    json!({
        "revision": patches.last().map(|patch| patch.revision),
        "groups": groups,
        "search": listing.search,
        "selected": listing.targets.selected,
        "selection": listing.batch.selection,
    })
}

fn check_or_write(name: &str, bytes: &[u8]) {
    let folder =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../Client/Tests/ClientCacheTests/Fixtures");
    let path = folder.join(name);
    if std::env::var_os("GITDASH_WRITE_FIXTURES").is_some() {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&path, bytes).unwrap();
        return;
    }
    let written = std::fs::read(&path).unwrap_or_default();
    assert!(
        written == bytes,
        "{} is out of date; run `npm run bindings`",
        path.display()
    );
}

#[test]
fn a_scan_then_a_search_and_a_choice() {
    let recorder = Arc::new(Recorder::default());
    let ports = Ports {
        clock: Arc::new(FixedClock),
        engine: Arc::new(Engine {
            scan: serde_json::to_string(&repositories()).unwrap(),
        }),
        storage: Arc::new(Storage),
        watcher: Arc::new(Watcher),
        // Real adapters that the recorded session never reaches: nothing here starts an agent,
        // a terminal or a file edit.
        agents: Arc::new(gitdash_adapters::agents::providers::Catalog),
        agent_keys: Arc::new(gitdash_adapters::storage::agent_keys::AgentKeyFile::new(
            Err("the fixtures keep no keys".to_string()),
        )),
        terminal: Arc::new(gitdash_adapters::terminal::TerminalAdapter::default()),
        assistant_locks: Arc::new(
            gitdash_adapters::storage::assistant_locks::AssistantLockFiles::new(
                std::env::temp_dir().join("gitdash-bridge-fixtures"),
            ),
        ),
        working_file: Arc::new(gitdash_adapters::working_file::FilesystemWorkingFile::default()),
        credential_store: Arc::new(NoCredentials),
        credential_issuer: Arc::new(NoCredentials),
        publishing: Vec::new(),
        default_folder: "/code".to_string(),
    };
    let client = Client::start(ports, recorder.clone());
    recorder.wait(scanned);

    let intents: [Intent; 2] = [
        FilterIntent::SetSearch {
            text: "beacon".to_string(),
        }
        .into(),
        FilterIntent::Select {
            path: "/code/beacon".to_string(),
            on: false,
        }
        .into(),
    ];
    for intent in intents {
        let before = without_log(&recorder.patches.lock().unwrap()).len();
        client.send(intent);
        recorder.wait(|patches| without_log(patches).len() > before);
    }
    client.stop();

    let patches = without_log(&recorder.patches.lock().unwrap());
    let expected = serde_json::to_string_pretty(&expected(&patches)).unwrap() + "\n";
    check_or_write("scan-search-select.patches", &encode(&patches));
    check_or_write("scan-search-select.json", expected.as_bytes());
}
