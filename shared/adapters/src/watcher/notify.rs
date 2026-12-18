//! Watch the known repositories and tell the UI which of them have just moved.
//!
//! Underneath is notify (ReadDirectoryChangesW on Windows, FSEvents on macOS).
//!
//! Why it is needed: the row of working-tree state like `*7 ?1` is a snapshot from the
//! instant of a scan, and scans only happen on ⌘R, after an operation, and when a folder is
//! added. During the seconds you are actually looking at it, it is almost always stale — and
//! every one of those numbers is **local** information, with no reason to wait for the next
//! scan.
//!
//! **It subscribes per repository, not to the tree containing them.** An event outside a
//! repository has no owner to be reported against, so watching wider only meant receiving
//! events with nowhere to go. The consequence is deliberate and worth stating plainly: this
//! can no longer notice a repository appearing. Discovery belongs to Rescan and to adding a
//! folder, and to nothing else — a clone made while GitDash is open shows up when you ask
//! for it, not on its own.
//!
//! Note what this does **not** buy. Measured over three hours on a real scan root, only 0.1%
//! of filesystem events fell outside a repository; the other 99.9% were inside one, and
//! nearly all of those were builds writing into `node_modules` and `target`. Narrowing the
//! subscription is about saying what the watcher is *for*, not about the event count — what
//! holds that line is each repository's own ignore list, which arrives with it.
//!
//! **Nothing here decides what to ignore.** That was tried, as a list of directory names
//! applied to every repository alike, and it silently dropped real changes in every clone
//! that tracked a `dist/` or a `vendor/`. The answer differs per repository, so it is asked
//! of the only thing that knows — see the engine's `features::changes::query::ignore` and
//! `WatchTarget::ignored`.

use crate::watcher::path_match::{defines_rules, home, is_git_object, normalize, owner, Watched};
use gitdash_client::ports::watcher::{Change, WatchTarget};
use gitdash_client::ports::watcher::{ChangeSink, WatchPort};
use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long to accumulate before reporting. It collects a run of actions such as "save 8
/// files" into a single re-probe.
const DEBOUNCE: Duration = Duration::from_millis(1200);

/// Once this much has accumulated, report regardless — even while events keep streaming in.
///
/// FSEvents is directory-grained and has already coalesced once itself, so it alone would
/// not need this; ReadDirectoryChangesW, however, reports **file by file**, and one cargo
/// build can stream for seconds, where a pure "restart the clock on every event" debounce
/// would never find a quiet moment.
const MAX_WAIT: Duration = Duration::from_secs(5);

/// Known repositories, sorted by key length descending — the longest prefix is the correct
/// owner, and both nested repositories and linked worktrees depend on that ordering to be
/// attributed right.
type Known = Arc<Mutex<Vec<Watched>>>;

#[derive(Default)]
pub struct NotifyWatcher {
    inner: Mutex<Option<Live>>,
}

struct Live {
    /// Held for this value's lifetime because dropping it stops the watch.
    _watcher: RecommendedWatcher,
    /// The subscription identity, sorted like `Known` and including each repository's
    /// normalised path and ignore list. An equal value means the existing subscription
    /// already covers what is wanted, and rebuilding would throw away the batch mid-debounce
    /// for nothing.
    ///
    /// The repository list itself is not kept here. It only ever changes together with the
    /// subscription, so the debounce thread's own handle on it is the single copy — and
    /// while the set is equal there is nothing to update it to.
    watched: Vec<String>,
}

impl WatchPort for NotifyWatcher {
    fn start(&self, repos: Vec<WatchTarget>, sink: Arc<dyn ChangeSink>) -> Result<(), String> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| "the watch state lock is poisoned")?;

        let mut sorted: Vec<Watched> = repos
            .into_iter()
            .map(|target| Watched::new(target.path, target.ignored))
            .collect();
        sorted.sort_by_key(|item| std::cmp::Reverse(item.key.len()));
        // The identity of the watch covers the ignore lists too: a repository whose .gitignore
        // gained a line has to be re-matched, even though the set of paths did not change
        let wanted: Vec<String> = sorted.iter().map(Watched::identity).collect();

        if let Some(live) = slot.as_ref() {
            if live.watched == wanted {
                return Ok(());
            }
        }

        // The set changed: discard the old watcher entirely first. Dropping it closes the event
        // channel, and the debounce thread on the other end exits by itself once its recv
        // returns Disconnected.
        *slot = None;

        let known: Known = Arc::new(Mutex::new(sorted));
        let (tx, rx) = mpsc::channel::<Result<notify::Event, notify::Error>>();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })
        .map_err(|e| format!("Couldn't start the file watcher: {e}"))?;

        // A repository that cannot be watched is skipped rather than failing the whole call: one
        // path having gone missing since the scan is not a reason to leave every other
        // repository unwatched. It stops being reported until the next scan drops it from the
        // list, which is the same staleness a deleted repository already has everywhere else.
        //
        // Registered as one batch: on macOS each separate `watch` stops and restarts the
        // FSEvents stream, which costs time per repository and misses events in every gap.
        let mut paths = watcher.paths_mut();
        for watched in known
            .lock()
            .map_err(|_| "the repository list lock is poisoned")?
            .iter()
        {
            let _ = paths.add(Path::new(&watched.original), RecursiveMode::Recursive);
        }
        let _ = paths.commit();

        let for_thread = known.clone();
        std::thread::spawn(move || debounce_loop(sink, rx, for_thread));

        *slot = Some(Live {
            _watcher: watcher,
            watched: wanted,
        });
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        let mut slot = self
            .inner
            .lock()
            .map_err(|_| "the watch state lock is poisoned")?;
        *slot = None;
        Ok(())
    }
}

/// Receive events, accumulate, debounce, report. Exits when the channel closes (the watcher
/// was dropped).
fn debounce_loop(
    sink: Arc<dyn ChangeSink>,
    rx: mpsc::Receiver<Result<notify::Event, notify::Error>>,
    known: Known,
) {
    loop {
        // Block waiting for the first event; while nothing changes this thread costs nothing
        let Ok(first) = rx.recv() else { return };

        let mut pending: HashSet<String> = HashSet::new();
        let mut rules: HashSet<String> = HashSet::new();
        let started = Instant::now();
        ingest(&known, first, &mut pending, &mut rules);

        loop {
            let waited = started.elapsed();
            if waited >= MAX_WAIT {
                break;
            }
            let slice = DEBOUNCE.min(MAX_WAIT - waited);
            match rx.recv_timeout(slice) {
                Ok(ev) => ingest(&known, ev, &mut pending, &mut rules),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }

        if pending.is_empty() && rules.is_empty() {
            continue;
        }
        let change = Change {
            repos: pending.into_iter().collect(),
            rules_changed: rules.into_iter().collect(),
        };
        sink.send(change);
    }
}

fn ingest(
    known: &Known,
    event: Result<notify::Event, notify::Error>,
    pending: &mut HashSet<String>,
    rules: &mut HashSet<String>,
) {
    let Ok(list) = known.lock() else { return };

    let event = match event {
        Ok(e) if !e.need_rescan() => e,
        // ReadDirectoryChangesW drops a batch when its backlog overflows, and there is no
        // way to learn which events went. FSEvents says the same thing differently: an
        // ordinary event flagged for rescan (MustScanSubDirs, user- or kernel-dropped), whose
        // path is wherever the stream gave up rather than a repository it belongs to. What
        // was lost is *which* repositories moved, not which ones exist, so every watched
        // repository is re-probed and none of it amounts to a rescan — discovery stays where
        // it now belongs, on Rescan alone. Re-probing once too often is cheap; missing a
        // change is not.
        //
        // The rules are re-read too, for the same reason: one of the lost events may have
        // been a `.gitignore` edit, and a stale ignore list drops changes silently.
        _ => {
            pending.extend(list.iter().map(|w| w.original.clone()));
            rules.extend(list.iter().map(|w| w.original.clone()));
            return;
        }
    };

    for path in &event.paths {
        let raw = path.to_string_lossy();
        // The one rule stated here rather than asked of git, because git cannot answer it —
        // see GIT_OBJECTS in match_path. Checked on the raw path so the bulk of a fetch's
        // writes cost no allocation at all.
        if is_git_object(&raw) {
            continue;
        }
        let normalized = normalize(&raw);
        // Ahead of the ignore test, deliberately. A `.gitignore` can itself be ignored — git
        // reads it regardless — so filtering first would hide the very edit that makes the
        // filter wrong.
        if defines_rules(&normalized) {
            if let Some(repo) = home(&list, &normalized) {
                rules.insert(repo);
            }
        }
        // No else: a path under no known repository has nothing to report against, and one
        // its own repository ignores is not a state change. Watching is per repository now,
        // so the first case is only reachable for a nested repository or a submodule inside
        // a watched one, and neither is something to act on unasked.
        if let Some(repo) = owner(&list, &normalized) {
            pending.insert(repo);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{Event, EventKind, Flag};

    fn known() -> Known {
        Arc::new(Mutex::new(vec![
            Watched::new("/work/alpha".into(), Vec::new()),
            Watched::new("/work/beta".into(), Vec::new()),
        ]))
    }

    fn everything() -> HashSet<String> {
        ["/work/alpha".to_owned(), "/work/beta".to_owned()].into()
    }

    #[cfg(target_os = "macos")]
    struct TestSink(Mutex<mpsc::Sender<Change>>);

    #[cfg(target_os = "macos")]
    impl ChangeSink for TestSink {
        fn send(&self, change: Change) {
            if let Ok(sender) = self.0.lock() {
                let _ = sender.send(change);
            }
        }
    }

    // The batch only differs from one `watch` per path on macOS; elsewhere notify's default
    // `paths_mut` is exactly that loop.
    #[cfg(target_os = "macos")]
    #[test]
    fn every_repository_registered_in_one_batch_is_watched() {
        let root =
            std::env::temp_dir().join(format!("gitdash watcher batch {}", std::process::id()));
        std::fs::create_dir_all(&root).expect("the fixture root is created");
        // FSEvents reports resolved paths, and macOS's temporary directory is behind a link.
        let root = root.canonicalize().expect("the fixture root resolves");
        let repos: Vec<_> = ["one", "two", "three"]
            .iter()
            .map(|name| {
                let repo = root.join(name);
                std::fs::create_dir_all(&repo).expect("the fixture repository is created");
                repo.to_string_lossy().into_owned()
            })
            .collect();
        let (sender, changes) = mpsc::channel();
        let watcher = NotifyWatcher::default();
        watcher
            .start(
                repos
                    .iter()
                    .map(|path| WatchTarget {
                        path: path.clone(),
                        ignored: Vec::new(),
                    })
                    .collect(),
                Arc::new(TestSink(Mutex::new(sender))),
            )
            .expect("the watch starts");
        // FSEvents needs a moment after the stream starts before it reports anything.
        std::thread::sleep(Duration::from_millis(300));
        for repo in &repos {
            std::fs::write(Path::new(repo).join("edited"), "x")
                .expect("the fixture file is written");
        }

        let mut seen = HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while seen.len() < repos.len() {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .expect("every repository reports its edit before the deadline");
            if let Ok(change) = changes.recv_timeout(remaining) {
                seen.extend(change.repos);
            }
        }
        watcher.stop().expect("the watch stops");
        std::fs::remove_dir_all(&root).expect("the fixture root is removed");
        assert_eq!(seen, repos.into_iter().collect());
    }

    #[test]
    fn a_dropped_events_notice_re_probes_every_repository_and_its_rules() {
        // FSEvents reports the drop at a path that belongs to no single repository.
        let notice = Event::new(EventKind::Other)
            .set_flag(Flag::Rescan)
            .add_path("/work".into());
        let (mut pending, mut rules) = (HashSet::new(), HashSet::new());

        ingest(&known(), Ok(notice), &mut pending, &mut rules);

        assert_eq!(pending, everything());
        assert_eq!(rules, everything());
    }

    #[test]
    fn an_overflow_error_re_probes_every_repository_and_its_rules() {
        let (mut pending, mut rules) = (HashSet::new(), HashSet::new());

        ingest(
            &known(),
            Err(notify::Error::generic("overflow")),
            &mut pending,
            &mut rules,
        );

        assert_eq!(pending, everything());
        assert_eq!(rules, everything());
    }

    #[test]
    fn an_ordinary_event_is_attributed_to_its_repository_alone() {
        let edit = Event::new(EventKind::Any).add_path("/work/beta/src/main.rs".into());
        let (mut pending, mut rules) = (HashSet::new(), HashSet::new());

        ingest(&known(), Ok(edit), &mut pending, &mut rules);

        assert_eq!(pending, ["/work/beta".to_owned()].into());
        assert!(rules.is_empty());
    }
}
