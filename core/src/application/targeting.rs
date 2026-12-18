//! Resolve command-line paths once while retaining their spelling for guard binding.
//!
//! Operations deduplicate aliases by repository identity, but an expected-state tuple names
//! the exact `--repo` spelling that carried it. Keeping both views from one probe pass lets
//! the app bind that tuple to the canonical operation target without asking Git a second time.

use crate::application::request::{ExpectedState, Invocation};
use crate::domain::repository::Repo;
use crate::features::fleet::probe::{self, ProbedPath};
use crate::features::remotes::command::transfer::RemoteGuard;
use std::collections::{HashMap, HashSet};

pub enum Target {
    Repo(Repo),
    Missing(String),
}

pub struct ResolvedTargets {
    targets: Vec<Target>,
    requested: HashMap<String, Option<String>>,
}

impl ResolvedTargets {
    #[cfg(test)]
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    pub fn into_targets(self) -> Vec<Target> {
        self.targets
    }

    pub fn bind_expected(
        &self,
        states: &[ExpectedState],
    ) -> Result<HashMap<String, RemoteGuard>, String> {
        let mut bound = HashMap::new();
        for state in states {
            let Some(path) = self.requested.get(&state.path) else {
                return Err(format!(
                    "--expected-state for {} has no matching --repo",
                    state.path
                ));
            };
            let Some(path) = path else {
                return Err(format!(
                    "--expected-state for {} does not resolve to a repository",
                    state.path
                ));
            };
            let guard = RemoteGuard {
                branch: state.branch.clone(),
                upstream: state.upstream.clone(),
                remote: state.remote.clone(),
                remote_ref: state.remote_ref.clone(),
                head: state.head.clone(),
                target: state.target.clone(),
            };
            if bound.insert(path.clone(), guard).is_some() {
                return Err(format!(
                    "--expected-state was repeated for the repository resolved as {path}"
                ));
            }
        }
        Ok(bound)
    }
}

pub fn resolve(opts: &Invocation) -> ResolvedTargets {
    let probed: Vec<ProbedPath> = probe::probe_paths_mapped(&opts.repos, &opts.roots, opts.jobs);
    let mut targets = Vec::new();
    let mut requested = HashMap::new();
    let mut seen = HashSet::new();
    for item in probed {
        match item.repo {
            Some(repo) => {
                requested.insert(item.requested, Some(repo.path.clone()));
                if seen.insert(repo.path.clone()) {
                    targets.push(Target::Repo(repo));
                }
            }
            None => {
                requested.insert(item.requested.clone(), None);
                targets.push(Target::Missing(item.requested));
            }
        }
    }
    ResolvedTargets { targets, requested }
}

/// Everything this invocation acts on, as targets.
///
/// With no `--repo` the whole tree is scanned and every repository is present by construction;
/// with explicit paths, resolution keeps the ones that no longer exist as `Target::Missing` so
/// a caller can report them rather than silently dropping them. Write paths that run one
/// operation per target take this shape directly; `selected` narrows it for read paths.
pub fn selected_targets(opts: &Invocation) -> Vec<Target> {
    if opts.repos.is_empty() {
        return probe::scan(&opts.roots, opts.max_depth, opts.jobs)
            .repos
            .into_iter()
            .map(Target::Repo)
            .collect();
    }
    resolve(opts).into_targets()
}

/// The repositories a read path acts on, plus requested paths that no longer resolve.
/// Callers intentionally disagree about missing paths: probe omits them, while export and
/// report surface them because silently losing a manifest entry would be unsafe.
pub fn selected(opts: &Invocation) -> (Vec<Repo>, Vec<String>) {
    let mut missing = Vec::new();
    let repos = selected_targets(opts)
        .into_iter()
        .filter_map(|target| match target {
            Target::Repo(repo) => Some(repo),
            Target::Missing(path) => {
                missing.push(path);
                None
            }
        })
        .collect();
    (repos, missing)
}

pub fn selected_repos(opts: &Invocation) -> Vec<Repo> {
    selected(opts).0
}

pub fn probe_one(opts: &Invocation, path: &str) -> Option<Repo> {
    probe::probe_paths_mapped(&[path.to_string()], &opts.roots, 1)
        .into_iter()
        .next()
        .and_then(|probed| probed.repo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::request::Command;
    use std::path::{Path, PathBuf};
    use std::process::Command as ProcessCommand;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

    struct Fixture {
        root: PathBuf,
        repo: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("gitdash-targets-{}-{id}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let repo = root.join("repo");
            std::fs::create_dir_all(repo.join("subdir")).unwrap();
            let output = ProcessCommand::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["init", "-q", "-b", "main"])
                .output()
                .unwrap();
            assert!(output.status.success());
            Self { root, repo }
        }

        fn opts(&self, paths: &[&Path]) -> Invocation {
            Invocation {
                roots: vec![self.root.clone()],
                repos: paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect(),
                jobs: 1,
                command: Command::Push(Default::default()),
                ..Invocation::default()
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn state(path: &Path) -> ExpectedState {
        ExpectedState {
            path: path.display().to_string(),
            branch: "main".to_string(),
            upstream: "refs/remotes/origin/main".to_string(),
            remote: "origin".to_string(),
            remote_ref: "refs/heads/main".to_string(),
            head: "1111111111111111111111111111111111111111".to_string(),
            target: "2222222222222222222222222222222222222222".to_string(),
        }
    }

    #[test]
    fn a_guard_for_a_subdirectory_binds_to_the_already_resolved_toplevel() {
        let fixture = Fixture::new();
        let requested = fixture.repo.join("subdir");
        let resolved = resolve(&fixture.opts(&[&requested]));
        let path = match &resolved.targets()[0] {
            Target::Repo(repo) => repo.path.clone(),
            Target::Missing(_) => panic!("the fixture must resolve"),
        };

        let bound = resolved.bind_expected(&[state(&requested)]).unwrap();

        assert!(bound.contains_key(&path));
        assert!(!bound.contains_key(&requested.display().to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn a_guard_for_a_symlink_binds_to_the_same_canonical_target() {
        let fixture = Fixture::new();
        let alias = fixture.root.join("alias");
        std::os::unix::fs::symlink(&fixture.repo, &alias).unwrap();
        let resolved = resolve(&fixture.opts(&[&alias]));
        let path = match &resolved.targets()[0] {
            Target::Repo(repo) => repo.path.clone(),
            Target::Missing(_) => panic!("the fixture must resolve"),
        };

        let bound = resolved.bind_expected(&[state(&alias)]).unwrap();

        assert!(bound.contains_key(&path));
    }

    #[test]
    fn two_guarded_aliases_for_one_repository_are_ambiguous() {
        let fixture = Fixture::new();
        let subdir = fixture.repo.join("subdir");
        let resolved = resolve(&fixture.opts(&[&fixture.repo, &subdir]));

        let error = resolved
            .bind_expected(&[state(&fixture.repo), state(&subdir)])
            .unwrap_err();

        assert!(error.contains("was repeated for the repository resolved as"));
    }

    #[test]
    fn two_aliases_for_one_repository_resolve_to_a_single_target() {
        let fixture = Fixture::new();
        let subdir = fixture.repo.join("subdir");

        let resolved = resolve(&fixture.opts(&[&fixture.repo, &subdir]));

        assert_eq!(
            resolved.targets().len(),
            1,
            "both paths rev-parse to the same toplevel. Probing twice would merely be \
             wasteful; letting both through means the batch runs the same write operation on \
             one repository from two threads, and they collide on git's index.lock."
        );
    }

    #[test]
    fn a_guard_without_a_requested_target_is_rejected() {
        let fixture = Fixture::new();
        let resolved = resolve(&fixture.opts(&[&fixture.repo]));
        let extra = fixture.root.join("extra");

        let error = resolved.bind_expected(&[state(&extra)]).unwrap_err();

        assert!(error.contains("has no matching --repo"));
    }

    #[test]
    fn a_guard_for_a_missing_requested_target_is_rejected() {
        let fixture = Fixture::new();
        let missing = fixture.root.join("missing");
        let resolved = resolve(&fixture.opts(&[&missing]));

        let error = resolved.bind_expected(&[state(&missing)]).unwrap_err();

        assert!(error.contains("does not resolve to a repository"));
    }
}
