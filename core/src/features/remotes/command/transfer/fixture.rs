//! Real repositories for the transfer tests.
//!
//! Directory-wide scaffolding with four consumers — `mod.rs`, `fetch.rs`, `autostash.rs` and
//! `guard.rs` — three of which used to reach up through the module root to find it.

use super::{Ctx, RemoteGuard};
use crate::domain::repository::Repo;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
const USER_CONFIG: &str = "\n[user]\n\tname = GitDash Test\n\temail = test@gitdash.invalid\n";

fn configure(repo: &Path, receive_updates: bool) {
    let path = repo.join(".git/config");
    let mut config = std::fs::read_to_string(&path).unwrap();
    config.push_str(USER_CONFIG);
    if receive_updates {
        config.push_str("[receive]\n\tdenyCurrentBranch = updateInstead\n");
    }
    std::fs::write(path, config).unwrap();
}

pub(super) fn ctx() -> Ctx {
    Ctx {
        timeout: 60,
        auto_stash: false,
        pull_dirty: false,
        fetch_before_pull: false,
        push_read_only: false,
        // Off so the test stays hermetic — a probe is its own network round trip.
        push_access_probe: false,
        expected_states: std::collections::HashMap::new(),
    }
}

pub(super) fn sh(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("could not run git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "fixture setup must never fail — git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

pub(super) fn commit(dir: &Path, file: &str) {
    std::fs::write(dir.join(file), "x\n").unwrap();
    sh(dir, &["add", "--", file]);
    sh(dir, &["commit", "-qm", file]);
}

pub(super) fn git_text(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("could not run git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "fixture query must never fail — git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub(super) fn repo_at(path: &Path, main_path: &str, upstream: &str) -> Repo {
    let (remote, branch) = upstream.split_once('/').unwrap_or(("", ""));
    Repo {
        path: path.display().to_string(),
        rel: path.file_name().unwrap().to_string_lossy().into_owned(),
        branch: "main".to_string(),
        main_path: main_path.to_string(),
        upstream: upstream.to_string(),
        upstream_local_ref: if remote.is_empty() || branch.is_empty() {
            String::new()
        } else {
            format!("refs/remotes/{remote}/{branch}")
        },
        upstream_remote: remote.to_string(),
        upstream_remote_ref: if branch.is_empty() {
            String::new()
        } else {
            format!("refs/heads/{branch}")
        },
        ..Repo::default()
    }
}

pub(super) struct PullFixture {
    pub(super) root: std::path::PathBuf,
    pub(super) up: std::path::PathBuf,
    pub(super) down: std::path::PathBuf,
}

impl PullFixture {
    pub(super) fn new(name: &str) -> Self {
        let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("gitdash-pull-{name}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let up = root.join("up");
        std::fs::create_dir_all(&up).unwrap();
        sh(&up, &["init", "-q", "-b", "main"]);
        configure(&up, true);
        std::fs::write(up.join("seed.txt"), "one\ntwo\nthree\nfour\n").unwrap();
        sh(&up, &["add", "--", "seed.txt"]);
        sh(&up, &["commit", "-qm", "seed"]);

        sh(&root, &["clone", "-q", &up.display().to_string(), "down"]);
        let down = root.join("down");
        configure(&down, false);
        Self { root, up, down }
    }

    pub(super) fn repo(&self) -> Repo {
        repo_at(&self.down, "", "origin/main")
    }

    pub(super) fn upstream_commit(&self, file: &str, text: &str) {
        std::fs::write(self.up.join(file), text).unwrap();
        sh(&self.up, &["add", "--", file]);
        sh(&self.up, &["commit", "-qm", file]);
    }

    pub(super) fn head(&self) -> String {
        git_text(&self.down, &["rev-parse", "HEAD"])
    }
}

impl Drop for PullFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(super) fn try_dirty_ctx() -> Ctx {
    let mut out = ctx();
    out.pull_dirty = true;
    out
}

pub(super) fn auto_stash_ctx() -> Ctx {
    let mut out = ctx();
    out.auto_stash = true;
    out
}

pub(super) fn guarded_ctx(repo: &Repo) -> Ctx {
    let mut out = ctx();
    out.expected_states.insert(
        repo.path.clone(),
        RemoteGuard {
            branch: repo.branch.clone(),
            upstream: repo.upstream_local_ref.clone(),
            remote: repo.upstream_remote.clone(),
            remote_ref: repo.upstream_remote_ref.clone(),
            head: repo.head_oid.clone(),
            target: repo.upstream_oid.clone(),
        },
    );
    out
}
