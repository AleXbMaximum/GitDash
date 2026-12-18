//! The bounded diff behind a repository row's line counts.
//!
//! A preview belongs to the repository record it was read from. When the catalog replaces that
//! record the preview is dropped, and a page still showing the disclosure asks again; a record a
//! targeted probe left alone keeps its preview. A read already under way cannot be stopped, but
//! its answer lands nowhere once its preview has gone.

use crate::api::details::FileDiffEntry;
use crate::api::working_tree::{DiffPreviewView, PreviewPhase, PreviewedFile};
use crate::features::repository_catalog::Catalog;
use crate::operations::gate;
use crate::store::Ctx;
use gitdash_core::{Command, DiffOpts, Repo, RepoDiff, Request, WorkingTreeChange};
use gitdash_rules::working_tree::preview as rules;
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

enum Phase {
    Queued,
    Reading,
    Ready(Vec<FileDiffEntry>),
    Failed(String),
}

struct Preview {
    path: String,
    repo: Arc<Repo>,
    changes: Vec<WorkingTreeChange>,
    phase: Phase,
}

#[derive(Default)]
pub(crate) struct Previews {
    /// Oldest first.
    kept: Vec<Preview>,
    reading: usize,
    queue: VecDeque<String>,
    changed: BTreeSet<String>,
    removed: BTreeSet<String>,
}

impl Previews {
    pub(crate) fn touch_all(&mut self) {
        self.changed
            .extend(self.kept.iter().map(|preview| preview.path.clone()));
    }

    fn at(&self, path: &str) -> Option<usize> {
        self.kept.iter().position(|preview| preview.path == path)
    }

    fn drop_at(&mut self, at: usize) {
        let gone = self.kept.remove(at);
        self.queue.retain(|path| *path != gone.path);
        self.changed.remove(&gone.path);
        self.removed.insert(gone.path);
    }

    /// Keeps the newest few, giving up finished ones first, then ones still waiting their turn.
    fn trim(&mut self) {
        while self.kept.len() > rules::KEPT {
            let done = |p: &Preview| matches!(p.phase, Phase::Ready(_) | Phase::Failed(_));
            let queued = |p: &Preview| matches!(p.phase, Phase::Queued);
            let at = (self.kept.iter().position(done))
                .or_else(|| self.kept.iter().position(queued))
                .unwrap_or(0);
            self.drop_at(at);
        }
    }

    pub(crate) fn take_change(
        &mut self,
        catalog: &Catalog,
    ) -> Option<(Vec<DiffPreviewView>, Vec<String>)> {
        let stale: Vec<usize> = (self.kept.iter().enumerate())
            .filter(|(_, p)| {
                !catalog
                    .repo(&p.path)
                    .is_some_and(|r| Arc::ptr_eq(r, &p.repo))
            })
            .map(|(at, _)| at)
            .collect();
        for at in stale.into_iter().rev() {
            self.drop_at(at);
        }
        if self.changed.is_empty() && self.removed.is_empty() {
            return None;
        }
        let changed = std::mem::take(&mut self.changed);
        let views = (self.kept.iter())
            .filter(|preview| changed.contains(&preview.path))
            .map(view)
            .collect();
        let removed = std::mem::take(&mut self.removed);
        Some((views, removed.into_iter().collect()))
    }
}

fn view(preview: &Preview) -> DiffPreviewView {
    let (phase, message, files) = match &preview.phase {
        Phase::Queued | Phase::Reading => (PreviewPhase::Loading, None, Vec::new()),
        Phase::Failed(message) => (PreviewPhase::Error, Some(message.clone()), Vec::new()),
        Phase::Ready(entries) => {
            let files = (entries.iter())
                .map(|entry| PreviewedFile {
                    title: rules::file_title(&preview.changes, &entry.file),
                    staged: entry.staged,
                    text: entry.text.clone(),
                    words: entry.words.clone(),
                })
                .collect();
            (PreviewPhase::Ready, None, files)
        }
    };
    let shown = preview.changes.len();
    DiffPreviewView {
        path: preview.path.clone(),
        phase,
        message,
        count: shown as u32,
        files,
        footer: rules::footer(shown, preview.repo.changed_files),
        reading: rules::READING.to_string(),
        none: rules::NO_FILES.to_string(),
    }
}

/// Shows the preview of `path`, reading it unless it is read or being read. One that failed is
/// read again: asking is how the page retries.
pub(crate) fn load(ctx: &Ctx, path: String) {
    ctx.update(|state| {
        let Some(repo) = state.catalog.repo(&path).cloned() else {
            return;
        };
        let previews = &mut state.working_tree.previews;
        if let Some(at) = previews.at(&path) {
            let preview = &previews.kept[at];
            let failed = matches!(preview.phase, Phase::Failed(_));
            if Arc::ptr_eq(&preview.repo, &repo) && !failed {
                let preview = previews.kept.remove(at);
                previews.kept.push(preview);
                return;
            }
            previews.drop_at(at);
            previews.removed.remove(&path);
        }
        let changes = rules::select(&repo.working_tree_changes, rules::LIMIT);
        let phase = match rules::misleading(&repo) {
            Some(message) => Phase::Failed(message),
            None if changes.is_empty() => Phase::Ready(Vec::new()),
            None => {
                previews.queue.push_back(path.clone());
                Phase::Queued
            }
        };
        previews.kept.push(Preview {
            path: path.clone(),
            repo,
            changes,
            phase,
        });
        previews.changed.insert(path);
        previews.trim();
    });
    pump(ctx);
}

fn pump(ctx: &Ctx) {
    loop {
        let next = ctx.update(|state| {
            let previews = &mut state.working_tree.previews;
            if previews.reading >= rules::AT_ONCE {
                return None;
            }
            let path = previews.queue.pop_front()?;
            let at = previews.at(&path)?;
            let preview = &mut previews.kept[at];
            preview.phase = Phase::Reading;
            previews.reading += 1;
            let files = rules::pathspecs(&preview.changes);
            let repo = preview.repo.clone();
            let request = |staged| {
                let options = DiffOpts {
                    staged,
                    files: files.clone(),
                    context: rules::CONTEXT,
                    max_bytes: rules::MAX_BYTES,
                    rev: None,
                };
                let path = path.clone();
                state.catalog.request(Command::Diff { path, options })
            };
            Some((repo, request(true), request(false)))
        });
        let Some((repo, staged, unstaged)) = next else {
            return;
        };
        let here = ctx.clone();
        ctx.spawn(async move { read(here, repo, staged, unstaged).await });
    }
}

async fn read(ctx: Ctx, repo: Arc<Repo>, staged: Request, unstaged: Request) {
    let half = |request: Request| {
        let here = ctx.clone();
        ctx.alongside(async move { gate::read::<RepoDiff>(&here, &request).await })
    };
    let reads = [(true, half(staged)), (false, half(unstaged))];
    let mut answer: Result<Vec<FileDiffEntry>, String> = Ok(Vec::new());
    for (staged, read) in reads {
        let Ok(result) = read.await else {
            return;
        };
        let result = match result {
            Ok(Some(diff)) => Ok(diff),
            Ok(None) => Err(rules::NO_DIFF.to_string()),
            Err(error) => Err(rules::read_failed(staged, &error)),
        };
        answer = answer.and_then(|mut files| {
            let diff = result?;
            files.extend(
                diff.files
                    .into_iter()
                    .map(|diff| FileDiffEntry::new(staged, diff)),
            );
            Ok(files)
        });
    }
    ctx.update(|state| {
        let previews = &mut state.working_tree.previews;
        previews.reading -= 1;
        let Some(at) = previews.at(&repo.path) else {
            return;
        };
        let preview = &mut previews.kept[at];
        if !Arc::ptr_eq(&preview.repo, &repo) || !matches!(preview.phase, Phase::Reading) {
            return;
        }
        preview.phase = match answer {
            Ok(files) => Phase::Ready(files),
            Err(message) => Phase::Failed(message),
        };
        previews.changed.insert(repo.path.clone());
        previews.trim();
    });
    pump(&ctx);
}

#[cfg(test)]
mod tests {
    use crate::api::working_tree::{DiffPreviewIntent, PreviewPhase};
    use crate::store::testing::{list, repo, Rig};
    use gitdash_core::{
        FileDiff, Repo, RepoDiff, WorkingTreeChange, WorkingTreeChangeCategory as Category,
    };

    fn changed(name: &str, files: &[(Category, &str, &str)]) -> Repo {
        let mut repo = repo(name);
        repo.rename_detection_complete = true;
        repo.changed_files = 20;
        repo.working_tree_changes = (files.iter())
            .map(|(category, file, from)| WorkingTreeChange {
                category: *category,
                file: file.to_string(),
                from: from.to_string(),
                ..WorkingTreeChange::default()
            })
            .collect();
        repo
    }

    fn diff(files: &[&str]) -> String {
        let files = (files.iter())
            .map(|file| FileDiff {
                file: file.to_string(),
                ..FileDiff::default()
            })
            .collect();
        serde_json::to_string(&RepoDiff {
            files,
            ..RepoDiff::default()
        })
        .unwrap()
    }

    fn load(rig: &Rig, name: &str) {
        rig.send(DiffPreviewIntent::LoadDiffPreview {
            path: format!("/code/{name}"),
        });
    }

    fn phase(rig: &Rig, name: &str) -> Option<PreviewPhase> {
        rig.seen()
            .previews
            .get(&format!("/code/{name}"))
            .map(|p| p.phase)
    }

    #[test]
    fn a_preview_reads_both_halves_once_within_its_bounds() {
        let moved = (Category::Renamed, "new.ts", "old.ts");
        let rig = Rig::with_repos(&[changed("a", &[moved, (Category::Modified, "m.ts", "")])]);
        rig.engine.prints(&diff(&["new.ts"]));
        rig.engine.prints(&diff(&["m.ts"]));
        load(&rig, "a");
        assert_eq!(phase(&rig, "a"), Some(PreviewPhase::Loading));
        rig.finish_work();
        let calls = rig.engine.calls.lock().unwrap().clone();
        let bounds = ["--diff-context", "1", "--diff-max-bytes", "12000"];
        for (call, staged) in calls.iter().zip([true, false]) {
            assert!(
                bounds.iter().all(|word| call.contains(&word.to_string())),
                "{call:?}"
            );
            assert_eq!(
                call.contains(&"--diff-staged".to_string()),
                staged,
                "{call:?}"
            );
            let files: Vec<_> = (call.iter())
                .zip(call.iter().skip(1))
                .filter(|(flag, _)| *flag == "--diff-file")
                .map(|(_, file)| file.as_str())
                .collect();
            assert_eq!(files, ["m.ts", "old.ts", "new.ts"], "{call:?}");
        }
        let preview = rig.seen().previews["/code/a"].clone();
        assert_eq!(preview.phase, PreviewPhase::Ready);
        let titles: Vec<_> = preview
            .files
            .iter()
            .map(|f| (f.title.as_str(), f.staged))
            .collect();
        assert_eq!(titles, [("old.ts → new.ts", true), ("m.ts", false)]);
        assert_eq!(
            preview.footer.as_deref(),
            Some("Previewing 2 of 20 files — open Details for the larger diff view")
        );

        rig.sink.take();
        load(&rig, "a");
        rig.finish_work();
        assert_eq!(rig.engine.call_count(), 2, "read once");
        assert!(rig.sink.take().is_empty(), "nothing resent");
    }

    #[test]
    fn two_read_at_once_and_the_rest_wait() {
        let one = [(Category::Modified, "f", "")];
        let rig = Rig::with_repos(&[changed("a", &one), changed("b", &one), changed("c", &one)]);
        for _ in 0..6 {
            rig.engine.prints(&diff(&[]));
        }
        for name in ["a", "b", "c"] {
            load(&rig, name);
        }
        let waiting = |rig: &Rig| {
            rig.ctx().read(|state| {
                let previews = &state.working_tree.previews;
                (previews.reading, previews.queue.len())
            })
        };
        assert_eq!(waiting(&rig), (2, 1));
        rig.finish_work();
        assert_eq!(waiting(&rig), (0, 0));
        assert_eq!(rig.engine.call_count(), 6);
        assert_eq!(phase(&rig, "c"), Some(PreviewPhase::Ready));
    }

    #[test]
    fn a_preview_that_would_mislead_or_failed_says_why() {
        let mut unsure = changed("a", &[(Category::Modified, "f", "")]);
        unsure.rename_detection_complete = false;
        let rig = Rig::with_repos(&[unsure, changed("b", &[(Category::Modified, "f", "")])]);
        load(&rig, "a");
        rig.finish_work();
        assert_eq!(rig.engine.call_count(), 0);
        assert_eq!(
            rig.seen().previews["/code/a"].message.as_deref(),
            Some("Rename detection is incomplete, so this diff preview would be misleading")
        );

        rig.engine.answer(&[], Err("git stopped".into()));
        rig.engine.prints(&diff(&[]));
        load(&rig, "b");
        rig.finish_work();
        assert_eq!(
            rig.seen().previews["/code/b"].message.as_deref(),
            Some("Could not read staged diff: git stopped")
        );
        // Asking again is the retry.
        rig.engine.prints(&diff(&[]));
        rig.engine.prints(&diff(&[]));
        load(&rig, "b");
        rig.finish_work();
        assert_eq!(phase(&rig, "b"), Some(PreviewPhase::Ready));
    }

    /// A new record of the repository drops its preview, and an answer still on its way to the
    /// old one lands nowhere.
    #[test]
    fn a_replaced_record_drops_its_preview() {
        let one = [(Category::Modified, "f", "")];
        let rig = Rig::with_repos(&[changed("a", &one)]);
        rig.engine.prints(&diff(&["f"]));
        rig.engine.prints(&diff(&["f"]));
        load(&rig, "a");
        let mut fresh = changed("a", &one);
        fresh.changed_files = 3;
        rig.engine.prints(&list(&[fresh]));
        rig.engine.prints("[]");
        rig.start(crate::features::repository_catalog::scan::start);
        rig.finish_work();
        assert_eq!(phase(&rig, "a"), None);
        assert_eq!(
            rig.ctx().read(|state| state.working_tree.previews.reading),
            0
        );
    }

    #[test]
    fn only_the_newest_few_are_kept() {
        let one = [(Category::Modified, "f", "")];
        let names: Vec<String> = (0..8).map(|n| format!("r{n}")).collect();
        let repos: Vec<Repo> = names.iter().map(|name| changed(name, &one)).collect();
        let rig = Rig::with_repos(&repos);
        for name in &names {
            rig.engine.prints(&diff(&[]));
            rig.engine.prints(&diff(&[]));
            load(&rig, name);
            rig.finish_work();
        }
        let kept: Vec<String> = rig.seen().previews.keys().cloned().collect();
        assert_eq!(
            kept,
            ["/code/r2", "/code/r3", "/code/r4", "/code/r5", "/code/r6", "/code/r7"]
        );
    }
}
