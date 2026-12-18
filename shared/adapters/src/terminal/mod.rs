//! Embedded repository terminal adapter.

mod input;
mod native_cli;
mod pty;
mod session;
mod shell;

use gitdash_client::ports::terminal::{NativeCliSeat, TerminalOutputSink, TerminalPort};
use gitdash_client::ports::terminal::{TerminalHandle, TerminalMount};
use portable_pty::PtySize;
use session::{native_cli_start, NativeCliStart, PendingNativeCli, SessionKind, Sessions};
use std::path::PathBuf;
use std::sync::Arc;

/// Each repository's live session, and the native CLI launches queued for the next open. A
/// native CLI's seat, taken by the client, goes with it and is let go when its process ends.
#[derive(Default)]
pub struct TerminalAdapter {
    sessions: Sessions,
}

fn open_terminal(
    state: &Sessions,
    repo: String,
    cols: u16,
    rows: u16,
    mount: u32,
    native_cli_provider_id: Option<String>,
    output: Box<dyn TerminalOutputSink>,
) -> Result<TerminalHandle, String> {
    let (label, replaced) = {
        let mut registry = state
            .0
            .lock()
            .map_err(|_| "the terminal registry is poisoned")?;

        if registry.mounts.get(&repo).copied().unwrap_or_default() != mount {
            return Err("The terminal has changed. Reopen its tab.".into());
        }
        if native_cli_provider_id.is_none() && registry.pending_native_cli.contains_key(&repo) {
            return Err("A native CLI launch is queued for this repository.".into());
        }
        if let Some(requested_provider_id) = native_cli_provider_id.as_deref() {
            if let Some(pending) = registry.pending_native_cli.get(&repo).cloned() {
                if pending.provider_id != requested_provider_id {
                    return Err(
                        "A different native CLI launch is queued for this repository.".into(),
                    );
                }

                // Consume the matching request before any fallible work. Failure must
                // release its seat and allow an explicit reconnect to the old process.
                registry.pending_native_cli.remove(&repo);
                if let Some(session) = registry.live.get_mut(&repo) {
                    let reusable = session.reusable()?;
                    if native_cli_start(&session.kind, reusable, requested_provider_id)
                        == NativeCliStart::Reuse
                    {
                        session.attach(output, cols, rows)?;
                        let attached = session.bind(&repo);
                        return Ok(attached);
                    }
                }

                native_cli::validate_paths(&pending.cwd, &pending.executable)?;
                let command = native_cli::command(&pending.cwd, &pending.executable)?;
                let kind = SessionKind::NativeCli {
                    provider_id: pending.provider_id.clone(),
                    provider_label: pending.provider_label.clone(),
                };
                let mut session =
                    pty::spawn(kind, command, cols, rows, output, Some(pending.seat))?;
                (session.bind(&repo), registry.live.insert(repo, session))
            } else if let Some(session) = registry.live.get_mut(&repo) {
                match &session.kind {
                    SessionKind::NativeCli { provider_id, .. }
                        if provider_id == requested_provider_id =>
                    {
                        session.attach(output, cols, rows)?;
                        return Ok(session.bind(&repo));
                    }
                    _ => {
                        return Err(format!(
                            "The requested {requested_provider_id} native CLI session is not available."
                        ));
                    }
                }
            } else {
                return Err(format!(
                    "The requested {requested_provider_id} native CLI session is not available."
                ));
            }
        } else {
            if let Some(session) = registry.live.get_mut(&repo) {
                if !matches!(session.kind, SessionKind::Shell) {
                    return Err(
                        "The active terminal is a native CLI. Reopen its tab to reconnect.".into(),
                    );
                }
                if session.reusable()? {
                    session.attach(output, cols, rows)?;
                    return Ok(session.bind(&repo));
                }
            }
            let mut command = shell::command();
            let cwd = PathBuf::from(crate::platform::process::native(&repo));
            shell::set_working_directory(&mut command, &cwd);
            command.env("TERM", "xterm-256color");
            shell::set_utf8_locale(&mut command);
            let mut session = pty::spawn(SessionKind::Shell, command, cols, rows, output, None)?;
            (session.bind(&repo), registry.live.insert(repo, session))
        }
    };
    if let Some(mut session) = replaced {
        session.detach();
        session.stop();
    }
    Ok(label)
}

fn queue_native_cli_in(
    state: &Sessions,
    repo: String,
    provider_id: String,
    provider_label: String,
    executable: PathBuf,
    seat: Arc<dyn NativeCliSeat>,
) -> Result<u32, String> {
    let (cwd, executable) = native_cli::paths(&repo, &executable)?;
    let pending = PendingNativeCli {
        provider_id,
        provider_label,
        cwd,
        executable,
        seat,
    };
    let mut registry = state
        .0
        .lock()
        .map_err(|_| "the terminal registry is poisoned")?;
    if let Some(session) = registry.live.get_mut(&repo) {
        session.detach();
    }
    registry.pending_native_cli.insert(repo.clone(), pending);
    let mount = registry.mounts.entry(repo).or_default();
    *mount += 1;
    Ok(*mount)
}

impl TerminalPort for TerminalAdapter {
    fn open(
        &self,
        repo: String,
        cols: u16,
        rows: u16,
        mount: u32,
        native_cli_provider_id: Option<String>,
        output: Box<dyn TerminalOutputSink>,
    ) -> Result<TerminalHandle, String> {
        open_terminal(
            &self.sessions,
            repo,
            cols,
            rows,
            mount,
            native_cli_provider_id,
            output,
        )
    }

    fn queue_native_cli(
        &self,
        repo: String,
        provider_id: String,
        provider_label: String,
        executable: PathBuf,
        seat: Arc<dyn NativeCliSeat>,
    ) -> Result<u32, String> {
        queue_native_cli_in(
            &self.sessions,
            repo,
            provider_id,
            provider_label,
            executable,
            seat,
        )
    }

    fn recover(&self, repo: &str, mount: u32) -> Option<TerminalMount> {
        let mut registry = self.sessions.0.lock().ok()?;
        if registry.mounts.get(repo).copied().unwrap_or_default() != mount
            || registry.pending_native_cli.contains_key(repo)
        {
            return None;
        }
        let native = match registry.live.get(repo) {
            Some(session) if session.generation.is_some() => return None,
            Some(session) => match &session.kind {
                SessionKind::Shell => None,
                SessionKind::NativeCli {
                    provider_id,
                    provider_label,
                } => Some((provider_id.clone(), provider_label.clone())),
            },
            None => None,
        };
        registry.mounts.insert(repo.to_owned(), mount + 1);
        Some(TerminalMount {
            number: mount + 1,
            native,
        })
    }

    fn write(&self, handle: &TerminalHandle, data: String) {
        self.sessions.with(&handle.repo, |session| {
            if session.matches(handle) && session.reusable().unwrap_or(false) {
                session.input.send(data.into_bytes());
            }
        });
    }

    fn resize(&self, handle: &TerminalHandle, cols: u16, rows: u16) {
        self.sessions.with(&handle.repo, |session| {
            if session.matches(handle) && session.reusable().unwrap_or(false) {
                let _ = session.master.resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                });
            }
        });
    }

    fn detach(&self, handle: &TerminalHandle) {
        self.sessions.with(&handle.repo, |session| {
            if session.matches(handle) {
                session.detach();
            }
        });
    }

    fn close(&self, handle: &TerminalHandle) -> bool {
        let session = self.sessions.0.lock().ok().and_then(|mut registry| {
            if !registry.live.get(&handle.repo)?.matches(handle) {
                return None;
            }
            if registry.pending_native_cli.contains_key(&handle.repo) {
                return None;
            }
            *registry.mounts.entry(handle.repo.clone()).or_default() += 1;
            registry.live.remove(&handle.repo)
        });
        if let Some(mut session) = session {
            session.detach();
            session.stop();
            return true;
        }
        false
    }

    fn close_all(&self) {
        let sessions = match self.sessions.0.lock() {
            Ok(mut registry) => {
                registry.pending_native_cli.clear();
                std::mem::take(&mut registry.live)
            }
            Err(_) => return,
        };
        for (_, mut session) in sessions {
            session.detach();
            session.stop();
        }
    }
}

#[cfg(test)]
mod tests;
