//! Bounded, prompt-free GitHub CLI process execution shared by GitHub-backed adapters.

use crate::platform::process;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const TERMINATION_GRACE: Duration = Duration::from_millis(500);
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const OUTPUT_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_STDOUT_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Output {
    pub(crate) success: bool,
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunFailure {
    Missing,
    Start,
    TimedOut,
    Wait,
    Output,
}

/// Whether a GitHub CLI call may use process-local token overrides.
///
/// Repository publishing preserves the CLI's ordinary environment semantics. Authentication
/// setup uses `StoredLoginOnly` so a transient shell token cannot be mistaken for a persistent
/// GitHub CLI login that Git's future credential-helper calls can actually reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CredentialSource {
    InheritEnvironment,
    StoredLoginOnly,
}

impl RunFailure {
    pub(crate) fn proves_executable_started(self) -> bool {
        matches!(self, Self::TimedOut | Self::Wait | Self::Output)
    }
}

pub(crate) fn run(
    executable: &Path,
    host: &str,
    args: &[String],
    timeout: Duration,
    credential_source: CredentialSource,
) -> Result<Output, RunFailure> {
    let mut command = command(executable, host, args, credential_source);
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            RunFailure::Missing
        } else {
            RunFailure::Start
        }
    })?;

    let Some(stdout) = child.stdout.take() else {
        terminate_and_reap(&mut child);
        return Err(RunFailure::Output);
    };
    let Some(stderr) = child.stderr.take() else {
        terminate_and_reap(&mut child);
        return Err(RunFailure::Output);
    };
    let stdout_receiver = capture_stdout(stdout);
    drain_stderr(stderr);
    let deadline = Instant::now() + timeout;

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                terminate_and_reap(&mut child);
                return Err(RunFailure::TimedOut);
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(_) => {
                terminate_and_reap(&mut child);
                return Err(RunFailure::Wait);
            }
        }
    };

    finish_output(status, stdout_receiver)
}

fn command(
    executable: &Path,
    host: &str,
    args: &[String],
    credential_source: CredentialSource,
) -> Command {
    let mut command = process::piped(executable, args);
    // Authentication remains in the GitHub CLI/keychain boundary. This child never prompts,
    // never switches the user's global active account, and never gives provider stderr to UI.
    command.env("GH_HOST", host).env("GH_PROMPT_DISABLED", "1");
    if credential_source == CredentialSource::StoredLoginOnly {
        for variable in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ] {
            command.env_remove(variable);
        }
    }
    command
}

fn capture_stdout<R: Read + Send + 'static>(stdout: R) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(MAX_STDOUT_BYTES + 1).read_to_end(&mut bytes);
        let _ = sender.send(bytes);
    });
    receiver
}

fn drain_stderr<R: Read + Send + 'static>(mut stderr: R) {
    std::thread::spawn(move || {
        let _ = io::copy(&mut stderr, &mut io::sink());
    });
}

fn finish_output(
    status: ExitStatus,
    stdout: mpsc::Receiver<Vec<u8>>,
) -> Result<Output, RunFailure> {
    let bytes = stdout
        .recv_timeout(OUTPUT_DRAIN_TIMEOUT)
        .map_err(|_| RunFailure::Output)?;
    if bytes.len() as u64 > MAX_STDOUT_BYTES {
        return Err(RunFailure::Output);
    }
    Ok(Output {
        success: status.success(),
        code: status.code(),
        stdout: String::from_utf8(bytes).map_err(|_| RunFailure::Output)?,
    })
}

fn terminate_and_reap(child: &mut Child) {
    let _ = process::terminate_tree(child.id());
    let deadline = Instant::now() + TERMINATION_GRACE;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::OsString;

    #[test]
    fn stored_login_calls_remove_every_token_override() {
        let args = vec!["api".into(), "user".into()];
        let command = command(
            Path::new("gh"),
            "github.com",
            &args,
            CredentialSource::StoredLoginOnly,
        );
        let changes: HashMap<OsString, Option<OsString>> = command
            .get_envs()
            .map(|(key, value)| (key.into(), value.map(Into::into)))
            .collect();

        for variable in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
        ] {
            assert_eq!(changes.get(&OsString::from(variable)), Some(&None));
        }
        assert_eq!(
            changes.get(&OsString::from("GH_PROMPT_DISABLED")),
            Some(&Some(OsString::from("1")))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_frozen_child_is_terminated_at_the_deadline() {
        let args = vec!["-c".into(), "while :; do :; done".into()];
        let started = Instant::now();

        let result = run(
            Path::new("/bin/sh"),
            "github.com",
            &args,
            Duration::from_millis(40),
            CredentialSource::InheritEnvironment,
        );

        assert_eq!(result.unwrap_err(), RunFailure::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
