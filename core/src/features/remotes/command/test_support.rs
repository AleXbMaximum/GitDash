use crate::domain::repository::Repo;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ROOT: AtomicUsize = AtomicUsize::new(0);

fn scratch(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "gitdash-remote-branch-{label}-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

pub(super) fn sh(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// An upstream bare repository and a clone with one extra local branch.
pub(super) fn fixture(label: &str) -> (PathBuf, PathBuf) {
    let root = scratch(label);
    let up = root.join("up.git");
    std::fs::create_dir_all(&up).unwrap();
    sh(&up, &["init", "-q", "--bare", "-b", "main"]);
    let down = root.join("down");
    std::fs::create_dir_all(&down).unwrap();
    sh(&down, &["init", "-q", "-b", "main"]);
    let config = down.join(".git/config");
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str("\n[user]\n\tname = GitDash Test\n\temail = test@gitdash.invalid\n");
    std::fs::write(config, text).unwrap();
    std::fs::write(down.join("seed.txt"), "seed\n").unwrap();
    sh(&down, &["add", "--", "seed.txt"]);
    sh(&down, &["commit", "-qm", "seed"]);
    sh(&down, &["remote", "add", "origin", up.to_str().unwrap()]);
    sh(&down, &["push", "-q", "-u", "origin", "main"]);
    (root, down)
}

/// One committed local repository with no remote, plus a genuinely empty bare target.
pub(super) fn project_fixture(label: &str) -> (PathBuf, PathBuf, PathBuf, String) {
    let root = scratch(label);
    let up = root.join("up.git");
    std::fs::create_dir_all(&up).unwrap();
    sh(&up, &["init", "-q", "--bare", "-b", "main"]);
    let local = root.join("local");
    std::fs::create_dir_all(&local).unwrap();
    sh(&local, &["init", "-q", "-b", "main"]);
    sh(&local, &["config", "user.name", "GitDash Test"]);
    sh(&local, &["config", "user.email", "test@gitdash.invalid"]);
    std::fs::write(local.join("seed.txt"), "seed\n").unwrap();
    sh(&local, &["add", "--", "seed.txt"]);
    sh(&local, &["commit", "-qm", "seed"]);
    let head = sh(&local, &["rev-parse", "HEAD"]);
    (root, local, up, head)
}

pub(super) fn repo_at(dir: &Path) -> Repo {
    Repo {
        path: dir.display().to_string(),
        rel: "remote-branch-test".to_string(),
        branch: "main".to_string(),
        ..Repo::default()
    }
}

pub(super) fn install_pre_push_hook(repo: &Path, body: &str) {
    let hook = repo.join(".git/hooks/pre-push");
    std::fs::write(&hook, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&hook).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&hook, permissions).unwrap();
    }
}
