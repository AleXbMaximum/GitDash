//! Running the GitDash engine as a child process.

/// What one run produced: the answer, and the engine's own account of producing it.
///
/// They answer different questions. `stdout` is the result: JSON, a manifest, a list of paths.
/// `stderr` is what the engine had to say about the run, such as how many repositories it left out
/// of an export and why. With `--export -o` the manifest goes to the file and that account is all
/// there is to show anyone.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct EngineOutput {
    pub stdout: String,
    pub stderr: String,
    /// Whether the engine exited 0. A failed run can still print an answer, and a successful one
    /// can still write to `stderr`, so neither stream says this.
    pub ok: bool,
}

pub trait ObjectSink: Send + Sync {
    fn send(&self, object: String);
}

pub trait EnginePort: Send + Sync {
    /// Blocks until the engine exits. With `objects`, each top-level JSON object is handed over as
    /// soon as it is complete, and [`EnginePort::cancel`] can stop the run.
    fn run(
        &self,
        args: &[String],
        objects: Option<&dyn ObjectSink>,
    ) -> Result<EngineOutput, String>;

    /// Stop every streamed run. Returns how many there were.
    fn cancel(&self) -> u32;
}
