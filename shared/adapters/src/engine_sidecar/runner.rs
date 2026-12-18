//! One engine child from spawn through stream draining, exit judgment, and reaping.
//!
//! Process ownership stays in one place so every early return has the same lifecycle: a
//! failed read still terminates and waits for the engine, joins the stderr drain, and removes
//! the pid from cancellation tracking before the operating system may reuse it.

use super::json_stream::ObjectScanner;
use super::{EngineSidecar, Running};
use crate::platform::process;
use gitdash_client::ports::engine::EngineOutput;
use gitdash_client::ports::engine::ObjectSink;
use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

/// Paid by every engine call whose process has not quite exited when its output ends, which
/// is most of them, so it is kept well under what a person can notice.
const REAP_POLL: Duration = Duration::from_millis(1);

struct Tracked<'a> {
    running: Option<&'a Running>,
    pid: u32,
}

impl<'a> Tracked<'a> {
    fn new(running: Option<&'a Running>, pid: u32) -> Self {
        if let Some(running) = running {
            running.add(pid);
        }
        Self { running, pid }
    }

    fn release(&mut self) {
        if let Some(running) = self.running.take() {
            running.remove(self.pid);
        }
    }

    /// Reap `child` and drop its pid under the one registry lock cancellation signals under,
    /// so a cancel either reaches the live engine or no longer sees its pid at all.
    fn reap(&mut self, child: &mut Child) -> std::io::Result<ExitStatus> {
        let Some(running) = self.running else {
            return child.wait();
        };
        loop {
            let Ok(mut live) = running.0.lock() else {
                return child.wait();
            };
            if let Some(status) = child.try_wait()? {
                live.retain(|entry| *entry != self.pid);
                self.running = None;
                return Ok(status);
            }
            drop(live);
            std::thread::sleep(REAP_POLL);
        }
    }
}

impl Drop for Tracked<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

struct EngineChild<'a> {
    child: Child,
    tracked: Tracked<'a>,
    reaped: bool,
}

impl<'a> EngineChild<'a> {
    fn new(child: Child, running: Option<&'a Running>) -> Self {
        let tracked = Tracked::new(running, child.id());
        Self {
            child,
            tracked,
            reaped: false,
        }
    }

    fn wait_success(&mut self) -> bool {
        match self.tracked.reap(&mut self.child) {
            Ok(status) => {
                self.reaped = true;
                status.success()
            }
            Err(_) => {
                self.terminate_and_wait();
                false
            }
        }
    }

    fn terminate_and_wait(&mut self) {
        if self.reaped {
            return;
        }
        if !process::terminate_tree(self.child.id()) {
            // The tree-aware path is what lets the engine clean up git grandchildren and its
            // lock. A direct kill is only the last resort when that signal could not be sent.
            let _ = self.child.kill();
        }
        if self.tracked.reap(&mut self.child).is_ok() {
            self.reaped = true;
        }
    }
}

impl Drop for EngineChild<'_> {
    fn drop(&mut self) {
        self.terminate_and_wait();
    }
}

fn spawn(sidecar: &EngineSidecar, args: &[String]) -> Result<Child, String> {
    let exe = sidecar.locate()?;
    let mut cmd = Command::new(&exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    process::augment_path(&mut cmd);
    process::no_window(&mut cmd);

    cmd.spawn()
        .map_err(|e| format!("Couldn't start the engine {}: {e}", exe.display()))
}

/// Run the engine once, sending each top-level JSON object down the channel as it is sliced
/// out.
pub(super) fn run(
    sidecar: &EngineSidecar,
    args: &[String],
    objects: Option<&dyn ObjectSink>,
) -> Result<EngineOutput, String> {
    let child = spawn(sidecar, args)?;
    let running = objects.map(|_| &sidecar.running);
    let mut child = EngineChild::new(child, running);
    capture_child(&mut child, objects)
}

fn capture_child(
    child: &mut EngineChild<'_>,
    objects: Option<&dyn ObjectSink>,
) -> Result<EngineOutput, String> {
    let streams = (child.child.stdout.take(), child.child.stderr.take());
    let (mut stdout, mut stderr) = match streams {
        (Some(stdout), Some(stderr)) => (stdout, stderr),
        streams => {
            let message = if streams.0.is_none() {
                "the engine has no stdout"
            } else {
                "the engine has no stderr"
            };
            drop(streams);
            child.terminate_and_wait();
            return Err(message.into());
        }
    };

    // Someone has to keep draining stderr. Without that the pipe fills and the engine blocks
    // in write and never exits
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });

    let output = read_stdout(&mut stdout, objects);
    let (exited_well, out, err) = finish_capture(child, output, err_thread)?;

    let out = String::from_utf8_lossy(&out).into_owned();
    let err = String::from_utf8_lossy(&err).trim().to_owned();
    if !exited_well && out.trim().is_empty() && !err.is_empty() {
        return Err(err);
    }
    // stderr is carried out of a successful run rather than dropped: on the paths whose
    // result went to a file it is the only thing left that can tell the user what happened.
    Ok(EngineOutput {
        stdout: out,
        stderr: err,
        ok: exited_well,
    })
}

fn read_stdout(stdout: &mut dyn Read, objects: Option<&dyn ObjectSink>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut scanner = ObjectScanner::default();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                out.extend_from_slice(&chunk[..n]);
                if let Some(sink) = objects {
                    for obj in scanner.take_ready(&out) {
                        sink.send(obj);
                    }
                }
            }
            Err(e) => return Err(format!("Failed to read the engine's output: {e}")),
        }
    }
    Ok(out)
}

fn finish_capture(
    child: &mut EngineChild<'_>,
    output: Result<Vec<u8>, String>,
    err_thread: std::thread::JoinHandle<Vec<u8>>,
) -> Result<(bool, Vec<u8>, Vec<u8>), String> {
    // The exit status decides, so it has to be kept rather than discarded. A run that ended
    // 0 succeeded whatever it wrote: `--export -o file` puts the manifest in the file and
    // only `Wrote … (39 repositories)` on stderr, so judging by "nothing on stdout and
    // something on stderr" alone reported every successful export as a failure — and the
    // engine deliberately prints its "N were left out, and why" notices there too.
    let exited_well = if output.is_ok() {
        child.wait_success()
    } else {
        child.terminate_and_wait();
        false
    };
    let joined = err_thread.join();
    let out = output?;
    let err = joined.map_err(|_| "The engine's stderr reader crashed".to_owned())?;
    Ok((exited_well, out, err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn fixture_child(stdout: Stdio, stderr: Stdio) -> EngineChild<'static> {
        let child = Command::new(std::env::current_exe().expect("the test executable has a path"))
            .args([
                "--exact",
                "engine_sidecar::runner::tests::engine_child_fixture",
                "--nocapture",
            ])
            .env("GITDASH_ENGINE_CHILD_FIXTURE", "1")
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .expect("the child fixture should start");
        EngineChild::new(child, None)
    }

    #[test]
    fn engine_child_fixture() {
        if std::env::var_os("GITDASH_ENGINE_CHILD_FIXTURE").is_some() {
            std::thread::sleep(Duration::from_secs(5));
        }
    }

    #[test]
    fn tracking_is_removed_when_its_guard_leaves_scope() {
        let running = Running::default();
        {
            let _tracked = Tracked::new(Some(&running), 41);
            assert_eq!(
                *running.0.lock().expect("the registry should lock"),
                vec![41]
            );
        }
        assert!(running
            .0
            .lock()
            .expect("the registry should lock")
            .is_empty());
    }

    #[test]
    fn the_engine_is_reaped_only_while_cancellation_is_locked_out() {
        let running = Running::default();
        let child = Command::new(std::env::current_exe().expect("the test executable has a path"))
            .args(["--exact", "no test has this name"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the short-lived child starts");
        let pid = child.id();
        let reaped = AtomicBool::new(false);

        std::thread::scope(|scope| {
            let cancel_lock = running.0.lock().expect("the registry should lock");
            scope.spawn(|| {
                let mut child = EngineChild::new(child, Some(&running));
                assert!(child.wait_success());
                reaped.store(true, Ordering::Release);
            });
            // Long enough for the child to have exited and been reaped, were the lock ignored.
            std::thread::sleep(Duration::from_millis(500));
            assert!(
                !reaped.load(Ordering::Acquire),
                "a reap outside the lock frees a pid a concurrent cancel may still signal"
            );
            drop(cancel_lock);
        });

        assert!(reaped.load(Ordering::Acquire));
        assert!(!running
            .0
            .lock()
            .expect("the registry should lock")
            .contains(&pid));
    }

    #[test]
    fn a_missing_stdout_terminates_and_reaps_the_engine() {
        let mut child = fixture_child(Stdio::null(), Stdio::piped());
        let error = match capture_child(&mut child, None) {
            Ok(_) => panic!("a child without stdout must fail"),
            Err(error) => error,
        };
        assert_eq!(error, "the engine has no stdout");
        assert!(child.reaped);
    }

    #[test]
    fn a_missing_stderr_terminates_and_reaps_the_engine() {
        let mut child = fixture_child(Stdio::piped(), Stdio::null());
        let error = match capture_child(&mut child, None) {
            Ok(_) => panic!("a child without stderr must fail"),
            Err(error) => error,
        };
        assert_eq!(error, "the engine has no stderr");
        assert!(child.reaped);
    }

    #[test]
    fn a_stdout_read_failure_terminates_reaps_and_joins_stderr() {
        let mut child = fixture_child(Stdio::null(), Stdio::null());
        let joined = Arc::new(AtomicBool::new(false));
        let thread_joined = Arc::clone(&joined);
        let err_thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            thread_joined.store(true, Ordering::Release);
            Vec::new()
        });

        let error = match finish_capture(
            &mut child,
            Err("Failed to read the engine's output: fixture".into()),
            err_thread,
        ) {
            Ok(_) => panic!("a stdout read failure must be returned"),
            Err(error) => error,
        };

        assert_eq!(error, "Failed to read the engine's output: fixture");
        assert!(child.reaped);
        assert!(joined.load(Ordering::Acquire));
    }
}
