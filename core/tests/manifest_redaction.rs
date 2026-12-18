use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);
// Clone and restore take GitDash's process-wide network lock. Parallel test invocations
// would otherwise make one CLI exit successfully before it emitted a receipt.
static TEST_LOCK: Mutex<()> = Mutex::new(());

fn scratch(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "gitdash-manifest-redaction-{label}-{}-{}",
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

fn seed_repository(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    git(path, &["init", "-q", "-b", "main"]);
    git(path, &["config", "user.name", "GitDash Test"]);
    git(path, &["config", "user.email", "test@gitdash.invalid"]);
    std::fs::write(path.join("seed.txt"), "seed\n").unwrap();
    git(path, &["add", "--", "seed.txt"]);
    git(path, &["commit", "-qm", "seed"]);
}

fn file_url(path: &Path) -> String {
    let path = path
        .canonicalize()
        .unwrap()
        .display()
        .to_string()
        .replace('\\', "/");
    let encoded = path.replace(' ', "%20");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

fn run_gitdash(root: &Path, log_dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gitdash"))
        .args(["--root", root.to_str().unwrap()])
        .args(args)
        .env("GITDASH_LOG_DIR", log_dir)
        .env("LC_ALL", "C")
        .output()
        .unwrap()
}

fn assert_endpoint_absent(
    surface: &str,
    text: &str,
    endpoint: &str,
    decoded_path: &Path,
    marker: &str,
) {
    assert!(
        !text.contains(endpoint),
        "{surface} leaked the exact URL: {text}"
    );
    assert!(
        !text.contains(&decoded_path.display().to_string()),
        "{surface} leaked Git's decoded path: {text}"
    );
    assert!(
        !text.contains(marker),
        "{surface} leaked the private endpoint marker: {text}"
    );
}

#[test]
fn failed_clone_scrubs_the_encoded_file_url_from_json_and_the_run_log() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = scratch("failure");
    let clone_root = fixture.join("clones");
    std::fs::create_dir_all(&clone_root).unwrap();
    let marker = "gitdash manifest failure private path";
    let missing_remote = fixture.join(marker).join("missing.git");
    std::fs::create_dir_all(missing_remote.parent().unwrap()).unwrap();
    let endpoint = file_url(missing_remote.parent().unwrap()) + "/missing.git";
    let log_dir = fixture.join("logs");

    let output = run_gitdash(
        &clone_root,
        &log_dir,
        &["--clone", &endpoint, "--clone-into", "copy", "--json"],
    );
    assert_eq!(output.status.code(), Some(1));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let run_log = std::fs::read_to_string(log_dir.join("gitdash.log")).unwrap();
    for (surface, text) in [("CLI JSON", stdout.as_ref()), ("run log", run_log.as_str())] {
        assert!(
            text.contains("<remote URL>"),
            "{surface} did not exercise endpoint redaction: {text}"
        );
        assert_endpoint_absent(surface, text, &endpoint, &missing_remote, marker);
    }

    let _ = std::fs::remove_dir_all(&fixture);
}

#[test]
fn manifest_branch_success_keeps_the_endpoint_out_of_json_and_the_run_log() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = scratch("success");
    let marker = "gitdash manifest success private path";
    let source = fixture.join(marker).join("source");
    seed_repository(&source);

    let endpoint = file_url(&source);
    let clone_root = fixture.join("clones");
    std::fs::create_dir_all(&clone_root).unwrap();
    let manifest = fixture.join("manifest.tsv");
    std::fs::write(&manifest, format!("copy\t{endpoint}\tmain\n")).unwrap();
    let log_dir = fixture.join("logs");

    let output = run_gitdash(
        &clone_root,
        &log_dir,
        &["--restore", manifest.to_str().unwrap(), "--json"],
    );
    assert_eq!(output.status.code(), Some(0));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let run_log = std::fs::read_to_string(log_dir.join("gitdash.log")).unwrap();
    for (surface, text) in [("CLI JSON", stdout.as_ref()), ("run log", run_log.as_str())] {
        assert!(
            text.contains("Cloned remote repository on main"),
            "{surface} did not exercise branch-success wording: {text}"
        );
        assert_endpoint_absent(surface, text, &endpoint, &source, marker);
    }

    let _ = std::fs::remove_dir_all(&fixture);
}

#[test]
fn direct_clone_success_uses_endpoint_free_receipts() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = scratch("direct-success");
    let marker = "gitdash direct clone private path";
    let source = fixture.join(marker).join("source");
    seed_repository(&source);

    let endpoint = file_url(&source);
    let clone_root = fixture.join("clones");
    std::fs::create_dir_all(&clone_root).unwrap();
    let log_dir = fixture.join("logs");
    let output = run_gitdash(
        &clone_root,
        &log_dir,
        &["--clone", &endpoint, "--clone-into", "copy", "--json"],
    );
    assert_eq!(output.status.code(), Some(0));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let run_log = std::fs::read_to_string(log_dir.join("gitdash.log")).unwrap();
    for (surface, text) in [("CLI JSON", stdout.as_ref()), ("run log", run_log.as_str())] {
        assert!(
            text.contains("Cloned remote repository"),
            "{surface}: {text}"
        );
        assert_endpoint_absent(surface, text, &endpoint, &source, marker);
    }

    let _ = std::fs::remove_dir_all(&fixture);
}

#[test]
fn dry_run_does_not_echo_a_credential_bearing_manifest_url() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = scratch("dry-run");
    let clone_root = fixture.join("clones");
    std::fs::create_dir_all(&clone_root).unwrap();
    let endpoint = "https://private-user:private-token@example.invalid/owner/repo.git";
    let manifest = fixture.join("manifest.tsv");
    std::fs::write(&manifest, format!("copy\t{endpoint}\tmain\n")).unwrap();

    let output = run_gitdash(
        &clone_root,
        &fixture.join("logs"),
        &[
            "--restore",
            manifest.to_str().unwrap(),
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(output.status.code(), Some(0));

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Would clone remote repository"), "{stdout}");
    assert!(
        !stdout.contains(endpoint),
        "dry-run JSON leaked the URL: {stdout}"
    );
    assert!(
        !stdout.contains("private-user"),
        "dry-run JSON leaked credentials: {stdout}"
    );
    assert!(
        !stdout.contains("private-token"),
        "dry-run JSON leaked credentials: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&fixture);
}

#[test]
fn invalid_clone_destination_does_not_echo_the_url() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = scratch("invalid-destination");
    let clone_root = fixture.join("clones");
    std::fs::create_dir_all(&clone_root).unwrap();
    let endpoint = "https://private-user:private-token@example.invalid/owner/repo.git";

    let output = run_gitdash(
        &clone_root,
        &fixture.join("logs"),
        &["--clone", endpoint, "--clone-into", "/", "--json"],
    );
    assert_eq!(output.status.code(), Some(2));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Couldn't work out a directory name from the clone URL"),
        "{stderr}"
    );
    assert!(
        !stderr.contains(endpoint),
        "validation leaked the URL: {stderr}"
    );
    assert!(
        !stderr.contains("private-user"),
        "validation leaked credentials: {stderr}"
    );
    assert!(
        !stderr.contains("private-token"),
        "validation leaked credentials: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&fixture);
}
