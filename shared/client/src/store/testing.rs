//! A store that moves only when a test says so.
//!
//! Nothing here runs on its own: a turn is taken when asked, a worker's job waits until
//! [`Rig::work`], and time stands still until [`Rig::advance`]. That makes "somebody presses Stop
//! while the engine is still running" an ordinary line of a test.

use super::fake_hosts::FakeHosts;
use super::turn::Loop;
use super::workers::{Work, Workers};
use super::{Ctx, Message};
use crate::api::agent_chat::AgentView;
use crate::api::details::{DetailsAct, DetailsIntent, DetailsView, FileDiffEntry};
use crate::api::file_editor::{FileEditorView, FileText};
use crate::api::history::{GraphPage, HistoryView};
use crate::api::intent::{perform, Intent};
use crate::api::patch::{Change, ClientSink, Patch, PlatformEffect};
use crate::api::remote_sync::RemoteChecksView;
use crate::api::repository_catalog::CatalogView;
use crate::api::repository_filter::ListingView;
use crate::api::stashes::StashesView;
use crate::api::terminal::TerminalView;
use crate::api::window::{DialogView, WindowView};
use crate::api::working_tree::{DiffPreviewView, WorkingTreeView};
use crate::api::worktrees::WorktreesView;
use crate::features::repository_catalog::scan;
use crate::ports::agent_keys::CredentialStore;
use crate::ports::agent_provider::{Provider, ProviderCatalog, ProviderConfig, Turn, TurnRequest};
use crate::ports::assistant_locks::{AssistantLocks, HeldRepository};
use crate::ports::clock::Clock;
use crate::ports::engine::{EngineOutput, EnginePort, ObjectSink};
use crate::ports::storage::StoragePort;
use crate::ports::terminal::{NativeCliSeat, TerminalHandle, TerminalOutputSink, TerminalPort};
use crate::ports::watcher::{Change as NoticedChange, ChangeSink, WatchPort, WatchTarget};
use crate::ports::working_file::{WorkingFilePort, WorkingFileSaveReceipt, WorkingFileSnapshot};
use crate::ports::Ports;
use gitdash_core::Repo;
use gitdash_rules::agent_chat::pane::AgentMark;
use gitdash_rules::agent_chat::transcript::{Shown, TranscriptChange};
use gitdash_rules::agent_chat::vocabulary::{
    AgentEvent, CommandPolicy, EndpointAddress, Probe, ProviderCaps, Tier,
};
use gitdash_rules::change::list::ChangeList;
use gitdash_rules::credentials::sign_in::SignInView;
use gitdash_rules::operation::receipt::Receipt;
use gitdash_rules::repository_catalog::row::Row;
use gitdash_rules::repository_filter::groups::Place;
use gitdash_rules::repository_publishing::view::PublishProjectView;
use gitdash_rules::time::LocalTime;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub(crate) struct Rig {
    store: Loop,
    messages: Receiver<Message>,
    jobs: Rc<RefCell<VecDeque<Work>>>,
    pub(crate) clock: Arc<ManualClock>,
    pub(crate) engine: Arc<ScriptedEngine>,
    pub(crate) storage: Arc<MemoryStorage>,
    pub(crate) watcher: Arc<FakeWatcher>,
    pub(crate) agents: Arc<ScriptedAgents>,
    pub(crate) keys: Arc<MemoryKeys>,
    pub(crate) locks: Arc<MemoryLocks>,
    pub(crate) terminal: Arc<FakeTerminal>,
    pub(crate) files: Arc<ScriptedFiles>,
    pub(crate) hosts: Arc<FakeHosts>,
    pub(crate) sink: Arc<Recorder>,
}

impl Rig {
    pub(crate) fn new() -> Self {
        Self::with_settings(None)
    }

    pub(crate) fn with_settings(file: Option<&str>) -> Self {
        let storage = MemoryStorage::default();
        *storage.file.lock().unwrap() = Ok(file.map(String::from));
        Self::with_storage(storage)
    }

    pub(crate) fn with_storage(storage: MemoryStorage) -> Self {
        let clock = Arc::new(ManualClock::default());
        let engine = Arc::new(ScriptedEngine::default());
        let storage = Arc::new(storage);
        let watcher = Arc::new(FakeWatcher::default());
        let agents = Arc::new(ScriptedAgents::default());
        let keys = Arc::new(MemoryKeys::default());
        let locks = Arc::new(MemoryLocks::default());
        let terminal = Arc::new(FakeTerminal::default());
        let files = Arc::new(ScriptedFiles::default());
        let sink = Arc::new(Recorder::default());
        let hosts = Arc::new(FakeHosts::default());
        let ports = Ports {
            clock: clock.clone(),
            engine: engine.clone(),
            storage: storage.clone(),
            watcher: watcher.clone(),
            agents: agents.clone(),
            agent_keys: keys.clone(),
            terminal: terminal.clone(),
            assistant_locks: locks.clone(),
            working_file: files.clone(),
            credential_store: hosts.clone(),
            credential_issuer: hosts.clone(),
            publishing: vec![hosts.clone()],
            default_folder: "/code".to_string(),
        };
        let (inbox, messages) = channel();
        let jobs = Rc::new(RefCell::new(VecDeque::new()));
        let store = Loop::new(ports, sink.clone(), inbox, Box::new(Manual(jobs.clone())));
        crate::api::open_settings(&store.ctx);
        let rig = Self {
            store,
            messages,
            jobs,
            clock,
            engine,
            storage,
            watcher,
            agents,
            keys,
            locks,
            terminal,
            files,
            hosts,
            sink,
        };
        // Everything is new to an interface at first. A test is about what changes after that.
        rig.turn(|_| {});
        rig.sink.take();
        rig
    }

    /// A client that has read its repositories once.
    pub(crate) fn with_repos(repos: &[Repo]) -> Self {
        let rig = Self::new();
        rig.engine.prints(&list(repos));
        rig.engine.prints("[]");
        rig.start(scan::start);
        rig.finish_work();
        rig.sink.take();
        rig.engine.calls.lock().unwrap().clear();
        rig
    }

    pub(crate) fn send(&self, intent: impl Into<Intent>) {
        let intent = intent.into();
        self.turn(move |ctx| perform(ctx, intent));
    }

    /// Act on the repository open in Details, as pressed in what it shows now.
    pub(crate) fn here(&self, act: impl Into<DetailsAct>) {
        let opening = self
            .ctx()
            .read(|state| state.details.opened().map(|(number, _)| number));
        let opening = opening.expect("Details is open");
        self.send(DetailsIntent::InDetails {
            opening,
            act: act.into(),
        });
    }

    pub(crate) fn run_here(&self, act: impl Into<DetailsAct>) {
        self.here(act);
        self.finish_work();
    }

    /// Send, then let the engine answer everything that follows.
    pub(crate) fn run(&self, intent: impl Into<Intent>) {
        self.send(intent);
        self.finish_work();
    }

    pub(crate) fn seen(&self) -> MutexGuard<'_, Seen> {
        self.sink.seen.lock().unwrap()
    }

    /// The settings file, as the app would find it at its next start.
    pub(crate) fn saved(&self) -> Value {
        self.advance(Duration::from_secs(1));
        self.finish_work();
        let file = self.storage.file.lock().unwrap().clone().unwrap();
        serde_json::from_str(&file.unwrap_or_default()).unwrap_or_default()
    }

    pub(crate) fn ctx(&self) -> &Ctx {
        &self.store.ctx
    }

    /// One turn, then everything it caused that needs no worker.
    pub(crate) fn turn(&self, work: impl FnOnce(&Ctx) + Send + 'static) {
        self.store.turn(Message::Turn(Box::new(work)));
        self.settle();
    }

    /// Start an async function as a turn of its own. Its answer appears in the returned cell.
    pub(crate) fn start<T: 'static, Fut: Future<Output = T> + 'static>(
        &self,
        work: impl FnOnce(Ctx) -> Fut,
    ) -> Rc<RefCell<Option<T>>> {
        let answer = Rc::new(RefCell::new(None));
        let running = work(self.ctx().clone());
        let keep = answer.clone();
        self.ctx().spawn(async move {
            let value = running.await;
            *keep.borrow_mut() = Some(value);
        });
        self.turn(|_| {});
        answer
    }

    /// Run the oldest waiting job to its end, then everything it caused. False when there is none.
    pub(crate) fn work(&self) -> bool {
        let job = self.jobs.borrow_mut().pop_front();
        self.run_job(job)
    }

    /// The same with the newest one, whose answer so overtakes the others'.
    pub(crate) fn work_newest(&self) -> bool {
        let job = self.jobs.borrow_mut().pop_back();
        self.run_job(job)
    }

    fn run_job(&self, job: Option<Work>) -> bool {
        let any = job.is_some();
        if let Some(job) = job {
            job();
        }
        self.settle();
        any
    }

    /// What the app's quitting does to the work still on its way: none of it continues.
    pub(crate) fn stop(&self) {
        self.store.ctx.drop_tasks();
    }

    pub(crate) fn finish_work(&self) {
        while self.work() {}
    }

    pub(crate) fn advance(&self, time: Duration) {
        *self.clock.0.lock().unwrap() += time;
        self.store.fire_timers();
        self.settle();
    }

    fn settle(&self) {
        while let Ok(message) = self.messages.try_recv() {
            self.store.turn(message);
        }
    }
}

struct Manual(Rc<RefCell<VecDeque<Work>>>);

impl Workers for Manual {
    fn start(&self, work: Work) {
        self.0.borrow_mut().push_back(work);
    }
}

#[derive(Default)]
pub(crate) struct ManualClock(Mutex<Duration>);

impl Clock for ManualClock {
    fn elapsed(&self) -> Duration {
        *self.0.lock().unwrap()
    }

    fn wall_millis(&self) -> i64 {
        1_700_000_000_000 + self.elapsed().as_millis() as i64
    }

    fn local_time(&self, _unix: i64) -> LocalTime {
        LocalTime {
            year: 2023,
            month: 11,
            day: 14,
            hour: 22,
            minute: 13,
        }
    }
}

/// Answers reads and saves in the order the answers were given, and writes down each save.
#[derive(Default)]
pub(crate) struct ScriptedFiles {
    pub(crate) reads: Mutex<VecDeque<Result<WorkingFileSnapshot, String>>>,
    pub(crate) saves: Mutex<VecDeque<Result<WorkingFileSaveReceipt, String>>>,
    /// Each save asked for: path, expected contents, contents.
    pub(crate) saved: Mutex<Vec<(String, String, String)>>,
}

impl WorkingFilePort for ScriptedFiles {
    fn read(&self, _root: &str, path: &str) -> Result<WorkingFileSnapshot, String> {
        let answer = self.reads.lock().unwrap().pop_front();
        answer.unwrap_or_else(|| panic!("no read was prepared for {path}"))
    }

    fn save(
        &self,
        _root: &str,
        path: &str,
        expected: &str,
        content: &str,
    ) -> Result<WorkingFileSaveReceipt, String> {
        let asked = (path.to_string(), expected.to_string(), content.to_string());
        self.saved.lock().unwrap().push(asked);
        let answer = self.saves.lock().unwrap().pop_front();
        answer.unwrap_or_else(|| panic!("no save was prepared for {path}"))
    }
}

type Answer = (Vec<String>, Result<EngineOutput, String>);

/// Answers calls in the order the answers were given. Asking for more is a failed test.
#[derive(Default)]
pub(crate) struct ScriptedEngine {
    answers: Mutex<VecDeque<Answer>>,
    pub(crate) calls: Mutex<Vec<Vec<String>>>,
    pub(crate) cancelled: Mutex<u32>,
}

impl ScriptedEngine {
    pub(crate) fn prints(&self, stdout: &str) {
        self.says(stdout, "", true);
    }

    pub(crate) fn says(&self, stdout: &str, stderr: &str, ok: bool) {
        self.answer(
            &[],
            Ok(EngineOutput {
                stdout: stdout.to_string(),
                stderr: stderr.to_string(),
                ok,
            }),
        );
    }

    pub(crate) fn streams(&self, objects: &[&str]) {
        let output = EngineOutput {
            stdout: format!("[{}]", objects.join(",")),
            stderr: String::new(),
            ok: true,
        };
        self.answer(objects, Ok(output));
    }

    pub(crate) fn answer(&self, objects: &[&str], output: Result<EngineOutput, String>) {
        let objects = objects.iter().map(|object| object.to_string()).collect();
        self.answers.lock().unwrap().push_back((objects, output));
    }

    /// Calls that hold every one of these words.
    pub(crate) fn asked(&self, words: &[&str]) -> usize {
        let calls = self.calls.lock().unwrap();
        let holds = |call: &&Vec<String>| words.iter().all(|word| call.iter().any(|w| w == word));
        calls.iter().filter(holds).count()
    }

    pub(crate) fn call_count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

impl EnginePort for ScriptedEngine {
    fn run(&self, args: &[String], sink: Option<&dyn ObjectSink>) -> Result<EngineOutput, String> {
        self.calls.lock().unwrap().push(args.to_vec());
        let (objects, output) = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| panic!("no answer was prepared for {args:?}"));
        if let Some(sink) = sink {
            objects.into_iter().for_each(|object| sink.send(object));
        }
        output.map(|mut result| {
            if args.iter().any(|a| a == "--scan-report")
                && result.stdout.trim_start().starts_with('[')
            {
                result.stdout = format!(r#"{{"repositories":{},"unavailable":[]}}"#, result.stdout);
            }
            result
        })
    }

    fn cancel(&self) -> u32 {
        *self.cancelled.lock().unwrap() += 1;
        1
    }
}

pub(crate) struct MemoryStorage {
    pub(crate) file: Mutex<Result<Option<String>, String>>,
    pub(crate) kept: Mutex<Vec<(String, String)>>,
    pub(crate) refuses: Mutex<bool>,
    pub(crate) writes: Mutex<u32>,
    pub(crate) blobs: Mutex<HashMap<String, String>>,
}

impl Default for MemoryStorage {
    fn default() -> Self {
        Self {
            file: Mutex::new(Ok(None)),
            kept: Mutex::default(),
            refuses: Mutex::default(),
            writes: Mutex::default(),
            blobs: Mutex::default(),
        }
    }
}

impl MemoryStorage {
    fn refusal(&self) -> Result<(), String> {
        if *self.refuses.lock().unwrap() {
            return Err("The disk is full.".to_string());
        }
        Ok(())
    }
}

impl StoragePort for MemoryStorage {
    fn read_settings(&self) -> Result<Option<String>, String> {
        self.file.lock().unwrap().clone()
    }

    fn write_settings(&self, text: &str) -> Result<(), String> {
        *self.writes.lock().unwrap() += 1;
        self.refusal()?;
        *self.file.lock().unwrap() = Ok(Some(text.to_string()));
        Ok(())
    }

    fn keep_settings(&self, label: &str) -> Result<String, String> {
        self.refusal()?;
        let text = self.read_settings()?.unwrap_or_default();
        self.kept.lock().unwrap().push((label.to_string(), text));
        Ok(format!("settings.{label}.json"))
    }

    fn load_blob(&self, name: String) -> String {
        let blobs = self.blobs.lock().unwrap();
        blobs.get(&name).cloned().unwrap_or_default()
    }

    fn save_blob(&self, name: String, value: String) -> Result<(), String> {
        self.refusal()?;
        self.blobs.lock().unwrap().insert(name, value);
        Ok(())
    }
}

/// Remembers what it was told. A test plays the file system with [`FakeWatcher::notice`].
#[derive(Default)]
pub(crate) struct FakeWatcher {
    /// The repositories watched, or `None` while nothing is.
    pub(crate) watching: Mutex<Option<Vec<String>>>,
    pub(crate) ignored: Mutex<Vec<String>>,
    pub(crate) starts: Mutex<u32>,
    sink: Mutex<Option<Arc<dyn ChangeSink>>>,
}

impl FakeWatcher {
    pub(crate) fn notice(&self, repos: &[&str], rules_changed: &[&str]) {
        let texts = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect();
        let sink = self.sink.lock().unwrap().clone().unwrap();
        sink.send(NoticedChange {
            repos: texts(repos),
            rules_changed: texts(rules_changed),
        });
    }

    pub(crate) fn is_watching(&self) -> bool {
        self.watching.lock().unwrap().is_some()
    }
}

impl WatchPort for FakeWatcher {
    fn start(&self, repos: Vec<WatchTarget>, sink: Arc<dyn ChangeSink>) -> Result<(), String> {
        *self.starts.lock().unwrap() += 1;
        let ignored = repos.iter().flat_map(|target| target.ignored.clone());
        *self.ignored.lock().unwrap() = ignored.collect();
        let paths = repos.into_iter().map(|target| target.path).collect();
        *self.watching.lock().unwrap() = Some(paths);
        *self.sink.lock().unwrap() = Some(sink);
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        *self.watching.lock().unwrap() = None;
        Ok(())
    }
}

/// Everything the store delivered, in order.
#[derive(Default)]
pub(crate) struct Recorder {
    pub(crate) patches: Mutex<Vec<Patch>>,
    pub(crate) effects: Mutex<Vec<PlatformEffect>>,
    pub(crate) seen: Mutex<Seen>,
}

/// What an interface knows after applying every patch, the way each interface has to apply them.
#[derive(Default)]
pub(crate) struct Seen {
    pub(crate) catalog: Option<CatalogView>,
    pub(crate) rows: BTreeMap<String, Row>,
    pub(crate) places: BTreeMap<String, Place>,
    pub(crate) listing: Option<ListingView>,
    pub(crate) details: Option<DetailsView>,
    pub(crate) diffs: Option<Vec<FileDiffEntry>>,
    pub(crate) changes: Option<ChangeList>,
    pub(crate) previews: BTreeMap<String, DiffPreviewView>,
    pub(crate) dialog: Option<DialogView>,
    pub(crate) sign_in: Option<SignInView>,
    pub(crate) publish_project: Option<PublishProjectView>,
    pub(crate) window: Option<WindowView>,
    pub(crate) receipts: BTreeMap<String, Receipt>,
    pub(crate) graph: Vec<gitdash_rules::history::graph::DrawnRow>,
    pub(crate) pages: Vec<GraphPage>,
    pub(crate) history: Option<HistoryView>,
    pub(crate) stashes: Option<StashesView>,
    pub(crate) worktrees: Option<WorktreesView>,
    pub(crate) agent: Option<AgentView>,
    pub(crate) marks: BTreeMap<String, AgentMark>,
    /// The transcript of the repository open in Details, by its path.
    pub(crate) transcript: Option<(String, Vec<Shown>)>,
    pub(crate) terminal: Option<TerminalView>,
    pub(crate) working_tree: Option<WorkingTreeView>,
    pub(crate) file_editor: Option<FileEditorView>,
    pub(crate) file_text: Option<FileText>,
    pub(crate) checks: Option<RemoteChecksView>,
}

impl Seen {
    fn apply(&mut self, change: &Change) {
        match change.clone() {
            Change::Catalog { view } => self.catalog = Some(view),
            Change::Repositories { changed, removed } => {
                let changed = changed.into_iter().map(|row| (row.path.clone(), row));
                replace(&mut self.rows, changed, &removed);
            }
            Change::Places { changed, removed } => {
                let changed = changed.into_iter().map(|place| (place.path.clone(), place));
                replace(&mut self.places, changed, &removed);
            }
            Change::Listing { view } => self.listing = Some(view),
            Change::Details { view } => self.details = view,
            Change::OpenDiffs { files } => self.diffs = files,
            Change::OpenChanges { list } => self.changes = list,
            Change::DiffPreviews { changed, removed } => {
                let changed = changed.into_iter().map(|item| (item.path.clone(), item));
                replace(&mut self.previews, changed, &removed);
            }
            Change::Dialog { view } => self.dialog = view,
            Change::SignIn { view } => self.sign_in = view,
            Change::PublishProject { view } => self.publish_project = Some(view),
            Change::Window { view } => self.window = Some(view),
            Change::WorkingTree { view } => self.working_tree = Some(view),
            Change::FileEditor { view } => self.file_editor = Some(view),
            Change::FileText { text } => self.file_text = Some(text),
            Change::RemoteChecks { view } => self.checks = Some(view),
            Change::Receipts { changed, removed } => {
                let changed = changed.into_iter().map(|item| (item.path.clone(), item));
                replace(&mut self.receipts, changed, &removed);
            }
            Change::Graph { page } => match &page {
                Some(page) => {
                    self.graph.truncate(page.keep as usize);
                    self.graph.extend(page.rows.iter().cloned());
                    self.pages.push(page.clone());
                }
                None => self.graph.clear(),
            },
            Change::History { view } => self.history = view,
            Change::Stashes { view } => self.stashes = view,
            Change::Worktrees { view } => self.worktrees = view,
            Change::Operations { .. } | Change::EngineLog { .. } | Change::GitTracing { .. } => {}
            Change::Agent { view } => self.agent = Some(view),
            Change::AgentMarks { changed, removed } => {
                let changed = changed.into_iter().map(|mark| (mark.path.clone(), mark));
                replace(&mut self.marks, changed, &removed);
            }
            Change::Transcript { change } => self.apply_transcript(change),
            Change::Terminal { view } => self.terminal = view,
        }
    }

    /// The way an interface applies a transcript change.
    fn apply_transcript(&mut self, change: TranscriptChange) {
        match change {
            TranscriptChange::Whole { path, blocks } => self.transcript = Some((path, blocks)),
            TranscriptChange::Grew {
                path,
                skip,
                keep,
                extend,
                added,
            } => {
                let (had, blocks) = self.transcript.as_mut().expect("a whole one came first");
                assert_eq!(*had, path, "a change to a transcript never sent whole");
                blocks.drain(..skip as usize);
                blocks.truncate(keep as usize);
                if !extend.is_empty() {
                    match blocks.last_mut() {
                        Some(Shown::Agent { text } | Shown::Thinking { text }) => {
                            text.push_str(&extend)
                        }
                        other => panic!("{other:?} cannot be extended"),
                    }
                }
                blocks.extend(added);
            }
        }
    }

    pub(crate) fn pane(&self) -> &gitdash_rules::agent_chat::pane::AgentPane {
        self.agent.as_ref().unwrap().pane.as_ref().unwrap()
    }

    pub(crate) fn blocks(&self) -> &[Shown] {
        &self.transcript.as_ref().unwrap().1
    }

    pub(crate) fn catalog(&self) -> &CatalogView {
        self.catalog.as_ref().unwrap()
    }

    pub(crate) fn listing(&self) -> &ListingView {
        self.listing.as_ref().unwrap()
    }

    pub(crate) fn details(&self) -> &DetailsView {
        self.details.as_ref().unwrap()
    }

    pub(crate) fn dialog(&self) -> &DialogView {
        self.dialog.as_ref().unwrap()
    }

    /// The repositories there are, by path.
    pub(crate) fn paths(&self) -> Vec<&str> {
        self.rows.keys().map(String::as_str).collect()
    }

    /// The list as it is drawn: each group's title, and its repositories.
    pub(crate) fn groups(&self) -> Vec<(&str, Vec<&str>)> {
        let groups = self.listing().groups.iter();
        groups
            .map(|group| {
                let paths = group.paths.iter().map(String::as_str);
                (group.title.as_str(), paths.collect())
            })
            .collect()
    }
}

fn replace<T>(
    all: &mut BTreeMap<String, T>,
    changed: impl Iterator<Item = (String, T)>,
    removed: &[String],
) {
    for path in removed {
        assert!(
            all.remove(path).is_some(),
            "{path} was removed but never sent"
        );
    }
    all.extend(changed);
}

/// A clean repository on `main` that follows its remote, in the folder `/code`.
pub(crate) fn repo(name: &str) -> Repo {
    Repo {
        path: format!("/code/{name}"),
        rel: name.to_string(),
        branch: "main".to_string(),
        upstream: "origin/main".to_string(),
        remote: format!("github.com/ada/{name}"),
        ..Repo::default()
    }
}

/// What the engine prints for these repositories.
pub(crate) fn list(repos: &[Repo]) -> String {
    serde_json::to_string(repos).unwrap()
}

impl Recorder {
    pub(crate) fn take(&self) -> Vec<Change> {
        std::mem::take(&mut *self.patches.lock().unwrap())
            .into_iter()
            .flat_map(|patch| patch.changes)
            .collect()
    }

    pub(crate) fn notices(&self) -> Vec<String> {
        self.effects
            .lock()
            .unwrap()
            .iter()
            .filter_map(|effect| match effect {
                PlatformEffect::Notice { message } => Some(message.clone()),
                PlatformEffect::Reveal { .. }
                | PlatformEffect::Announce { .. }
                | PlatformEffect::OpenUrl { .. } => None,
            })
            .collect()
    }
}

impl ClientSink for Recorder {
    fn patch(&self, patch: Patch) {
        let mut seen = self.seen.lock().unwrap();
        patch.changes.iter().for_each(|change| seen.apply(change));
        drop(seen);
        self.patches.lock().unwrap().push(patch);
    }

    fn effect(&self, effect: PlatformEffect) {
        self.effects.lock().unwrap().push(effect);
    }
}

pub(crate) struct Case {
    pub(crate) function: String,
    pub(crate) name: String,
    pub(crate) given: Vec<Value>,
    pub(crate) result: Value,
}

/// What the TypeScript rules answered, from `shared/rules/tests/recorded`.
pub(crate) fn recorded(topic: &str) -> Vec<Case> {
    let path = format!(
        "{}/../rules/tests/recorded/{topic}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let file: Value = serde_json::from_str(&text).unwrap();
    let cases = file["cases"].as_array().unwrap();
    cases
        .iter()
        .map(|case| Case {
            function: case["fn"].as_str().unwrap().to_string(),
            name: case["name"].as_str().unwrap().to_string(),
            given: case["args"].as_array().unwrap().clone(),
            result: case["result"].clone(),
        })
        .collect()
}

/// Each flag with the values after it, in a fixed order: what two argument lists have to share to
/// ask the engine for the same thing.
pub(crate) fn flag_groups(argv: &[String]) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = Vec::new();
    for word in argv {
        let word = if word == "-o" { "--out" } else { word.as_str() };
        match groups.last_mut() {
            Some(group) if !word.starts_with("--") => group.push(word.to_string()),
            _ => groups.push(vec![word.to_string()]),
        }
    }
    groups.sort();
    groups
}

pub(crate) fn words(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap()
}

/// One line of an operation's output.
pub(crate) fn result(path: &str, status: &str) -> String {
    format!(
        r#"{{"path":"{path}","rel":"r","status":"{status}","message":"m","count":0,"headOid":""}}"#
    )
}

/// A provider for each kind there is, answering what a test told it to.
#[derive(Default)]
pub(crate) struct ScriptedAgents(Arc<AgentScript>);

/// What a scripted turn says, and how it ends.
type ScriptedTurn = (Vec<AgentEvent>, Result<(), String>);

/// A native CLI the terminal was asked to start: where, whose, and the seat it holds.
type QueuedCli = (String, String, Arc<dyn NativeCliSeat>);

#[derive(Default)]
pub(crate) struct AgentScript {
    turns: Mutex<VecDeque<ScriptedTurn>>,
    pub(crate) requests: Mutex<Vec<(String, TurnRequest)>>,
    pub(crate) probes: Mutex<Vec<(String, ProviderConfig)>>,
    pub(crate) probe_problem: Mutex<Option<gitdash_rules::agent_chat::vocabulary::Problem>>,
    pub(crate) models: Mutex<Option<Result<Vec<String>, String>>>,
}

impl ScriptedAgents {
    /// The next turn says these and then ends this way.
    pub(crate) fn answers(&self, events: Vec<AgentEvent>, ended: Result<(), String>) {
        self.0.turns.lock().unwrap().push_back((events, ended));
    }

    pub(crate) fn script(&self) -> &AgentScript {
        &self.0
    }

    pub(crate) fn requests(&self) -> Vec<TurnRequest> {
        let requests = self.0.requests.lock().unwrap();
        requests
            .iter()
            .map(|(_, request)| request.clone())
            .collect()
    }
}

/// Like Claude Code: a shell only at `full`, and it resumes its own conversations.
pub(crate) fn claude_caps() -> ProviderCaps {
    ProviderCaps {
        id: "claude".into(),
        label: "Claude Code".into(),
        tiers: vec![Tier::Read, Tier::Edit, Tier::Full],
        runs_commands: vec![Tier::Full],
        command_policy: CommandPolicy::DenyMutatingGit,
        project_settings: true,
        needs_exe: true,
        interactive_cli: true,
        needs_key: false,
        endpoint_address: EndpointAddress::None,
        resumable: true,
    }
}

/// Like Codex: commands from `edit` up, in a sandbox.
pub(crate) fn codex_caps() -> ProviderCaps {
    ProviderCaps {
        id: "codex".into(),
        label: "Codex".into(),
        runs_commands: vec![Tier::Edit, Tier::Full],
        command_policy: CommandPolicy::RepositorySandbox,
        project_settings: false,
        ..claude_caps()
    }
}

/// A model endpoint: no tools, no tiers, and it remembers nothing.
pub(crate) fn chat_caps(id: &str, label: &str) -> ProviderCaps {
    ProviderCaps {
        id: id.into(),
        label: label.into(),
        tiers: Vec::new(),
        runs_commands: Vec::new(),
        command_policy: CommandPolicy::None,
        project_settings: false,
        needs_exe: false,
        interactive_cli: false,
        needs_key: true,
        endpoint_address: EndpointAddress::Editable,
        resumable: false,
    }
}

impl AgentScript {
    /// Forget the answers no turn asked for.
    pub(crate) fn take_unused(&self) {
        self.turns.lock().unwrap().clear();
    }
}

impl ProviderCatalog for ScriptedAgents {
    fn lookup(&self, id: &str) -> Result<Box<dyn Provider>, String> {
        let caps = match id {
            "claude" => claude_caps(),
            "codex" => codex_caps(),
            "openai" => chat_caps("openai", "OpenAI"),
            custom if custom.starts_with("custom:") => chat_caps(custom, "Custom endpoint"),
            other => return Err(format!("Unknown provider `{other}`.")),
        };
        Ok(Box::new(ScriptedProvider {
            caps,
            script: self.0.clone(),
        }))
    }

    fn caps(&self) -> Vec<ProviderCaps> {
        vec![claude_caps(), codex_caps(), chat_caps("openai", "OpenAI")]
    }
}

struct ScriptedProvider {
    caps: ProviderCaps,
    script: Arc<AgentScript>,
}

impl Provider for ScriptedProvider {
    fn caps(&self) -> ProviderCaps {
        self.caps.clone()
    }

    fn interactive_executable(&self, _config: &ProviderConfig) -> Result<PathBuf, String> {
        Ok(PathBuf::from(format!("/bin/{}", self.caps.id)))
    }

    fn probe(&self, config: &ProviderConfig, _credentials: &dyn CredentialStore) -> Probe {
        let probes = &self.script.probes;
        probes
            .lock()
            .unwrap()
            .push((self.caps.id.clone(), config.clone()));
        Probe {
            caps: self.caps.clone(),
            origin: format!("/bin/{}", self.caps.id),
            version: "1.0".into(),
            detail: "signed in".into(),
            problem: self.script.probe_problem.lock().unwrap().clone(),
        }
    }

    fn run(
        &self,
        _config: &ProviderConfig,
        request: &TurnRequest,
        _credentials: &dyn CredentialStore,
        turn: &Turn,
    ) -> Result<(), String> {
        let requests = &self.script.requests;
        requests
            .lock()
            .unwrap()
            .push((self.caps.id.clone(), request.clone()));
        let (events, ended) = self
            .script
            .turns
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| panic!("no answer was prepared for {request:?}"));
        events.into_iter().for_each(|event| turn.emit(event));
        ended
    }

    fn models(
        &self,
        _config: &ProviderConfig,
        _credentials: &dyn CredentialStore,
    ) -> Result<Vec<String>, String> {
        let models = self.script.models.lock().unwrap().clone();
        models.unwrap_or_else(|| Err("no models were prepared".into()))
    }
}

/// A key [`MemoryKeys`] refuses to store.
pub(crate) const UNSTORABLE_KEY: &str = "unstorable";

#[derive(Default)]
pub(crate) struct MemoryKeys(pub(crate) Mutex<HashMap<String, String>>);

impl CredentialStore for MemoryKeys {
    fn get(&self, provider: &str) -> Option<String> {
        self.0.lock().unwrap().get(provider).cloned()
    }

    fn set(&self, provider: &str, key: &str) -> Result<(), String> {
        if key == UNSTORABLE_KEY {
            return Err("The keychain is locked".into());
        }
        let mut keys = self.0.lock().unwrap();
        if key.trim().is_empty() {
            keys.remove(provider);
        } else {
            keys.insert(provider.to_string(), key.to_string());
        }
        Ok(())
    }
}

/// Repositories held by this process and by others, as lock files would hold them.
#[derive(Default)]
pub(crate) struct MemoryLocks {
    /// Held by another GitDash process.
    pub(crate) elsewhere: Mutex<HashSet<String>>,
    pub(crate) here: Arc<Mutex<HashSet<String>>>,
}

struct MemoryHold {
    repo: String,
    here: Arc<Mutex<HashSet<String>>>,
}

impl HeldRepository for MemoryHold {}

impl Drop for MemoryHold {
    fn drop(&mut self) {
        self.here.lock().unwrap().remove(&self.repo);
    }
}

impl AssistantLocks for MemoryLocks {
    fn hold(&self, repo: &str) -> Result<Option<Box<dyn HeldRepository>>, String> {
        if self.elsewhere.lock().unwrap().contains(repo) {
            return Ok(None);
        }
        if !self.here.lock().unwrap().insert(repo.to_owned()) {
            return Ok(None);
        }
        let here = Arc::clone(&self.here);
        Ok(Some(Box::new(MemoryHold {
            repo: repo.to_owned(),
            here,
        })))
    }
}

impl MemoryLocks {
    pub(crate) fn held_here(&self, repo: &str) -> bool {
        self.here.lock().unwrap().contains(repo)
    }
}

/// Remembers what it was asked to start and end.
#[derive(Default)]
pub(crate) struct FakeTerminal {
    pub(crate) queued: Mutex<Vec<QueuedCli>>,
    pub(crate) closed: Mutex<Vec<String>>,
    pub(crate) refuses: Mutex<Option<String>>,
}

impl TerminalPort for FakeTerminal {
    fn open(
        &self,
        _repo: String,
        _cols: u16,
        _rows: u16,
        _mount: u32,
        _native_cli_provider_id: Option<String>,
        _output: Box<dyn TerminalOutputSink>,
    ) -> Result<TerminalHandle, String> {
        unreachable!()
    }

    fn queue_native_cli(
        &self,
        repo: String,
        provider_id: String,
        _provider_label: String,
        _executable: PathBuf,
        seat: Arc<dyn NativeCliSeat>,
    ) -> Result<u32, String> {
        if let Some(refusal) = self.refuses.lock().unwrap().clone() {
            return Err(refusal);
        }
        let mut queued = self.queued.lock().unwrap();
        queued.push((repo, provider_id, seat));
        Ok(queued.len() as u32)
    }

    fn recover(&self, _: &str, mount: u32) -> Option<crate::ports::terminal::TerminalMount> {
        Some(crate::ports::terminal::TerminalMount {
            number: mount + 1,
            native: None,
        })
    }

    fn write(&self, _handle: &TerminalHandle, _data: String) {}

    fn resize(&self, _handle: &TerminalHandle, _cols: u16, _rows: u16) {}

    fn detach(&self, _: &TerminalHandle) {}
    fn close(&self, handle: &TerminalHandle) -> bool {
        self.closed.lock().unwrap().push(handle.repo.clone());
        true
    }

    fn close_all(&self) {}
}

/// A complete Details load with one staged change so that Commit is enabled.
pub(crate) fn answer_staged(rig: &Rig, path: &str) {
    rig.engine.prints("{}");
    rig.engine.prints("{}");
    let detail = serde_json::json!({
        "indexIdentity":"idx", "path":path, "rel":path.rsplit('/').next().unwrap(),
        "branch":"main", "upstream":"", "remote":"", "ahead":0, "behind":0,
        "graph":[], "commits":[], "head":null,
        "changes":[{"file":"a.txt", "from":"", "indexStatus":"modified",
                    "worktreeStatus":"none", "conflictKind":"none"}]
    });
    rig.engine.prints(&detail.to_string());
}
