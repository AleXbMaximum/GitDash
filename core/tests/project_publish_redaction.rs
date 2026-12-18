use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
static TEST_LOCK: Mutex<()> = Mutex::new(());

fn scratch() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "gitdash-project-publish-cli-redaction-{}-{}",
        std::process::id(),
        NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn file_url(path: &Path) -> String {
    let path = path
        .canonicalize()
        .unwrap()
        .display()
        .to_string()
        .replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

fn run_gitdash(repo: &Path, log_dir: &Path, remote_url: &str, head: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gitdash"))
        .args([
            "--repo",
            repo.to_str().unwrap(),
            "--publish-project",
            "main",
            "--to-remote",
            "origin",
            "--remote-url",
            remote_url,
            "--expected-head",
            head,
            "--json",
        ])
        .env("GITDASH_LOG_DIR", log_dir)
        .env("LC_ALL", "C")
        .output()
        .unwrap()
}

#[test]
fn cli_json_and_run_log_never_persist_the_reviewed_file_url() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let root = scratch();
    let local = root.join("local");
    std::fs::create_dir_all(&local).unwrap();
    git(&local, &["init", "-q", "-b", "main"]);
    git(&local, &["config", "user.name", "GitDash Test"]);
    git(&local, &["config", "user.email", "test@gitdash.invalid"]);
    std::fs::write(local.join("seed.txt"), "seed\n").unwrap();
    git(&local, &["add", "--", "seed.txt"]);
    git(&local, &["commit", "-qm", "seed"]);
    let head = git(&local, &["rev-parse", "HEAD"]);

    let secret_marker = "gitdash project-publish-cli-secret-token";
    let remote = root.join(secret_marker).join("repo.git");
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let hook = remote.join("hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&hook).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&hook, permissions).unwrap();
    }

    let remote_url = file_url(&remote).replace(' ', "%20");
    let log_dir = root.join("logs");
    let output = run_gitdash(&local, &log_dir, &remote_url, &head);
    assert_eq!(output.status.code(), Some(1));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let run_log = std::fs::read_to_string(log_dir.join("gitdash.log")).unwrap();
    for (surface, text) in [("CLI JSON", stdout.as_ref()), ("run log", run_log.as_str())] {
        assert!(
            text.contains("<reviewed remote URL>"),
            "{surface} did not exercise redaction: {text}"
        );
        assert!(
            !text.contains(&remote_url),
            "{surface} leaked the exact URL: {text}"
        );
        assert!(
            !text.contains(secret_marker),
            "{surface} leaked the sensitive path: {text}"
        );
        assert!(
            !text.contains(&remote.display().to_string()),
            "{surface} leaked Git's filesystem spelling: {text}"
        );
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn long_missing_endpoint_is_scrubbed_before_cli_and_log_error_bounding() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let root = scratch();
    let local = root.join("local");
    std::fs::create_dir_all(&local).unwrap();
    git(&local, &["init", "-q", "-b", "main"]);
    git(&local, &["config", "user.name", "GitDash Test"]);
    git(&local, &["config", "user.email", "test@gitdash.invalid"]);
    std::fs::write(local.join("seed.txt"), "seed\n").unwrap();
    git(&local, &["add", "--", "seed.txt"]);
    git(&local, &["commit", "-qm", "seed"]);
    let head = git(&local, &["rev-parse", "HEAD"]);

    let secret_prefix = "gitdash project long endpoint secret prefix";
    let missing_parent = root.join(secret_prefix).join(
        "directory-padding-that-keeps-the-private-endpoint-longer-than-the-error-summary-limit",
    );
    std::fs::create_dir_all(&missing_parent).unwrap();
    let missing = missing_parent.join("missing.git");
    let remote_url = format!("{}/missing.git", file_url(&missing_parent)).replace(' ', "%20");
    assert!(
        remote_url.len() > 120,
        "test endpoint must exceed the summary cap"
    );

    let log_dir = root.join("logs");
    let output = run_gitdash(&local, &log_dir, &remote_url, &head);
    assert_eq!(output.status.code(), Some(1));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let run_log = std::fs::read_to_string(log_dir.join("gitdash.log")).unwrap();
    for (surface, text) in [("CLI JSON", stdout.as_ref()), ("run log", run_log.as_str())] {
        assert!(
            text.contains("<reviewed remote URL>"),
            "{surface} did not exercise redaction: {text}"
        );
        assert!(
            !text.contains(&remote_url),
            "{surface} leaked the URL: {text}"
        );
        assert!(
            !text.contains(secret_prefix),
            "{surface} leaked the secret prefix: {text}"
        );
        assert!(
            !text.contains(&missing.display().to_string()),
            "{surface} leaked Git's decoded path: {text}"
        );
    }

    let _ = std::fs::remove_dir_all(&root);
}
