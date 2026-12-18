use super::native_cli::absolute_from_process;
// The tests that drive a real PTY build a POSIX shell command line, so they and everything
// they need are Unix-only; Windows covers the same ground through the PowerShell tests below.
#[cfg(unix)]
use super::native_cli::command as native_cli_command;
#[cfg(windows)]
use super::native_cli::{
    powershell_command as powershell_native_cli_command, POWERSHELL_NATIVE_CLI_SCRIPT,
};
use super::pty::decode_output;
use super::session::session_is_reusable;
#[cfg(unix)]
use super::shell::set_working_directory;
use super::*;
#[cfg(unix)]
use crate::platform::process;
#[cfg(unix)]
use gitdash_client::ports::terminal::{NativeCliSeat, TerminalOutputSink};
#[cfg(unix)]
use portable_pty::{CommandBuilder, NativePtySystem, PtySystem};
use std::ffi::OsStr;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(unix)]
use std::sync::Arc;

#[cfg(unix)]
static FIXTURE_ID: AtomicUsize = AtomicUsize::new(0);

/// What the terminal did with the seat it carried.
#[cfg(unix)]
#[derive(Default)]
struct TestSeat {
    started: AtomicBool,
    released: AtomicBool,
}

#[cfg(unix)]
impl NativeCliSeat for TestSeat {
    fn started(&self) {
        self.started.store(true, Ordering::SeqCst);
    }

    fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
    }
}

#[cfg(unix)]
impl TestSeat {
    fn state(&self) -> (bool, bool) {
        (
            self.started.load(Ordering::SeqCst),
            self.released.load(Ordering::SeqCst),
        )
    }
}

#[cfg(unix)]
fn seat() -> Arc<TestSeat> {
    Arc::new(TestSeat::default())
}

fn native_cli(provider_id: &str, provider_label: &str) -> SessionKind {
    SessionKind::NativeCli {
        provider_id: provider_id.to_owned(),
        provider_label: provider_label.to_owned(),
    }
}

#[cfg(unix)]
fn native_cli_fixture(script: &str) -> (PathBuf, PathBuf, String) {
    let id = FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "gitdash native cli fixture {} {id}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).expect("the fixture directory is new");
    let executable = dir.join("provider fixture");
    std::fs::write(&executable, format!("#!/bin/sh\n{script}\n"))
        .expect("the fixture executable is written");
    let mut permissions = std::fs::metadata(&executable)
        .expect("the fixture executable has metadata")
        .permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&executable, permissions).expect("the fixture executable can run");
    let repo = dir.to_string_lossy().into_owned();
    (dir, executable, repo)
}

#[cfg(unix)]
struct TestSink(std::sync::mpsc::Sender<String>);

#[cfg(unix)]
impl TerminalOutputSink for TestSink {
    fn send(&self, text: String) {
        let _ = self.0.send(text);
    }
}

#[cfg(unix)]
fn output_channel() -> (
    Box<dyn TerminalOutputSink>,
    std::sync::mpsc::Receiver<String>,
) {
    let (sender, receiver) = std::sync::mpsc::channel();
    (Box::new(TestSink(sender)), receiver)
}

#[cfg(unix)]
fn receive_until(receiver: &std::sync::mpsc::Receiver<String>, needle: &str) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut output = String::new();
    while !output.contains(needle) {
        let remaining = deadline
            .checked_duration_since(std::time::Instant::now())
            .expect("the native CLI prints before the fixture deadline");
        let chunk = receiver
            .recv_timeout(remaining)
            .expect("the native CLI channel stays connected");
        output.push_str(&chunk);
    }
    output
}

#[cfg(unix)]
fn receive_until_exit(receiver: &std::sync::mpsc::Receiver<String>) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut output = String::new();
    loop {
        let remaining = deadline
            .checked_duration_since(std::time::Instant::now())
            .expect("the native CLI exits before the fixture deadline");
        let chunk = receiver
            .recv_timeout(remaining)
            .expect("the native CLI reports output and exit");
        if chunk.is_empty() {
            return output;
        }
        output.push_str(&chunk);
    }
}

#[cfg(unix)]
fn stop_fixture_session(sessions: &Sessions, repo: &str, dir: &Path) {
    let session = sessions
        .0
        .lock()
        .expect("the fixture registry is usable")
        .live
        .remove(repo);
    if let Some(mut session) = session {
        session.stop();
    }
    std::fs::remove_dir_all(dir).expect("the fixture directory is removed");
}

#[test]
fn only_the_same_live_provider_is_reused() {
    assert_eq!(
        native_cli_start(&native_cli("codex", "Codex"), true, "codex"),
        NativeCliStart::Reuse
    );
    assert_eq!(
        native_cli_start(&native_cli("claude", "Claude Code"), true, "codex"),
        NativeCliStart::Replace
    );
    assert_eq!(
        native_cli_start(&native_cli("codex", "Codex"), false, "codex"),
        NativeCliStart::Replace
    );
    assert_eq!(
        native_cli_start(&SessionKind::Shell, true, "codex"),
        NativeCliStart::Replace
    );
}

#[cfg(not(windows))]
#[test]
fn unix_native_cli_command_is_the_exact_executable_with_no_provider_arguments() {
    let repo = Path::new("/tmp/repo '\";&|$()`\u{3}\nnext");
    let executable = Path::new("/tmp/native-cli '\";&|$()`\u{3}\nnext");
    let command = native_cli_command(repo, executable).expect("the unix command is direct");

    assert_eq!(command.get_argv().len(), 1);
    assert_eq!(command.get_argv()[0], executable.as_os_str());
    assert_eq!(
        command.get_cwd().map(|path| path.as_os_str()),
        Some(repo.as_os_str())
    );
    assert_eq!(command.get_env("PWD"), Some(repo.as_os_str()));
    assert_eq!(command.get_env("TERM"), Some(OsStr::new("xterm-256color")));
    if let Some(path) = process::augmented_path() {
        assert_eq!(command.get_env("PATH"), Some(path.as_os_str()));
    }
}

#[cfg(not(windows))]
#[test]
fn pty_child_sees_the_repository_in_both_cwd_and_pwd() {
    let repo = std::env::current_dir()
        .expect("the test process has a directory")
        .canonicalize()
        .expect("the test directory can be canonicalized");
    let mut command = CommandBuilder::new("/bin/sh");
    command.args([
        "-c",
        "printf 'env=%s\\n' \"$PWD\"; printf 'cwd='; /bin/pwd -P",
    ]);
    set_working_directory(&mut command, &repo);

    let pair = NativePtySystem::default()
        .openpty(PtySize {
            rows: 10,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("the test PTY opens");
    let mut reader = pair
        .master
        .try_clone_reader()
        .expect("the test PTY has output");
    let mut child = pair
        .slave
        .spawn_command(command)
        .expect("the fixture starts");
    drop(pair.slave);
    let expected = repo.to_string_lossy().into_owned();
    let expected_env = format!("env={expected}");
    let expected_cwd = format!("cwd={expected}");
    let expected_env_from_reader = expected_env.clone();
    let expected_cwd_from_reader = expected_cwd.clone();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut output = String::new();
        let mut chunk = [0u8; 512];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    output.push_str(&String::from_utf8_lossy(&chunk[..n]));
                    if output.contains(&expected_env_from_reader)
                        && output.contains(&expected_cwd_from_reader)
                    {
                        break;
                    }
                }
                Err(error) => {
                    let _ = sender.send(Err(error.to_string()));
                    return;
                }
            }
        }
        let _ = sender.send(Ok(output));
    });

    let output = receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("the fixture prints its working directories")
        .expect("the fixture output is readable");
    child.wait().expect("the fixture exits");

    assert!(output.contains(&expected_env), "{output:?}");
    assert!(output.contains(&expected_cwd), "{output:?}");
}

#[cfg(unix)]
#[test]
fn queued_native_cli_is_spawned_with_the_visible_pane_attached() {
    let (dir, executable, repo) = native_cli_fixture(
        "printf 'native:%s\\n' \"$PWD\"; IFS= read -r line; printf 'echo:%s\\n' \"$line\"",
    );
    let sessions = Sessions::default();
    let held = seat();
    queue_native_cli_in(
        &sessions,
        repo.clone(),
        "codex".into(),
        "Codex".into(),
        executable,
        held.clone(),
    )
    .expect("the native CLI request is queued");
    let (channel, receiver) = output_channel();

    let label = open_terminal(
        &sessions,
        repo.clone(),
        120,
        30,
        1,
        Some("codex".into()),
        channel,
    )
    .expect("the queued native CLI opens");
    assert_eq!(held.state(), (true, false), "started, and held while it runs");

    assert_eq!(label.provider.as_deref(), Some("Codex"));
    let marker = format!("native:{repo}");
    assert!(receive_until(&receiver, &marker).contains(&marker));
    sessions
        .with(&repo, |session| session.input.send(b"ping\n".to_vec()))
        .expect("the native CLI session accepts input");
    assert!(receive_until(&receiver, "echo:ping").contains("echo:ping"));
    assert!(matches!(
        sessions
            .0
            .lock()
            .expect("the fixture registry is usable")
            .live
            .get(&repo)
            .map(|session| &session.kind),
        Some(SessionKind::NativeCli { provider_id, .. }) if provider_id == "codex"
    ));

    stop_fixture_session(&sessions, &repo, &dir);
    assert_eq!(held.state(), (true, true), "let go once it was stopped");
}

#[cfg(unix)]
#[test]
fn an_immediate_native_cli_exit_is_shown_instead_of_replaced_by_a_shell() {
    let (dir, executable, repo) =
        native_cli_fixture("printf 'native failed in %s\\n' \"$PWD\"; exit 17");
    let sessions = Sessions::default();
    let held = seat();
    queue_native_cli_in(
        &sessions,
        repo.clone(),
        "claude".into(),
        "Claude Code".into(),
        executable,
        held.clone(),
    )
    .expect("the native CLI request is queued");
    let (channel, receiver) = output_channel();

    let label = open_terminal(
        &sessions,
        repo.clone(),
        120,
        30,
        1,
        Some("claude".into()),
        channel,
    )
    .expect("spawning the short-lived native CLI succeeds");

    assert_eq!(label.provider.as_deref(), Some("Claude Code"));
    let output = receive_until_exit(&receiver);
    assert!(
        output.contains(&format!("native failed in {repo}")),
        "{output:?}"
    );

    assert_eq!(held.state(), (true, true), "the ended process lets go of the seat");
    let (reattached_channel, reattached_receiver) = output_channel();
    let reattached_label = open_terminal(
        &sessions,
        repo.clone(),
        100,
        20,
        1,
        Some("claude".into()),
        reattached_channel,
    )
    .expect("the exited native CLI remains attachable");
    assert_eq!(reattached_label.provider.as_deref(), Some("Claude Code"));
    let replay = receive_until_exit(&reattached_receiver);
    assert!(
        replay.contains(&format!("native failed in {repo}")),
        "{replay:?}"
    );
    assert!(matches!(
        sessions
            .0
            .lock()
            .expect("the fixture registry is usable")
            .live
            .get(&repo)
            .map(|session| &session.kind),
        Some(SessionKind::NativeCli { provider_id, .. }) if provider_id == "claude"
    ));

    stop_fixture_session(&sessions, &repo, &dir);
}

#[cfg(unix)]
#[test]
fn a_failed_native_cli_spawn_keeps_the_existing_session_and_lets_go_of_its_own_seat() {
    let (old_dir, old_executable, repo) = native_cli_fixture(
        "printf 'old native cli\n'; IFS= read -r line; printf 'old:%s\n' \"$line\"",
    );
    let (failed_dir, failed_executable, _) = native_cli_fixture("printf 'must not run\\n'");
    let mut permissions = std::fs::metadata(&failed_executable)
        .expect("the failed executable has metadata")
        .permissions();
    permissions.set_mode(0o600);
    std::fs::set_permissions(&failed_executable, permissions)
        .expect("the failed executable can be made non-executable");

    let sessions = Sessions::default();
    let (old_seat, failed_seat) = (seat(), seat());
    queue_native_cli_in(
        &sessions,
        repo.clone(),
        "codex".into(),
        "Codex".into(),
        old_executable,
        old_seat.clone(),
    )
    .expect("the original native CLI request is queued");
    let (old_channel, old_receiver) = output_channel();
    let old_handle = open_terminal(
        &sessions,
        repo.clone(),
        120,
        30,
        1,
        Some("codex".into()),
        old_channel,
    )
    .expect("the original native CLI opens");
    assert!(receive_until(&old_receiver, "old native cli").contains("old native cli"));

    queue_native_cli_in(
        &sessions,
        repo.clone(),
        "claude".into(),
        "Claude Code".into(),
        failed_executable,
        failed_seat.clone(),
    )
    .expect("the replacement request is queued");
    let (replacement_channel, _replacement_receiver) = output_channel();
    let error = open_terminal(
        &sessions,
        repo.clone(),
        120,
        30,
        2,
        Some("claude".into()),
        replacement_channel,
    )
    .expect_err("a non-executable provider must fail at spawn");
    assert!(error.contains("Couldn't start Claude Code"), "{error}");
    assert!(matches!(
        sessions
            .0
            .lock()
            .expect("the fixture registry is usable")
            .live
            .get(&repo)
            .map(|session| &session.kind),
        Some(SessionKind::NativeCli { provider_id, .. }) if provider_id == "codex"
    ));
    assert!(!sessions
        .0
        .lock()
        .expect("the fixture registry is usable")
        .pending_native_cli
        .contains_key(&repo));
    assert_eq!(old_seat.state(), (true, false), "the running CLI keeps its seat");
    assert_eq!(Arc::strong_count(&failed_seat), 1, "nothing holds the failed launch's seat");

    let adapter = TerminalAdapter { sessions };
    adapter.write(&old_handle, "wrong\n".into());
    assert!(!adapter.close(&old_handle));
    let (sink, output) = output_channel();
    assert!(adapter
        .open(repo.clone(), 120, 30, 2, None, output_channel().0)
        .is_err());
    let resume = adapter.recover(&repo, 2).unwrap();
    assert_eq!(resume.native.unwrap().0, "codex");
    let restored = adapter
        .open(
            repo.clone(),
            120,
            30,
            resume.number,
            Some("codex".into()),
            sink,
        )
        .unwrap();
    adapter.write(&restored, "marker\n".into());
    assert!(!receive_until(&output, "old:marker").contains("wrong"));
    stop_fixture_session(&adapter.sessions, &repo, &old_dir);
    std::fs::remove_dir_all(failed_dir).expect("the failed fixture directory is removed");
}

/// A native CLI whose foreground process never reads stdin, so the PTY input queue fills.
#[cfg(unix)]
fn open_unread_native_cli(
    adapter: &TerminalAdapter,
) -> (PathBuf, TerminalHandle, std::sync::mpsc::Receiver<String>) {
    let (dir, executable, repo) = native_cli_fixture("printf 'sleeping\\n'; exec sleep 30");
    adapter
        .queue_native_cli(
            repo.clone(),
            "codex".into(),
            "Codex".into(),
            executable,
            seat(),
        )
        .expect("the native CLI request is queued");
    let (channel, receiver) = output_channel();
    let handle = adapter
        .open(repo.clone(), 120, 30, 1, Some("codex".into()), channel)
        .expect("the sleeping native CLI opens");
    assert!(receive_until(&receiver, "sleeping").contains("sleeping"));
    (dir, handle, receiver)
}

#[cfg(unix)]
fn within_two_seconds(what: &str, action: impl FnOnce() + Send + 'static) {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        action();
        let _ = done.send(());
    });
    finished
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap_or_else(|_| panic!("{what} blocked"));
}

#[cfg(unix)]
#[test]
fn a_paste_the_program_does_not_read_returns_and_close_still_works() {
    let adapter = Arc::new(TerminalAdapter::default());
    let (dir, repo, _receiver) = open_unread_native_cli(&adapter);
    let probe = adapter
        .sessions
        .with(&repo.repo, |session| session.input.probe())
        .expect("the session is live");

    // Once a complete line waits unread, macOS stops accepting master writes after about 1 KB.
    let paste = format!("{}\n", "x".repeat(1023)).repeat(64);
    for _ in 0..2 {
        let (writer, repo, paste) = (Arc::clone(&adapter), repo.clone(), paste.clone());
        within_two_seconds("term_write", move || writer.write(&repo, paste));
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    let (queued, exited) = probe();
    assert!(
        queued > 64 * 1024 && !exited,
        "the writer is parked in a write: {queued} bytes queued, exited {exited}"
    );

    let (closer, closed_repo) = (Arc::clone(&adapter), repo.clone());
    within_two_seconds("term_close", move || {
        assert!(closer.close(&closed_repo));
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !probe().1 {
        assert!(
            std::time::Instant::now() < deadline,
            "closing the PTY must release the parked writer"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::fs::remove_dir_all(dir).expect("the fixture directory is removed");
}

#[cfg(unix)]
#[test]
fn input_past_the_queue_bound_is_refused_with_one_visible_notice() {
    let adapter = TerminalAdapter::default();
    let (dir, repo, receiver) = open_unread_native_cli(&adapter);

    adapter.write(&repo, format!("{}\n", "y".repeat(1023)).repeat(2048));
    adapter.write(&repo, "refused".into());
    adapter.write(&repo, "refused too".into());
    let output = receive_until(&receiver, "GitDash discarded typed input");
    std::thread::sleep(std::time::Duration::from_millis(200));
    let later: String = receiver.try_iter().collect();
    assert_eq!(
        format!("{output}{later}")
            .matches("GitDash discarded typed input")
            .count(),
        1
    );

    adapter.close(&repo);
    std::fs::remove_dir_all(dir).expect("the fixture directory is removed");
}

#[test]
fn each_read_shows_everything_but_an_incomplete_trailing_character() {
    // Each read's bytes, paired with the text that read must show.
    type Reads<'a> = &'a [(&'a [u8], &'a str)];
    let invalid_run = [0xFF; 4096];
    let replaced_run = "\u{FFFD}".repeat(invalid_run.len());
    let cases: &[(&str, Reads<'_>)] = &[
        ("plain ASCII", &[(b"echo ok\r\n", "echo ok\r\n")]),
        (
            "a multibyte character split across two reads",
            &[
                (b"ok \xF0\x9F", "ok "),
                (b"\x98\x80 done", "\u{1F600} done"),
            ],
        ),
        (
            "an invalid byte at the head",
            &[(b"\xFFrest", "\u{FFFD}rest"), (b"more", "more")],
        ),
        (
            "an invalid byte mid-chunk",
            &[(b"ab\xFFcd", "ab\u{FFFD}cd"), (b"ef", "ef")],
        ),
        (
            "an incomplete sequence at the end followed by its completion",
            &[(b"x\xE2", "x"), (b"\x82", ""), (b"\xACy", "\u{20AC}y")],
        ),
        (
            "an incomplete sequence the next read breaks",
            &[(b"x\xE2\x82", "x"), (b"y", "\u{FFFD}y")],
        ),
        (
            "a long run of invalid bytes",
            &[
                (&invalid_run, &replaced_run),
                (&invalid_run, &replaced_run),
                (&invalid_run, &replaced_run),
            ],
        ),
    ];
    for &(label, reads) in cases {
        let mut carry = Vec::new();
        for (index, &(bytes, expected)) in reads.iter().enumerate() {
            let (text, rest) = decode_output(&carry, bytes);
            carry = rest;
            assert!(
                carry.len() <= 3,
                "{label}: read {index} carries {} bytes",
                carry.len()
            );
            assert_eq!(text, expected, "{label}: read {index}");
        }
        assert!(
            carry.is_empty(),
            "{label}: bytes carried past the last read"
        );
    }
}

#[cfg(windows)]
#[test]
fn windows_batch_wrapper_keeps_the_executable_out_of_powershell_source() {
    let shell = Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe");
    let executable = Path::new("C:\\agent '\";&|$()`\nclaude.cmd");
    let command = powershell_native_cli_command(shell, executable);

    assert_eq!(command.get_argv()[0], shell.as_os_str());
    assert_eq!(command.get_argv()[1], OsStr::new("-NoLogo"));
    assert_eq!(command.get_argv()[2], OsStr::new("-NoProfile"));
    assert_eq!(command.get_argv()[3], OsStr::new("-Command"));
    assert_eq!(
        command.get_argv()[4],
        OsStr::new(POWERSHELL_NATIVE_CLI_SCRIPT)
    );
    assert_eq!(
        command.get_env("GITDASH_NATIVE_CLI_EXE"),
        Some(executable.as_os_str())
    );
    assert!(!POWERSHELL_NATIVE_CLI_SCRIPT.contains(&executable.to_string_lossy().to_string()));
}

#[test]
fn relative_native_cli_paths_are_locked_to_the_process_directory() {
    let cwd = std::env::current_dir().expect("the test process has a directory");
    assert_eq!(
        absolute_from_process(
            PathBuf::from("relative/native-cli"),
            "native CLI executable"
        )
        .expect("a relative path can be resolved"),
        cwd.join("relative/native-cli")
    );
    assert_eq!(
        absolute_from_process(cwd.join("absolute/native-cli"), "native CLI executable")
            .expect("an absolute path stays absolute"),
        cwd.join("absolute/native-cli")
    );
}

#[test]
fn a_closed_reader_makes_the_session_stale_without_polling_the_child() {
    assert!(
        !session_is_reusable(true, || panic!("a closed reader is already decisive"))
            .expect("the closed-reader state is valid")
    );
}

#[test]
fn an_exited_child_makes_the_session_stale() {
    let exited = portable_pty::ExitStatus::with_exit_code(0);
    assert!(!session_is_reusable(false, || Ok(Some(exited)))
        .expect("the child status should be readable"));
}

#[test]
fn a_running_child_can_be_reattached() {
    assert!(session_is_reusable(false, || Ok(None)).expect("the child status should be readable"));
}

#[test]
fn a_child_status_error_is_reported() {
    let error = session_is_reusable(false, || Err(std::io::Error::other("status unavailable")))
        .expect_err("a failed liveness check must not be treated as a reusable session");
    assert!(error.contains("status unavailable"));
}

#[cfg(not(windows))]
#[test]
fn a_utf8_locale_is_added_only_where_none_was_set() {
    // What the environment holds, and the LANG the session should then see.
    type Case<'a> = (&'a str, Option<(&'a str, &'a str)>, Option<&'a str>);
    let cases: &[Case<'_>] = &[
        ("nothing set", None, super::shell::utf8_locale(false)),
        (
            "LANG set",
            Some(("LANG", "de_DE.UTF-8")),
            Some("de_DE.UTF-8"),
        ),
        ("LC_ALL set", Some(("LC_ALL", "ja_JP.UTF-8")), None),
        ("LC_CTYPE set", Some(("LC_CTYPE", "UTF-8")), None),
        (
            "LANG empty",
            Some(("LANG", "")),
            super::shell::utf8_locale(false),
        ),
    ];
    for &(label, set, expected) in cases {
        let mut command = CommandBuilder::new("/bin/sh");
        command.env_clear();
        if let Some((name, value)) = set {
            command.env(name, value);
        }
        super::shell::set_utf8_locale(&mut command);
        assert_eq!(
            command
                .get_env("LANG")
                .and_then(OsStr::to_str)
                .filter(|v| !v.is_empty()),
            expected,
            "{label}"
        );
    }
    assert!(super::shell::utf8_locale(false).is_some_and(|locale| locale.ends_with("UTF-8")));
}

#[cfg(unix)]
#[test]
fn a_stale_attachment_cannot_type_resize_detach_or_end_the_next_one() {
    let adapter = TerminalAdapter::default();
    let (dir, executable, repo) = native_cli_fixture("echo ready; read line; echo received:$line");
    adapter
        .queue_native_cli(
            repo.clone(),
            "codex".into(),
            "Codex".into(),
            executable,
            seat(),
        )
        .unwrap();
    let (sink, output) = output_channel();
    let old = adapter
        .open(repo.clone(), 80, 30, 1, Some("codex".into()), sink)
        .unwrap();
    receive_until(&output, "ready");
    let (sink, output) = output_channel();
    let new = adapter
        .open(repo.clone(), 90, 30, 1, Some("codex".into()), sink)
        .unwrap();
    assert_eq!(old.session, new.session);
    assert_ne!(old.generation, new.generation);
    adapter.write(&old, "wrong\n".into());
    adapter.resize(&old, 100, 30);
    adapter.detach(&old);
    assert!(!adapter.close(&old));
    assert!(adapter
        .open(
            repo.clone(),
            80,
            24,
            0,
            Some("codex".into()),
            output_channel().0
        )
        .is_err());
    assert!(adapter
        .open(repo.clone(), 80, 24, 1, None, output_channel().0)
        .is_err());
    adapter.write(&new, "right\n".into());
    let replay = receive_until(&output, "received:right");
    assert!(!replay.contains("wrong"));
    assert!(adapter.close(&new));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_failed_cli_cannot_type_in_a_retained_shell() {
    // Use a controlled shell, with no startup files or user history.
    let (dir, executable, repo) = native_cli_fixture("exit 1");
    let adapter = TerminalAdapter::default();
    let mut command = CommandBuilder::new("/bin/sh");
    command.args(["-c", "echo ready; read line; echo shell:$line"]);
    command.cwd(&dir);
    let (sink, output) = output_channel();
    let mut shell = pty::spawn(SessionKind::Shell, command, 80, 24, sink, None).unwrap();
    let old = shell.bind(&repo);
    adapter
        .sessions
        .0
        .lock()
        .unwrap()
        .live
        .insert(repo.clone(), shell);
    receive_until(&output, "ready");
    adapter
        .queue_native_cli(
            repo.clone(),
            "test".into(),
            "Test".into(),
            executable.clone(),
            seat(),
        )
        .unwrap();
    adapter.write(&old, "wrong-before-open\n".into());
    assert!(!adapter.close(&old));
    std::fs::remove_file(executable).unwrap();
    let (sink, _) = output_channel();
    assert!(adapter
        .open(repo.clone(), 80, 24, 1, Some("test".into()), sink)
        .is_err());
    adapter.write(&old, "wrong\n".into());
    assert!(!adapter.close(&old));
    let (sink, output) = output_channel();
    let resume = adapter.recover(&repo, 1).unwrap();
    assert!(resume.native.is_none());
    let shell = adapter
        .open(repo, 80, 24, resume.number, None, sink)
        .unwrap();
    assert_eq!(old.session, shell.session);
    assert_ne!(old.generation, shell.generation);
    adapter.write(&shell, "right\n".into());
    let replay = receive_until_exit(&output);
    assert!(
        replay.contains("shell:right") && !replay.contains("wrong"),
        "{replay}"
    );
    assert!(adapter.close(&shell));
    std::fs::remove_dir_all(dir).unwrap();
}
