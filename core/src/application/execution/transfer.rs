//! One scheduler for every remote transfer surface.
//!
//! A pool slot represents a repository family, not a visible worktree. Pull, push and sync
//! run each family's rows serially; fetch further groups them by exact remote so every shared
//! ref database has one conversation per remote. Batch JSON and interactive TTY both enter
//! here, so neither surface can bypass that concurrency boundary.

use crate::application::targeting::Target;
use crate::domain::operation::{missing, OpResult, Status};
use crate::domain::repository::Repo;
use crate::support::pool;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Pull,
    Push,
    Sync,
    Fetch,
}

pub fn run<RepoOp, FetchOp, Emit>(
    operation: Operation,
    targets: &[Target],
    jobs: usize,
    repo_op: RepoOp,
    fetch_op: FetchOp,
    emit: Emit,
) -> bool
where
    RepoOp: Fn(Operation, &Repo) -> OpResult + Sync,
    FetchOp: Fn(&[&Repo]) -> Vec<OpResult> + Sync,
    Emit: Fn(&OpResult) + Sync,
{
    let failed = AtomicBool::new(false);
    let publish = |result: OpResult| {
        if result.failed() {
            failed.store(true, Ordering::Relaxed);
        }
        emit(&result);
    };

    pool::for_each(&repository_groups(targets), jobs, |repository| {
        if operation == Operation::Fetch {
            for group in remote_groups(repository) {
                let mut results = Vec::new();
                let mut fetching = Vec::new();
                for target in group {
                    match target {
                        Target::Missing(path) => results.push(missing(path)),
                        Target::Repo(repo) if !repo.can_update() => {
                            results.push(skipped(repo));
                        }
                        Target::Repo(repo) => fetching.push(repo),
                    }
                }
                results.extend(fetch_op(&fetching));
                for result in results {
                    publish(result);
                }
            }
            return;
        }

        for target in repository {
            let result = match target {
                Target::Missing(path) => missing(path),
                Target::Repo(repo) if !repo.can_update() => skipped(repo),
                Target::Repo(repo) => repo_op(operation, repo),
            };
            publish(result);
        }
    });

    failed.load(Ordering::Relaxed)
}

fn skipped(repo: &Repo) -> OpResult {
    OpResult::new(
        &repo.path,
        &repo.rel,
        Status::Manual,
        format!("{}, skipped", repo.skip),
    )
}

/// Group targets in input order: a `None` key never shares a slot, and equal keys join the
/// group their first member opened. Order matters because the emitted rows follow it.
fn group_by<'a, K: Eq + Hash>(
    targets: impl IntoIterator<Item = &'a Target>,
    key: impl Fn(&Target) -> Option<K>,
) -> Vec<Vec<&'a Target>> {
    let mut groups: Vec<Vec<&Target>> = Vec::new();
    let mut index: HashMap<K, usize> = HashMap::new();
    for target in targets {
        match key(target) {
            None => groups.push(vec![target]),
            Some(key) => match index.get(&key) {
                Some(&at) => groups[at].push(target),
                None => {
                    index.insert(key, groups.len());
                    groups.push(vec![target]);
                }
            },
        }
    }
    groups
}

fn remote_groups<'a>(targets: &[&'a Target]) -> Vec<Vec<&'a Target>> {
    group_by(targets.iter().copied(), |target| match target {
        Target::Repo(repo) if repo.can_update() && !repo.upstream_remote.is_empty() => {
            Some((repo.family_root().to_string(), repo.upstream_remote.clone()))
        }
        _ => None,
    })
}

fn repository_groups(targets: &[Target]) -> Vec<Vec<&Target>> {
    group_by(targets, |target| match target {
        Target::Repo(repo) if repo.can_update() && !repo.upstream_remote.is_empty() => {
            Some(repo.family_root().to_string())
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repository::RepoSkipKind;
    use std::sync::atomic::AtomicUsize;

    fn repo(path: &str, family: &str, remote: &str, skip: &str) -> Target {
        Target::Repo(Repo {
            path: path.to_string(),
            rel: path.trim_start_matches('/').to_string(),
            family_id: family.to_string(),
            upstream_remote: remote.to_string(),
            skip: skip.to_string(),
            skip_kind: if skip.is_empty() {
                RepoSkipKind::None
            } else {
                RepoSkipKind::Unreadable
            },
            ..Repo::default()
        })
    }

    fn shape(groups: &[Vec<&Target>]) -> Vec<Vec<String>> {
        groups
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|target| match target {
                        Target::Repo(repo) => repo.path.clone(),
                        Target::Missing(path) => format!("missing:{path}"),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn linked_worktrees_share_one_serial_transfer_lane() {
        let targets = vec![
            repo("/code/main", "/git/shared", "origin", ""),
            repo("/code/one", "/git/shared", "origin", ""),
            repo("/code/two", "/git/shared", "upstream", ""),
        ];
        assert_eq!(
            shape(&repository_groups(&targets)),
            vec![vec!["/code/main", "/code/one", "/code/two"]]
        );
    }

    #[test]
    fn fetch_deduplicates_one_family_and_remote_but_not_distinct_remotes() {
        let targets = vec![
            repo("/code/main", "/git/shared", "origin", ""),
            repo("/code/one", "/git/shared", "origin", ""),
            repo("/code/two", "/git/shared", "upstream", ""),
        ];
        assert_eq!(
            shape(&remote_groups(&repository_groups(&targets)[0])),
            vec![vec!["/code/main", "/code/one"], vec!["/code/two"]]
        );
    }

    #[test]
    fn unrelated_repositories_named_origin_stay_separate() {
        let targets = vec![
            repo("/code/one", "", "origin", ""),
            repo("/code/two", "", "origin", ""),
        ];
        assert_eq!(
            shape(&repository_groups(&targets)),
            vec![vec!["/code/one"], vec!["/code/two"]]
        );
    }

    #[test]
    fn a_remote_name_containing_a_slash_is_not_folded_into_its_prefix() {
        let targets = vec![
            repo("/code/main", "/git/shared", "team/origin", ""),
            repo("/code/one", "/git/shared", "team", ""),
        ];
        assert_eq!(
            shape(&remote_groups(&repository_groups(&targets)[0])),
            vec![vec!["/code/main"], vec!["/code/one"]]
        );
    }

    #[test]
    fn fetch_executor_calls_each_family_remote_once_and_emits_every_row() {
        let targets = vec![
            repo("/code/main", "/git/shared", "origin", ""),
            repo("/code/one", "/git/shared", "origin", ""),
            repo("/code/two", "/git/shared", "upstream", ""),
        ];
        let fetches = AtomicUsize::new(0);
        let emitted = AtomicUsize::new(0);

        let failed = run(
            Operation::Fetch,
            &targets,
            4,
            |_, _| unreachable!(),
            |repos| {
                fetches.fetch_add(1, Ordering::Relaxed);
                repos
                    .iter()
                    .map(|repo| OpResult::new(&repo.path, &repo.rel, Status::Fetched, "fetched"))
                    .collect()
            },
            |_| {
                emitted.fetch_add(1, Ordering::Relaxed);
            },
        );

        assert!(!failed);
        assert_eq!(fetches.load(Ordering::Relaxed), 2);
        assert_eq!(emitted.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn transfer_executor_keeps_one_family_in_input_order() {
        let targets = vec![
            repo("/code/main", "/git/shared", "origin", ""),
            repo("/code/one", "/git/shared", "origin", ""),
            repo("/code/two", "/git/shared", "upstream", ""),
        ];
        let calls = std::sync::Mutex::new(Vec::new());

        let failed = run(
            Operation::Pull,
            &targets,
            4,
            |_, repo| {
                calls.lock().unwrap().push(repo.path.clone());
                OpResult::new(&repo.path, &repo.rel, Status::Updated, "updated")
            },
            |_| unreachable!(),
            |_| {},
        );

        assert!(!failed);
        assert_eq!(
            calls.into_inner().unwrap(),
            vec!["/code/main", "/code/one", "/code/two"]
        );
    }

    #[test]
    fn missing_skipped_and_upstreamless_targets_keep_independent_results() {
        let targets = vec![
            repo("/code/main", "/git/shared", "origin", ""),
            repo("/code/skipped", "/git/shared", "origin", "submodule"),
            repo("/code/no-upstream", "/git/shared", "", ""),
            Target::Missing("/code/gone".to_string()),
        ];
        assert_eq!(
            shape(&repository_groups(&targets)),
            vec![
                vec!["/code/main"],
                vec!["/code/skipped"],
                vec!["/code/no-upstream"],
                vec!["missing:/code/gone"],
            ]
        );
    }
}
