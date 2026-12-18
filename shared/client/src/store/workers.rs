//! Where blocking work runs.

pub(crate) type Work = Box<dyn FnOnce() + Send>;

pub(crate) trait Workers {
    fn start(&self, work: Work);
}

/// One thread per piece of work. A piece is an engine process or a file write, so the thread is the
/// small part of its cost, and a pool with a limit would let slow fetches hold up a quick read.
pub(super) struct Threads;

impl Workers for Threads {
    fn start(&self, work: Work) {
        // Failing to start drops `work`, and its caller then gets an error instead of an answer.
        let _ = std::thread::Builder::new()
            .name("gitdash-worker".to_string())
            .spawn(work);
    }
}
