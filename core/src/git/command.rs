//! Starting git processes: one shared environment, two waiting strategies.

use super::output::{Out, RawOut};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// The exit code returned on timeout, following GNU timeout's convention
pub(super) const TIMED_OUT: i32 = 124;

pub enum PreflightError {
    Unusable(String),
    Unavailable(std::io::Error),
}

pub fn preflight() -> Result<(), PreflightError> {
    // Traced like every other invocation, with an empty directory since it belongs to no
    // repository: this is the one git command that runs on every single engine start, and
    // a log claiming to hold "every git invocation" cannot quietly omit it.
    let started = Instant::now();
    let args = ["--version"];
    match Command::new("git").arg("--version").output() {
        Ok(out) if out.status.success() => {
            trace(Path::new(""), &args, 0, started, "");
            Ok(())
        }
        Ok(out) => {
            let reason = String::from_utf8_lossy(&out.stderr).trim().to_string();
            trace(
                Path::new(""),
                &args,
                out.status.code().unwrap_or(-1),
                started,
                &reason,
            );
            Err(PreflightError::Unusable(reason))
        }
        Err(error) => {
            trace(Path::new(""), &args, -1, started, &error.to_string());
            Err(PreflightError::Unavailable(error))
        }
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn fchdir(fd: i32) -> i32;
    fn setpgid(pid: i32, pgid: i32) -> i32;
    fn kill(pid: i32, sig: i32) -> i32;
    fn signal(sig: i32, handler: usize) -> usize;
    fn raise(sig: i32) -> i32;
}

/// A repository directory held by identity rather than re-resolved by pathname.
///
/// Working-tree discard uses this capability so its Git plumbing stays attached to the same
/// opened repository as its direct work-tree writes when an ancestor is concurrently renamed.
/// Platforms without `fchdir` support fail while acquiring it.
pub(crate) struct PinnedGitDirectory {
    display_path: PathBuf,
    #[cfg(unix)]
    directory: File,
}

impl PinnedGitDirectory {
    #[cfg(unix)]
    /// Wrap an already-open repository directory without resolving `path` again.
    ///
    /// The caller must acquire `directory` through the feature's no-follow root-opening policy;
    /// `path` is retained only for diagnostics and tracing.
    pub(crate) fn from_open_directory(path: &Path, directory: File) -> Self {
        Self {
            display_path: path.to_path_buf(),
            directory,
        }
    }

    pub(crate) fn display_path(&self) -> &Path {
        &self.display_path
    }

    #[cfg(unix)]
    pub(crate) fn directory(&self) -> &File {
        &self.directory
    }
}

pub(crate) trait GitCommandDirectory {
    fn display_path(&self) -> &Path;
    fn configure_location(&self, command: &mut Command);
}

impl GitCommandDirectory for Path {
    fn display_path(&self) -> &Path {
        self
    }

    fn configure_location(&self, command: &mut Command) {
        command.arg("-C").arg(self);
    }
}

impl GitCommandDirectory for PathBuf {
    fn display_path(&self) -> &Path {
        self.as_path()
    }

    fn configure_location(&self, command: &mut Command) {
        self.as_path().configure_location(command);
    }
}

impl GitCommandDirectory for PinnedGitDirectory {
    fn display_path(&self) -> &Path {
        self.display_path()
    }

    #[cfg(unix)]
    fn configure_location(&self, command: &mut Command) {
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;

        command.arg("-C").arg(".");
        let directory_fd = self.directory.as_raw_fd();
        // `fchdir` is async-signal-safe. The opened descriptor remains alive in the parent
        // through spawn, and the child keeps the directory as cwd after close-on-exec.
        unsafe {
            command.pre_exec(move || {
                if fchdir(directory_fd) == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            });
        }
    }

    #[cfg(not(unix))]
    fn configure_location(&self, command: &mut Command) {
        let _ = self;
        command.arg("--gitdash-pinned-repository-unavailable");
    }
}

/// The child process groups currently running.
///
/// Putting git into its own process group is what lets a timeout kill grandchildren
/// along with it, and the price is that they no longer belong to the terminal's
/// foreground process group — Ctrl-C only lands on gitdash itself, and the push that was
/// meant to be interrupted quietly finishes in the background. So the signal has to be
/// forwarded by hand.
///
/// The array plus atomics is forced by the constraints on signal handlers: no locking
/// and no allocation inside one. 64 slots is far beyond the scale of --net-jobs; if they
/// ever do fill up, that child simply misses out on forwarding and is still killed on
/// timeout as usual.
#[cfg(unix)]
mod tracked {
    use super::{kill, raise, signal};
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::Once;

    const SLOTS: usize = 64;
    static LIVE: [AtomicI32; SLOTS] = [const { AtomicI32::new(0) }; SLOTS];
    static INSTALL: Once = Once::new();

    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;
    const SIG_DFL: usize = 0;

    extern "C" fn on_signal(sig: i32) {
        // Only async-signal-safe work here: atomic loads plus kill
        for slot in LIVE.iter() {
            let pgid = slot.load(Ordering::Relaxed);
            if pgid > 0 {
                unsafe { kill(-pgid, 9) };
            }
        }
        // Restore the default disposition and re-raise, so the exit status really is
        // "killed by this signal" and the calling shell and CI can recognise it
        unsafe {
            signal(sig, SIG_DFL);
            raise(sig);
        }
    }

    fn install() {
        INSTALL.call_once(|| unsafe {
            signal(SIGINT, on_signal as *const () as usize);
            signal(SIGTERM, on_signal as *const () as usize);
        });
    }

    /// Record a child process group and return its slot. None = slots full, no forwarding.
    pub fn register(pid: i32) -> Option<usize> {
        install();
        LIVE.iter().position(|s| {
            s.compare_exchange(0, pid, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        })
    }

    pub fn release(slot: Option<usize>) {
        if let Some(i) = slot {
            LIVE[i].store(0, Ordering::Release);
        }
    }
}

/// Whether every git invocation is written to stderr as it finishes.
///
/// Off by default and global, because the alternative is threading a flag through every
/// query and command in the crate for something that is a diagnostic, not behaviour. The
/// interface turns it on for one run at a time — the log pane's own switch — so a scan of
/// three hundred repositories does not pay for lines nobody asked to read.
static TRACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_trace(on: bool) {
    TRACE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// One finished invocation, in the shape the interface's log pane parses:
/// `[git] <ms>ms <exit> <dir> -- <args>`.
///
/// stderr rather than stdout: stdout carries the JSON contract, and a diagnostic that can
/// corrupt the thing it is diagnosing is worse than no diagnostic. Failures are traced
/// with their reason so the log answers "why" without a second run.
fn trace(dir: &Path, args: &[&str], code: i32, started: Instant, reason: &str) {
    if !TRACE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let ms = started.elapsed().as_millis();
    let detail = if reason.trim().is_empty() {
        String::new()
    } else {
        format!(
            "  — {}",
            sanitize_trace_reason(reason.trim().lines().next().unwrap_or_default(), args)
        )
    };
    eprintln!(
        "[git] {ms}ms {code} {} -- git {}{detail}",
        dir.display(),
        format_trace_arguments(args)
    );
}

fn format_trace_arguments(args: &[&str]) -> String {
    let mut hide_next = false;
    let mut rendered = Vec::with_capacity(args.len());
    for (index, argument) in args.iter().enumerate() {
        if hide_next {
            rendered.push("<redacted>".to_string());
            hide_next = false;
        } else if sensitive_value_flag(argument) {
            rendered.push((*argument).to_string());
            hide_next = true;
        } else if sensitive_flag_assignment(argument).is_some() {
            rendered.push(format!(
                "{}=<redacted>",
                sensitive_flag_assignment(argument).unwrap_or_default()
            ));
        } else if remote_endpoint_argument(args, index) || sensitive_trace_value(argument) {
            rendered.push("<redacted>".to_string());
        } else {
            rendered.push((*argument).to_string());
        }
    }
    rendered.join(" ")
}

fn sensitive_value_flag(argument: &str) -> bool {
    matches!(
        argument,
        "--remote-url"
            | "--confirm-discard"
            | "--undo-discard"
            | "--drop-discard-recovery"
            | "--expected-recovery-oid"
            | "--password"
            | "--token"
            | "--authorization"
    )
}

fn sensitive_flag_assignment(argument: &str) -> Option<&str> {
    let (flag, _) = argument.split_once('=')?;
    sensitive_value_flag(flag).then_some(flag)
}

fn remote_endpoint_argument(args: &[&str], index: usize) -> bool {
    if args.starts_with(&["remote", "add"]) {
        return index + 1 == args.len();
    }
    if !matches!(
        args.first(),
        Some(&"ls-remote") | Some(&"push") | Some(&"clone")
    ) {
        return false;
    }
    args.iter()
        .position(|argument| *argument == "--")
        .is_some_and(|separator| index == separator + 1)
}

fn sensitive_trace_value(argument: &str) -> bool {
    argument.starts_with("discard-v1:")
        || argument.starts_with("undo-v1:")
        || argument.contains("://")
        || argument.starts_with("ext::")
        || (argument.contains('@') && argument.contains(':'))
}

fn sanitize_trace_reason(reason: &str, args: &[&str]) -> String {
    let generic = reason
        .split_ascii_whitespace()
        .map(|word| {
            let trimmed = word.trim_matches(['\'', '"', '(', ')', '[', ']', ',', ';']);
            if sensitive_trace_value(trimmed) {
                "<redacted>"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    args.iter()
        .enumerate()
        .filter(|(index, argument)| {
            remote_endpoint_argument(args, *index)
                && (sensitive_trace_value(argument)
                    || argument.contains(['/', '\\'])
                    || argument.starts_with('.'))
        })
        .fold(generic, |text, (_, endpoint)| {
            super::redaction::scrub_remote_endpoint(&text, endpoint, "<redacted>")
        })
}

#[cfg(test)]
mod trace_tests {
    use super::{format_trace_arguments, sanitize_trace_reason};

    #[test]
    fn sensitive_trace_values_are_redacted_without_mutating_execution_arguments() {
        let args = [
            "--remote-url",
            "https://user:secret@example.invalid/owner/repo.git",
            "--confirm-discard=discard-v1:secret",
            "--undo-discard",
            "private-recovery-id",
            "--expected-recovery-oid",
            "0123456789abcdef",
            "refs/heads/main",
        ];
        let original = args;

        let rendered = format_trace_arguments(&args);

        assert_eq!(
            args, original,
            "trace formatting must not rewrite execution argv"
        );
        assert_eq!(
            rendered,
            "--remote-url <redacted> --confirm-discard=<redacted> --undo-discard <redacted> --expected-recovery-oid <redacted> refs/heads/main"
        );
        assert!(!rendered.contains("secret"));
        assert!(!rendered.contains("example.invalid"));
        assert!(!rendered.contains("private-recovery-id"));
        assert!(!rendered.contains("0123456789abcdef"));
    }

    #[test]
    fn direct_remote_endpoints_and_failure_echoes_are_redacted() {
        assert_eq!(
            format_trace_arguments(&[
                "ls-remote",
                "--heads",
                "--",
                "/private/remote.git",
                "refs/heads/main"
            ]),
            "ls-remote --heads -- <redacted> refs/heads/main"
        );
        assert_eq!(
            format_trace_arguments(&[
                "remote",
                "add",
                "--",
                "origin",
                "git@example.invalid:owner/private.git"
            ]),
            "remote add -- origin <redacted>"
        );
        let reason = sanitize_trace_reason(
            "fatal: unable to access 'https://user:secret@example.invalid/private.git': denied",
            &[
                "ls-remote",
                "--",
                "https://user:secret@example.invalid/private.git",
            ],
        );
        assert_eq!(reason, "fatal: unable to access <redacted> denied");
        assert!(!reason.contains("secret"));

        let file_reason = sanitize_trace_reason(
            "fatal: '/tmp/gitdash review-secret/repo.git' does not appear to be a git repository",
            &[
                "ls-remote",
                "--refs",
                "--",
                "file:///tmp/gitdash%20review-secret/repo.git",
            ],
        );
        assert!(!file_reason.contains("review-secret"), "{file_reason}");
        assert!(file_reason.contains("<redacted>"), "{file_reason}");
    }
}

/// The variables `git rev-parse --local-env-vars` lists on Git 2.54, less the two `command`
/// extends on purpose (`GIT_CONFIG_PARAMETERS`, `GIT_CONFIG_COUNT`).
///
/// Each one names a repository, index or object store outright, so it beats `-C`. Git exports
/// them to hooks (`commit -a` points `GIT_INDEX_FILE` at its temporary index), and a GitDash
/// started from a hook, a `rebase -x` step or a shell that inherited them would otherwise read
/// and write that repository instead of the one it was asked about. Identity and date variables
/// (`GIT_AUTHOR_*`, `GIT_COMMITTER_*`) are not on the list and stay inherited: setting them is
/// how some users choose who they commit as.
const REPOSITORY_LOCAL_ENV: [&str; 13] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

fn command<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    extra_config: &[(&str, &str)],
    args: &[&str],
) -> Command {
    let mut c = Command::new("git");
    dir.configure_location(&mut c);
    // Removed here, before anything else touches the environment, so that a caller setting
    // one of them deliberately afterwards (the temporary-index runners) still wins.
    for name in REPOSITORY_LOCAL_ENV {
        c.env_remove(name);
    }

    // fsmonitor: spins up a resident daemon per repository. Scanning a few hundred repos
    // means a few hundred processes, and the benefit (faster status) nowhere near covers
    // the cost, so turn it off outright.
    // quotePath: with it off, non-ASCII filenames and ones containing spaces come out
    // verbatim instead of turning into \347\213\254.
    // gc.auto: a scan runs hundreds of read-only commands, and any of them may decide this
    // is the moment to repack. That turns a listing into minutes of disk work on somebody
    // else's schedule — and gc is not this tool's job.
    // maintenance.auto: newer git repacks after a commit or fetch under this switch and no longer
    // asks gc.auto. It does so in the background, where it can remove an object folder that the
    // next `git add` is writing into, which then fails with "Invalid argument".
    // http.lowSpeed*: a transfer that has effectively died but keeps its socket open would
    // otherwise sit there until the per-repository timeout fires, holding one of the few
    // network slots and the single-instance lock with it. Under 1 KB/s for 30 seconds is
    // not a slow connection, it is a dead one.
    //
    // Every one of these has to come **before** the subcommand: `git -c k=v status` is
    // configuration, `git status -c k=v` is an argument to status, and status has no such
    // flag.
    c.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.quotePath=false",
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
        "-c",
        "http.lowSpeedLimit=1000",
        "-c",
        "http.lowSpeedTime=30",
    ]);

    // GitDash answers Git's credential lookups from its own store rather than the operating
    // system's helper chain. This goes in front of the caller's entries so that a feature
    // overriding one of these keys still has the last word (see git::credentials).
    let credentials = crate::git::credentials::config();
    let injected: Vec<(&str, &str)> = credentials
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .chain(extra_config.iter().copied())
        .collect();

    if !injected.is_empty() {
        // GIT_CONFIG_KEY_n and GIT_CONFIG_VALUE_n keep the two halves separate. Joining
        // them as `-c key=value` is ambiguous when the key itself contains `=`, which is
        // legal in a branch name. Append after inherited command-scope entries so the
        // caller's narrow override has the final value.
        //
        // The credential helper rides this path rather than `-c` for a second reason: an
        // environment variable is not in `argv`, so it stays out of process listings and out
        // of the trace formatter's reach.
        let inherited = match std::env::var_os("GIT_CONFIG_COUNT") {
            None => Some(0),
            Some(value) => value.to_str().and_then(|value| value.parse::<usize>().ok()),
        };
        if let Some((inherited, total)) = inherited.and_then(|inherited| {
            inherited
                .checked_add(injected.len())
                .map(|total| (inherited, total))
        }) {
            c.env("GIT_CONFIG_COUNT", total.to_string());
            for (offset, (key, value)) in injected.iter().enumerate() {
                let index = inherited + offset;
                c.env(format!("GIT_CONFIG_KEY_{index}"), key);
                c.env(format!("GIT_CONFIG_VALUE_{index}"), value);
            }
        } else {
            // Preserve failure rather than run without a safety-critical override.
            c.env("GIT_CONFIG_COUNT", "invalid");
        }
    }
    c.args(args);

    // Block off every path that could stall waiting for input — this is a batch tool, and
    // one repo hanging means the whole batch hangs
    c.env("GIT_TERMINAL_PROMPT", "0");
    // The environment variable, not `core.editor`: git resolves GIT_EDITOR first, so a
    // user with `export GIT_EDITOR=vim` in their profile would have `merge --continue`
    // spawn vim as a child of an engine with no terminal, and it would sit there until the
    // timeout killed it mid-commit. `true` exits successfully having written nothing, so
    // git keeps the message it already prepared. No git command here ever wants an editor.
    c.env("GIT_EDITOR", "true");
    c.env("LC_ALL", "C"); // keeps git's output stably parseable

    // Read-only commands still take index.lock to refresh stat information, and a scan runs
    // them across every repository at once. If one is open in an editor doing the same, both
    // fail on the lock — for a query neither of them needed to write anything for.
    c.env("GIT_OPTIONAL_LOCKS", "0");

    #[cfg(unix)]
    {
        c.env("GIT_ASKPASS", "/usr/bin/true");
        c.env("SSH_ASKPASS", "/usr/bin/true");
        // Without this ssh consults SSH_ASKPASS only when it has no terminal *and* DISPLAY is
        // set, so from a shell it would still stop to ask on /dev/tty. Network commands carry
        // BatchMode as well (`remote_ssh_command`); a local query does not, and one in a
        // partial clone can start a fetch of its own, with no timeout to end the wait.
        c.env("SSH_ASKPASS_REQUIRE", "force");
    }
    #[cfg(windows)]
    {
        // The Windows equivalent is heading off the Git Credential Manager popup
        c.env("GCM_INTERACTIVE", "Never");
    }

    c.stdin(Stdio::null());
    c
}

/// Use this for local queries: no timeout, a single output() call, no extra threads.
/// One scan fires hundreds or thousands of these, so the thread creation saved is real.
pub fn run<D: GitCommandDirectory + ?Sized>(dir: &D, args: &[&str]) -> Out {
    run_with_config(dir, &[], args)
}

/// Run a local command with additional command-scope Git configuration.
pub fn run_with_config<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    extra_config: &[(&str, &str)],
    args: &[&str],
) -> Out {
    let started = Instant::now();
    let out = match command(dir, extra_config, args).output() {
        Ok(o) => Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
            timed_out: false,
        },
        Err(e) => Out::spawn_failed(e),
    };
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() { "" } else { &out.stderr },
    );
    out
}

/// Run a configured local query while consuming stdout in fixed-size chunks.
///
/// Diff previews use this path: a generated file can emit a patch far larger than the body
/// the caller intends to keep. Stderr is drained concurrently so either pipe can fill without
/// deadlocking the child; the consumer must keep only its own explicitly bounded state.
pub fn run_stdout_chunks_with_config<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    extra_config: &[(&str, &str)],
    args: &[&str],
    mut consume: impl FnMut(&[u8]),
) -> Out {
    let started = Instant::now();
    let mut cmd = command(dir, extra_config, args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            let out = Out::spawn_failed(error);
            trace(dir.display_path(), args, out.code, started, &out.stderr);
            return out;
        }
    };

    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let stderr_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stderr) = stderr.as_mut() {
            let _ = stderr.read_to_end(&mut bytes);
        }
        bytes
    });

    let mut read_error = None;
    if let Some(stdout) = stdout.as_mut() {
        let mut chunk = [0u8; 16 * 1024];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => consume(&chunk[..read]),
                Err(error) => {
                    read_error = Some(error);
                    break;
                }
            }
        }
    } else {
        read_error = Some(std::io::Error::other("couldn't open git stdout"));
    }

    if read_error.is_some() {
        drop(stdout.take());
        let _ = child.kill();
    }

    let status = child.wait();
    let stderr = stderr_reader.join().unwrap_or_default();
    let mut out = match status {
        Ok(status) => Out {
            code: status.code().unwrap_or(-1),
            stdout: String::new(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
            timed_out: false,
        },
        Err(error) => Out::spawn_failed(error),
    };
    if let Some(error) = read_error {
        out.code = -1;
        out.stderr = format!("couldn't read git stdout: {error}");
    }
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() { "" } else { &out.stderr },
    );
    out
}

/// Run a local machine-format query without converting stdout to UTF-8.
pub fn run_raw<D: GitCommandDirectory + ?Sized>(dir: &D, args: &[&str]) -> RawOut {
    run_raw_with_config(dir, &[], args)
}

/// Run a raw local query with additional command-scope Git configuration.
pub fn run_raw_with_config<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    extra_config: &[(&str, &str)],
    args: &[&str],
) -> RawOut {
    let started = Instant::now();
    let out = raw_output(command(dir, extra_config, args).output());
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() { "" } else { &out.stderr },
    );
    out
}

/// Run a local machine-format query whose final arguments are repository-relative paths.
/// Keeping them as `PathBuf`s preserves non-UTF-8 path bytes on Unix and avoids pathspec
/// reparsing through a shell.
pub fn run_raw_with_paths<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    args: &[&str],
    paths: &[std::path::PathBuf],
) -> RawOut {
    let started = Instant::now();
    let mut cmd = command(dir, &[], args);
    cmd.args(paths);
    let out = raw_output(cmd.output());
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() { "" } else { &out.stderr },
    );
    out
}

/// Run one plumbing command against a caller-owned temporary index.
///
/// The real index remains untouched: this is for constructing immutable recovery trees before
/// a working-tree write. A dedicated entry point keeps `GIT_INDEX_FILE` out of feature code and
/// makes every Git process continue through this module's shared non-interactive environment.
pub fn run_raw_with_index<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    index: &Path,
    args: &[&str],
) -> RawOut {
    let started = Instant::now();
    let out = raw_output(index_command(dir, index, args).output());
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() { "" } else { &out.stderr },
    );
    out
}

/// Feed a byte-exact protocol to a caller-owned temporary index.
pub fn run_raw_with_index_stdin<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    index: &Path,
    args: &[&str],
    input: &[u8],
) -> RawOut {
    let cmd = index_command(dir, index, args);
    run_raw_stdin_command(dir, args, input, cmd)
}

fn index_command<D: GitCommandDirectory + ?Sized>(dir: &D, index: &Path, args: &[&str]) -> Command {
    let mut cmd = command(dir, &[], args);
    cmd.env("GIT_INDEX_FILE", index);
    cmd
}

/// Run a local machine-format query with byte-exact standard input.
///
/// The writer runs alongside output collection so a large request and its proportional
/// response cannot deadlock by filling both process pipes. This is intended for NUL-delimited
/// Git protocols whose paths cannot safely pass through UTF-8 strings.
pub fn run_raw_with_stdin<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    args: &[&str],
    input: &[u8],
) -> RawOut {
    let cmd = command(dir, &[], args);
    run_raw_stdin_command(dir, args, input, cmd)
}

/// Run a local machine-format query with an already-open file as standard input.
///
/// The descriptor, rather than a repository-relative path, determines which bytes Git reads.
/// Working-tree discard uses this after no-follow traversal has opened the exact work-tree entry.
pub fn run_raw_with_file_stdin<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    args: &[&str],
    input: File,
) -> RawOut {
    let started = Instant::now();
    let mut cmd = command(dir, &[], args);
    cmd.stdin(Stdio::from(input));
    let out = raw_output(cmd.output());
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() { "" } else { &out.stderr },
    );
    out
}

fn run_raw_stdin_command<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    args: &[&str],
    input: &[u8],
    mut cmd: Command,
) -> RawOut {
    let started = Instant::now();
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            let out = RawOut::spawn_failed(error);
            trace(dir.display_path(), args, out.code, started, &out.stderr);
            return out;
        }
    };
    let mut stdin = match child.stdin.take() {
        Some(stdin) => stdin,
        None => {
            let out = RawOut {
                code: -1,
                stdout: Vec::new(),
                stderr: "couldn't open git stdin".into(),
            };
            trace(dir.display_path(), args, out.code, started, &out.stderr);
            return out;
        }
    };

    let out = thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(input));
        let mut out = raw_output(child.wait_with_output());
        let write_result = writer.join();
        if out.ok() {
            match write_result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    out.code = -1;
                    out.stderr = format!("couldn't write git stdin: {error}");
                }
                Err(_) => {
                    out.code = -1;
                    out.stderr = "git stdin writer panicked".into();
                }
            }
        }
        out
    });
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() { "" } else { &out.stderr },
    );
    out
}

fn raw_output(result: std::io::Result<std::process::Output>) -> RawOut {
    match result {
        Ok(output) => RawOut {
            code: output.status.code().unwrap_or(-1),
            stdout: output.stdout,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        },
        Err(error) => RawOut::spawn_failed(error),
    }
}

/// The `GIT_SSH_COMMAND` a network command runs with, or `None` to leave git's own choice.
///
/// Only this runner asks, because only it starts commands that reach a remote: resolving
/// costs a `git config` process, which a scan's local queries — several per repository —
/// must not pay. The read is shared by every network command on the same directory in this
/// run. Local queries keep whatever ssh setup the user has, untouched.
fn remote_ssh_command<D: GitCommandDirectory + ?Sized>(dir: &D) -> Option<String> {
    let configured = super::ssh_command::configured_for(dir.display_path(), || {
        let out = run(
            dir,
            &[
                "config",
                "-z",
                "--get-regexp",
                super::ssh_command::CONFIG_KEYS,
            ],
        );
        // Exit 1 is "no such key"; any other failure would fail the network command too, so
        // reading it as "nothing configured" changes no outcome.
        super::ssh_command::Configured::parse(&out.stdout)
    });
    super::ssh_command::effective(&super::ssh_command::Sources::from_env(&configured))
}

/// Use this for network operations.
///
/// The old bash version polled with `sleep 1`, giving one-second timeout precision and a
/// fresh sleep process every second; here try_wait is polled every 40ms with no extra
/// process. A reader thread on each of the two pipes is mandatory: when a fetch fails git
/// can dump tens of KB to stderr, and if nobody drains it the pipe fills, the child
/// blocks forever in write and never exits, and the timeout logic degenerates into
/// "killing a process that would have finished fine".
///
/// A timeout has to kill the **entire process group**, not just git: fetch spawns
/// transport grandchildren such as ssh / git-remote-https, and they inherit the write end
/// of the pipe. Kill only git and the grandchildren carry on living, the reader threads
/// never see EOF, and `recv()` blocks until those grandchildren die on their own — in
/// practice, with a wedged network, `-t 2` took 15 seconds to return, and a whole batch
/// hung when all 8 workers hit the same bad host.
pub fn run_timeout<D: GitCommandDirectory + ?Sized>(dir: &D, args: &[&str], secs: u64) -> Out {
    run_timeout_with_config(dir, &[], args, secs)
}

/// Run a network command with additional command-scope Git configuration.
pub fn run_timeout_with_config<D: GitCommandDirectory + ?Sized>(
    dir: &D,
    extra_config: &[(&str, &str)],
    args: &[&str],
    secs: u64,
) -> Out {
    // Resolved before the clock starts: the configuration read is traced as its own process.
    let ssh = remote_ssh_command(dir);
    let started = Instant::now();
    let mut cmd = command(dir, extra_config, args);
    if let Some(ssh) = ssh {
        cmd.env("GIT_SSH_COMMAND", ssh);
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    // Make git the leader of its own process group so that kill(-pid) later takes the
    // grandchildren down with it. pre_exec runs in the child between fork and exec, where
    // only async-signal-safe calls are allowed — setpgid is one.
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            setpgid(0, 0);
            Ok(())
        });
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let failed = Out::spawn_failed(e);
            trace(
                dir.display_path(),
                args,
                failed.code,
                started,
                &failed.stderr,
            );
            return failed;
        }
    };

    // Register the process group so Ctrl-C can propagate all the way down (see tracked)
    #[cfg(unix)]
    let slot = tracked::register(child.id() as i32);

    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let (tx_o, rx_o) = mpsc::channel();
    let (tx_e, rx_e) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(h) = so.as_mut() {
            let _ = h.read_to_end(&mut buf);
        }
        let _ = tx_o.send(buf);
    });
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(h) = se.as_mut() {
            let _ = h.read_to_end(&mut buf);
        }
        let _ = tx_e.send(buf);
    });

    let deadline = Instant::now() + Duration::from_secs(secs.max(1));
    let mut timed_out = false;
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code().unwrap_or(-1),
            Ok(None) => {}
            Err(_) => break -1,
        }
        if Instant::now() >= deadline {
            // Kill the process group first (taking ssh and other grandchildren with it),
            // then kill the direct child as a backstop
            #[cfg(unix)]
            unsafe {
                kill(-(child.id() as i32), 9);
            }
            let _ = child.kill();
            let _ = child.wait();
            timed_out = true;
            break TIMED_OUT;
        }
        thread::sleep(Duration::from_millis(40));
    };

    // After a normal exit there is at most one buffer left in the pipe and it drains
    // instantly; still waiting means some stray holder of the write end is out there (a
    // daemon git spawned itself, say), and it is not worth burning time on. The timeout
    // path gets a shorter grace period — losing an error message we would have liked
    // matters less than returning on time. Process groups cannot be killed on Windows
    // (not without a dependency), so these two limits are the backstop there.
    #[cfg(unix)]
    tracked::release(slot);

    let grace = if timed_out {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(10)
    };
    let out = Out {
        code,
        stdout: String::from_utf8_lossy(&rx_o.recv_timeout(grace).unwrap_or_default()).into_owned(),
        stderr: String::from_utf8_lossy(&rx_e.recv_timeout(grace).unwrap_or_default()).into_owned(),
        timed_out,
    };
    trace(
        dir.display_path(),
        args,
        out.code,
        started,
        if out.ok() {
            ""
        } else if timed_out {
            "timed out"
        } else {
            &out.stderr
        },
    );
    out
}

#[cfg(test)]
mod environment_tests {
    use super::{command, index_command, REPOSITORY_LOCAL_ENV};
    #[cfg(unix)]
    use super::{run, run_timeout};
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    fn scratch(tag: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "gitdash-command-env-{tag}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=GitDash Test",
                "-c",
                "user.email=test@gitdash.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn repository(path: &Path, file: &str) {
        std::fs::create_dir_all(path).unwrap();
        git(path, &["init", "-q", "-b", "main"]);
        std::fs::write(path.join(file), "x\n").unwrap();
        git(path, &["add", "--", file]);
        git(path, &["commit", "-qm", "seed"]);
    }

    /// Spawn what the builder made as though GitDash itself had inherited `inherited`.
    /// Setting them on this test process instead would leak into every test running beside it.
    fn as_if_inherited(built: &Command, inherited: &[(&str, &OsStr)]) -> Output {
        let mut child = Command::new(built.get_program());
        child.envs(inherited.iter().copied());
        for (key, value) in built.get_envs() {
            match value {
                Some(value) => child.env(key, value),
                None => child.env_remove(key),
            };
        }
        child.args(built.get_args()).output().unwrap()
    }

    fn stdout(output: &Output) -> String {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// A local query carries no BatchMode, so this is what keeps the ssh a partial clone's
    /// lazy fetch starts from asking on the terminal.
    #[cfg(unix)]
    #[test]
    fn ssh_is_told_to_ask_the_silent_askpass_rather_than_the_terminal() {
        let built = command(Path::new("/repo"), &[], &["status"]);
        let set = |name: &str| {
            built
                .get_envs()
                .find(|(key, _)| *key == name)
                .and_then(|(_, value)| value)
                .map(|value| value.to_string_lossy().into_owned())
        };
        assert_eq!(set("SSH_ASKPASS").as_deref(), Some("/usr/bin/true"));
        assert_eq!(set("SSH_ASKPASS_REQUIRE").as_deref(), Some("force"));
        assert_eq!(
            set("GIT_SSH_COMMAND"),
            None,
            "a local query resolves no ssh"
        );
    }

    #[test]
    fn every_git_process_drops_the_inherited_repository_location() {
        let built = command(Path::new("/repo"), &[], &["status"]);
        let envs: Vec<_> = built.get_envs().collect();
        for name in REPOSITORY_LOCAL_ENV {
            assert!(
                envs.contains(&(OsStr::new(name), None)),
                "{name} must be removed"
            );
        }
        // Inherited command-scope configuration is extended, never discarded.
        assert!(!envs
            .iter()
            .any(|(key, value)| *key == "GIT_CONFIG_PARAMETERS" && value.is_none()));

        let index = Path::new("/scratch/index");
        let built = index_command(Path::new("/repo"), index, &["ls-files"]);
        assert!(built
            .get_envs()
            .any(|(key, value)| key == "GIT_INDEX_FILE" && value == Some(index.as_os_str())));
    }

    /// The hook case: `git commit -a` in A exports A's location and its temporary index, and
    /// a hook asks GitDash about B. Every answer has to be about B, and B's queries must not
    /// read — or, for a write, replace — A's index.
    #[test]
    fn an_inherited_git_dir_or_index_cannot_redirect_a_query_to_another_repository() {
        let root = scratch("redirect");
        let a = root.join("A");
        let b = root.join("B");
        repository(&a, "only_a.txt");
        repository(&b, "only_b.txt");
        let a_git = a.join(".git");
        let a_index = a_git.join("index");
        let location = [
            ("GIT_DIR", a_git.as_os_str()),
            ("GIT_WORK_TREE", a.as_os_str()),
        ];
        let index = [("GIT_INDEX_FILE", a_index.as_os_str())];

        // The control: unprotected, these variables really do win over `-C`.
        let mut bare = Command::new("git");
        bare.arg("-C")
            .arg(&b)
            .args(["rev-parse", "--show-toplevel"]);
        assert_eq!(
            stdout(&as_if_inherited(&bare, &location)),
            a.to_string_lossy()
        );

        let toplevel = command(b.as_path(), &[], &["rev-parse", "--show-toplevel"]);
        assert_eq!(
            stdout(&as_if_inherited(&toplevel, &location)),
            b.to_string_lossy()
        );
        let listed = command(b.as_path(), &[], &["ls-files"]);
        assert_eq!(stdout(&as_if_inherited(&listed, &index)), "only_b.txt");

        // A temporary index the caller chose still beats the inherited one.
        let temporary = root.join("temporary-index");
        let built = index_command(b.as_path(), &temporary, &["read-tree", "HEAD"]);
        stdout(&as_if_inherited(&built, &index));
        let built = index_command(b.as_path(), &temporary, &["ls-files"]);
        assert_eq!(stdout(&as_if_inherited(&built, &index)), "only_b.txt");
        assert_eq!(
            git(&a, &["ls-files"]),
            "only_a.txt",
            "A's index is untouched"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A per-repository `core.sshCommand` is how one machine holds two accounts' keys; the
    /// fake `ssh` records the command line git really ran.
    #[cfg(unix)]
    #[test]
    fn a_network_command_runs_the_configured_ssh_and_local_queries_never_read_it() {
        use std::os::unix::fs::PermissionsExt;
        if std::env::var_os("GIT_SSH_COMMAND").is_some() {
            return; // it outranks core.sshCommand, exactly as it does for git
        }
        let root = scratch("ssh");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = root.join("calls.log");
        let fake = |name: &str| {
            let path = bin.join(name);
            std::fs::write(
                &path,
                format!(
                    "#!/bin/sh\nprintf '%s\\n' \"{name} $*\" >> '{}'\nexit 1\n",
                    log.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let ssh = fake("ssh");
        let wrapper = fake("wrapper");

        let work = root.join("work");
        repository(&work, "f.txt");
        git(
            &work,
            &["remote", "add", "origin", "ssh://gitdash.invalid/x.git"],
        );
        let key = root.join("id_work");
        git(
            &work,
            &[
                "config",
                "core.sshCommand",
                &format!("{} -i {}", ssh.display(), key.display()),
            ],
        );

        run(work.as_path(), &["status", "--porcelain"]);
        run(work.as_path(), &["rev-parse", "HEAD"]);
        assert!(
            !super::super::ssh_command::was_resolved(&work),
            "a local query must not pay for a `git config` read"
        );

        run_timeout(work.as_path(), &["ls-remote", "origin"], 10);
        assert!(super::super::ssh_command::was_resolved(&work));
        let calls = std::fs::read_to_string(&log).unwrap();
        let line = calls.lines().last().unwrap();
        let identity = line.find(&format!("-i {}", key.display())).unwrap();
        let batch = line.find("-o BatchMode=yes").unwrap();
        assert!(identity < batch, "the user's options come first: {line}");

        std::fs::remove_file(&log).unwrap();
        let plain = root.join("plain");
        repository(&plain, "f.txt");
        git(
            &plain,
            &["remote", "add", "origin", "ssh://gitdash.invalid/x.git"],
        );
        git(
            &plain,
            &["config", "core.sshCommand", &wrapper.to_string_lossy()],
        );
        run_timeout(plain.as_path(), &["ls-remote", "origin"], 10);
        let calls = std::fs::read_to_string(&log).unwrap();
        assert!(calls.lines().all(|line| line.starts_with("wrapper ")));
        assert!(!calls.contains("BatchMode"), "{calls}");

        let _ = std::fs::remove_dir_all(&root);
    }
}
