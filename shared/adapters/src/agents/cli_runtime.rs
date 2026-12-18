//! The process mechanics shared by command-line providers.
//!
//! Provider modules own every flag and every byte of foreign wire decoding. This module owns
//! what is common to both programs: finding the executable, reading a short answer back out of
//! it, the part of a probe that is the same question for both, and then the turn lifecycle —
//! start in one repository, stream stdout without deadlocking stderr, register the child for
//! cancellation, and interpret its exit.

use crate::platform::process;
use gitdash_client::ports::agent_provider::CancelHandle;
use gitdash_client::ports::agent_provider::Turn;
use gitdash_rules::agent_chat::vocabulary::{Probe, Problem, ProviderCaps};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The first candidate that exists, or an error naming every one that did not.
///
/// "Couldn't find it" is only actionable when it says where it looked. Each provider keeps its
/// own `candidates` — the order encodes provider-specific reasoning about install locations —
/// but the search over them and the sentence shown are the same for both.
pub(super) fn locate(product: &str, tried: &[PathBuf]) -> Result<PathBuf, String> {
    if let Some(found) = tried.iter().find(|p| p.is_file()) {
        return Ok(found.clone());
    }
    Err(format!(
        "Couldn't find {product}. Tried:\n{}\n\nInstall it, or choose the executable by hand.",
        tried
            .iter()
            .map(|p| format!("  {}", p.display()))
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

/// The candidates PATH itself answers for, together with the fixed install directories a
/// GUI-launched process has to check by hand because it never read a shell's PATH.
///
/// The Windows shim is derived here rather than passed in: `npm i -g` installs a `.cmd`
/// beside the name, which `which` will not find under the `.exe` spelling, and a parameter for
/// it would be unread everywhere else.
pub(super) fn path_candidates(exe: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = process::which(exe) {
        out.push(p);
    }
    #[cfg(windows)]
    if let Some(p) = process::which(&format!("{}.cmd", exe.trim_end_matches(".exe"))) {
        out.push(p);
    }
    #[cfg(not(windows))]
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"] {
        out.push(PathBuf::from(dir).join(exe));
    }
    out
}

/// Run the executable for a short answer and hand back everything it said.
///
/// What the answer *means* stays with the provider — one reads stdout and falls back to
/// stderr, the other keeps the exit code, and those are answers to different questions. What
/// is shared is the process preamble and the one sentence for a program that could not be
/// started at all.
pub(super) fn capture(exe: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    process::piped(exe, args)
        .output()
        .map_err(|e| format!("Couldn't run {}: {e}", exe.display()))
}

/// The part of a probe that asks the same question for both programs: is it there, and what
/// does it say it is.
///
/// Returns the started probe and the resolved path when there is still something to ask, and
/// the finished probe when there is not — a program that is absent or cannot report a version
/// has already answered.
pub(super) fn begin_probe(
    caps: ProviderCaps,
    located: Result<PathBuf, String>,
    version: impl FnOnce(&Path) -> Result<String, String>,
) -> Result<(Probe, PathBuf), Box<Probe>> {
    let mut probe = Probe {
        caps,
        origin: String::new(),
        version: String::new(),
        detail: String::new(),
        problem: None,
    };

    let path = match located {
        Ok(p) => p,
        Err(message) => {
            probe.problem = Some(Problem::Missing { message });
            return Err(Box::new(probe));
        }
    };
    probe.origin = path.display().to_string();

    match version(&path) {
        Ok(v) => probe.version = v.trim().to_owned(),
        Err(message) => {
            probe.problem = Some(Problem::Broken { message });
            return Err(Box::new(probe));
        }
    }
    Ok((probe, path))
}

/// What a probe says about a program that is installed but not signed in. The command differs
/// per provider; the sentence does not, and it is shown to the user as-is.
pub(super) fn signed_out(path: &Path, command: &str) -> Problem {
    Problem::SignedOut {
        message: format!(
            "{}\n\nSign in from a terminal, then try again. GitDash never handles the \
             credential itself.",
            path.display()
        ),
        command: command.to_owned(),
    }
}
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How much of stderr to keep. Enough to carry a stack trace or a login prompt back to the
/// user verbatim, bounded so a process that goes wrong in a loop cannot grow the host's memory
/// without limit.
const STDERR_TAIL: usize = 8 * 1024;

/// What is left to say once a child process has stopped.
pub(super) struct CliOutcome {
    pub code: i32,
    /// How many lines it wrote. Zero with a bad exit is the case where the user has nothing to
    /// go on but stderr.
    pub lines: usize,
    pub stderr: String,
}

/// How long a stopped CLI and its tool processes get to exit on SIGTERM before the group is
/// killed. The repository stays occupied until the CLI is reaped, so a program that ignores the
/// polite signal must not be able to hold it indefinitely.
#[cfg(unix)]
const STOP_GRACE: Duration = Duration::from_secs(3);

struct ProcessControl {
    pid: Arc<Mutex<Option<u32>>>,
    #[cfg(unix)]
    stop_grace: Duration,
}

impl ProcessControl {
    fn new(pid: u32) -> Self {
        Self {
            pid: Arc::new(Mutex::new(Some(pid))),
            #[cfg(unix)]
            stop_grace: STOP_GRACE,
        }
    }
}

impl CancelHandle for ProcessControl {
    fn cancel(&self) -> bool {
        let signalled = self
            .pid
            .lock()
            .map(|pid| pid.map(process::terminate_tree).unwrap_or(true))
            .unwrap_or(true);
        #[cfg(unix)]
        {
            let (pid, grace) = (Arc::clone(&self.pid), self.stop_grace);
            std::thread::spawn(move || {
                std::thread::sleep(grace);
                // Under the lock `wait_registered` clears the pid with: a pid still here has
                // not been reaped, so it cannot yet name another process.
                if let Ok(pid) = pid.lock() {
                    if let Some(pid) = *pid {
                        process::kill_tree(pid);
                    }
                }
            });
        }
        signalled
    }
}

/// Start a CLI agent in one repository, feed it the prompt, and hand each line of its output
/// to a decoder.
///
/// None of this is provider-specific, and every part of it is a trap someone already fell
/// into: the prompt goes down stdin so that a pasted stack trace cannot exceed Windows'
/// 32767-character command line, stderr is drained on its own thread or the pipe fills and the
/// child blocks in write and never exits, and the child is registered for cancellation the
/// moment it exists rather than once it has said something.
pub(super) fn stream_cli(
    path: &Path,
    args: &[String],
    repo: &str,
    prompt: &str,
    turn: &Turn,
    decode: &mut dyn FnMut(&str, &Turn) -> Result<(), String>,
) -> Result<CliOutcome, String> {
    let mut cmd = Command::new(path);
    cmd.args(args)
        .current_dir(process::native(repo))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process::augment_path(&mut cmd);
    process::no_window(&mut cmd);
    process::own_process_group(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't start {}: {e}", path.display()))?;
    let process = Arc::new(ProcessControl::new(child.id()));
    turn.register_cancel(process.clone());

    // Written on its own thread, then the handle dropped: closing stdin is what tells the
    // process the message is complete. A prompt larger than the pipe buffer would otherwise
    // block here while nothing is draining stdout.
    if let Some(mut stdin) = child.stdin.take() {
        let prompt = prompt.to_owned();
        std::thread::spawn(move || {
            let _ = stdin.write_all(prompt.as_bytes());
        });
    }

    let tail = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            if buf.len() > STDERR_TAIL {
                buf = buf.split_off(buf.len() - STDERR_TAIL);
            }
            String::from_utf8_lossy(&buf).trim().to_owned()
        })
    });

    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        wait_registered(&mut child, &process);
        return Err("The agent process has no stdout".into());
    };

    // One JSON object per line, so unlike the engine's output this needs no brace balancing.
    let mut lines = 0usize;
    let mut refused = None;
    for line in BufReader::new(stdout).lines() {
        match line {
            Ok(text) if !text.trim().is_empty() => {
                lines += 1;
                if let Err(e) = decode(&text, turn) {
                    // The decoder found something that must not be allowed to continue — the
                    // audit of a reported tool list is the only case. Stop the process rather
                    // than reading on: by the time a tool call appears it has already run.
                    refused = Some(e);
                    let _ = child.kill();
                    break;
                }
            }
            Ok(_) => {}
            Err(e) => {
                let _ = child.kill();
                wait_registered(&mut child, &process);
                return Err(format!("Failed to read the agent's output: {e}"));
            }
        }
    }

    let code = wait_registered(&mut child, &process);
    let stderr = tail.and_then(|t| t.join().ok()).unwrap_or_default();
    if let Some(e) = refused {
        return Err(e);
    }
    // A process that was signalled exited because it was told to. Reporting the code it died
    // with would turn "Stopped." into an error about a program that did exactly what was
    // asked of it.
    if turn.stopped() {
        return Ok(CliOutcome {
            code: 0,
            lines,
            stderr,
        });
    }
    Ok(CliOutcome {
        code,
        lines,
        stderr,
    })
}

/// Wait through the turn registry so reaping and clearing the published pid are atomic.
fn wait_registered(child: &mut Child, process: &ProcessControl) -> i32 {
    loop {
        match process.pid.lock() {
            Ok(mut pid) => match child.try_wait() {
                Ok(Some(status)) => {
                    *pid = None;
                    return status.code().unwrap_or(-1);
                }
                Ok(None) => {}
                Err(_) => {
                    *pid = None;
                    return -1;
                }
            },
            Err(_) => {
                return child
                    .wait()
                    .ok()
                    .and_then(|status| status.code())
                    .unwrap_or(-1)
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What an exit code means once the lines have stopped.
///
/// A non-zero exit that produced nothing at all is an error carrying whatever the process
/// wrote to stderr — that is the case where the user has nothing else to go on. A turn that
/// said something and then failed has already said it, and replacing that with an error about
/// it would take away the only thing worth reading.
pub(super) fn finish(outcome: CliOutcome, name: &str) -> Result<(), String> {
    if outcome.code != 0 && outcome.lines == 0 {
        return Err(if outcome.stderr.is_empty() {
            format!("{name} exited with code {} and said nothing.", outcome.code)
        } else {
            outcome.stderr
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A CLI that has started a tool process and prints the tool's pid. With `ignore_term`
    /// both ignore SIGTERM, as a program that installs its own handler and keeps going would.
    #[cfg(unix)]
    fn cli_with_a_tool(ignore_term: bool) -> (Child, u32) {
        let trap = if ignore_term { "trap '' TERM; " } else { "" };
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", &format!("{trap}sleep 30 & echo $!; wait")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        process::own_process_group(&mut cmd);
        let mut child = cmd.spawn().expect("the fixture CLI starts");
        let mut line = String::new();
        BufReader::new(child.stdout.take().expect("the fixture has stdout"))
            .read_line(&mut line)
            .expect("the fixture prints its tool's pid");
        (child, line.trim().parse().expect("a pid"))
    }

    #[cfg(unix)]
    fn gone_within_two_seconds(pid: u32) -> bool {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            // SAFETY: signal 0 only asks whether the pid exists.
            if unsafe { kill(pid as i32, 0) } != 0 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[cfg(unix)]
    #[test]
    fn stop_reaches_the_tool_processes_a_cli_started() {
        let (mut child, tool) = cli_with_a_tool(false);
        let control = ProcessControl::new(child.id());

        assert!(control.cancel());
        wait_registered(&mut child, &control);
        assert!(
            gone_within_two_seconds(tool),
            "the tool process outlived Stop"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_cli_that_ignores_stop_is_killed_after_the_grace_period() {
        let (mut child, tool) = cli_with_a_tool(true);
        let control = ProcessControl {
            pid: Arc::new(Mutex::new(Some(child.id()))),
            stop_grace: Duration::from_millis(200),
        };

        let started = std::time::Instant::now();
        assert!(control.cancel());
        wait_registered(&mut child, &control);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(
            gone_within_two_seconds(tool),
            "the tool process outlived Stop"
        );
    }

    #[test]
    fn a_clean_exit_is_fine_however_quiet_it_was() {
        assert!(finish(
            CliOutcome {
                code: 0,
                lines: 0,
                stderr: String::new()
            },
            "X"
        )
        .is_ok());
    }

    #[test]
    fn a_failure_after_it_had_already_said_something_leaves_that_something_alone() {
        let outcome = CliOutcome {
            code: 1,
            lines: 4,
            stderr: "broke".into(),
        };
        assert!(
            finish(outcome, "X").is_ok(),
            "the transcript already holds the answer and the Done event already said it \
             failed; an error here would replace the only thing worth reading with a note \
             about it"
        );
    }

    #[test]
    fn a_failure_with_nothing_to_show_carries_what_the_process_said() {
        let outcome = CliOutcome {
            code: 1,
            lines: 0,
            stderr: "Invalid API key".into(),
        };
        assert_eq!(
            finish(outcome, "X").expect_err("nothing was said"),
            "Invalid API key"
        );
    }

    #[test]
    fn a_silent_failure_at_least_names_the_code() {
        let outcome = CliOutcome {
            code: 127,
            lines: 0,
            stderr: String::new(),
        };
        let err = finish(outcome, "Claude Code").expect_err("nothing was said");
        assert!(err.contains("127") && err.contains("Claude Code"));
    }
}
