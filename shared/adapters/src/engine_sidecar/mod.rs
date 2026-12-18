//! Locating and running the engine sidecar shipped with the desktop host.

mod json_stream;
mod runner;

use gitdash_client::ports::engine::EngineOutput;
use gitdash_client::ports::engine::{EnginePort, ObjectSink};
use std::path::PathBuf;
use std::sync::Mutex;

#[cfg(windows)]
const SIDECAR: &str = "gitdash-engine.exe";
#[cfg(not(windows))]
const SIDECAR: &str = "gitdash-engine";

#[cfg(windows)]
const DEV_EXE: &str = "gitdash.exe";
#[cfg(not(windows))]
const DEV_EXE: &str = "gitdash";

#[derive(Default)]
pub(super) struct Running(Mutex<Vec<u32>>);

impl Running {
    pub(super) fn add(&self, pid: u32) {
        if let Ok(mut live) = self.0.lock() {
            live.push(pid);
        }
    }

    pub(super) fn remove(&self, pid: u32) {
        if let Ok(mut live) = self.0.lock() {
            live.retain(|entry| *entry != pid);
        }
    }

    /// Signal every tracked engine while holding the lock its reaper clears the pid under, so
    /// no pid here can have been reaped and reused by another process.
    fn terminate_all(&self) -> u32 {
        self.0
            .lock()
            .map(|mut live| {
                live.drain(..)
                    .filter(|pid| crate::platform::process::terminate_tree(*pid))
                    .count() as u32
            })
            .unwrap_or(0)
    }
}

pub struct EngineSidecar {
    resource_dir: Option<PathBuf>,
    development_build_dir: PathBuf,
    running: Running,
}

impl EngineSidecar {
    /// `development_build_dir` is the engine's own Cargo release output, the last place
    /// looked: it belongs to the checkout the shell was built from, which only the shell knows.
    pub fn new(resource_dir: Option<PathBuf>, development_build_dir: PathBuf) -> Self {
        Self {
            resource_dir,
            development_build_dir,
            running: Running::default(),
        }
    }

    pub(crate) fn locate(&self) -> Result<PathBuf, String> {
        let mut tried = Vec::new();

        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let path = dir.join(SIDECAR);
                if path.is_file() {
                    return Ok(path);
                }
                tried.push(path);
            }
        }

        if let Some(dir) = &self.resource_dir {
            let path = dir.join("binaries").join(DEV_EXE);
            if path.is_file() {
                return Ok(path);
            }
            tried.push(path);
        }

        let dev = self.development_build_dir.join(DEV_EXE);
        if dev.is_file() {
            return Ok(dev);
        }
        tried.push(dev);

        Err(format!(
            "Couldn't find the engine. Tried:\n{}\n\nRun `npm run engine` first.",
            tried
                .iter()
                .map(|path| format!("  {}", path.display()))
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }
}

impl EnginePort for EngineSidecar {
    fn run(
        &self,
        args: &[String],
        objects: Option<&dyn ObjectSink>,
    ) -> Result<EngineOutput, String> {
        runner::run(self, args, objects)
    }

    fn cancel(&self) -> u32 {
        self.running.terminate_all()
    }
}
