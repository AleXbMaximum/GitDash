//! Terminal input delivery on a per-session writer thread.
//!
//! A PTY master write blocks once the line discipline's input queue is full, which on macOS is
//! about 1 KB when the foreground program is not reading stdin. Keystrokes arrive on the main
//! thread, so they are only ever enqueued here; the blocking write happens on a thread that
//! nothing waits for.

use super::session::{publish, Output};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex};

/// Input accepted while nothing drains it. A queue at or past this refuses further input until
/// the program reads; a single write is never split, so one paste of any size is accepted
/// whole when the queue is below the bound.
const QUEUED_BYTES: usize = 1024 * 1024;

const DISCARDED_NOTICE: &str =
    "\r\n[GitDash discarded typed input: the program is not reading what was already sent]\r\n";

#[derive(Default)]
struct Queue {
    chunks: VecDeque<Vec<u8>>,
    bytes: usize,
    closed: bool,
    /// One notice per overflow episode, not one per refused keystroke.
    discarding: bool,
    #[cfg(test)]
    writer_exited: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

/// The session's handle on its writer thread. Dropping it closes the queue; it never joins the
/// thread, which may be parked inside a master write until the child side of the PTY closes.
pub(super) struct Input {
    shared: Arc<Shared>,
    output: Arc<Mutex<Output>>,
}

impl Input {
    pub(super) fn start(writer: Box<dyn Write + Send>, output: Arc<Mutex<Output>>) -> Self {
        let shared = Arc::new(Shared::default());
        let thread_shared = Arc::clone(&shared);
        std::thread::spawn(move || drain(writer, &thread_shared));
        Self { shared, output }
    }

    /// Never blocks on the PTY: the only lock taken is never held across I/O.
    pub(super) fn send(&self, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        let Ok(mut queue) = self.shared.queue.lock() else {
            return;
        };
        if queue.closed {
            return;
        }
        if queue.bytes >= QUEUED_BYTES {
            let first_refusal = !queue.discarding;
            queue.discarding = true;
            drop(queue);
            if first_refusal {
                publish(&self.output, DISCARDED_NOTICE.to_owned());
            }
            return;
        }
        queue.bytes += data.len();
        queue.chunks.push_back(data);
        drop(queue);
        self.shared.ready.notify_one();
    }

    fn close(&self) {
        if let Ok(mut queue) = self.shared.queue.lock() {
            queue.closed = true;
            queue.chunks.clear();
            queue.bytes = 0;
        }
        self.shared.ready.notify_one();
    }

    /// Reports `(queued bytes, writer thread finished)` and outlives the session.
    #[cfg(all(test, unix))]
    pub(super) fn probe(&self) -> impl Fn() -> (usize, bool) + Send + 'static {
        let shared = Arc::clone(&self.shared);
        move || {
            shared
                .queue
                .lock()
                .map(|queue| (queue.bytes, queue.writer_exited))
                .unwrap_or((0, false))
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.close();
    }
}

fn drain(mut writer: Box<dyn Write + Send>, shared: &Shared) {
    loop {
        let chunk = {
            let Ok(mut queue) = shared.queue.lock() else {
                return;
            };
            loop {
                if queue.closed {
                    break None;
                }
                if let Some(chunk) = queue.chunks.pop_front() {
                    break Some(chunk);
                }
                queue = match shared.ready.wait(queue) {
                    Ok(queue) => queue,
                    Err(_) => return,
                };
            }
        };
        let Some(chunk) = chunk else {
            break;
        };
        // The chunk still counts against the bound while it is being written: a program that
        // is not reading leaves it here, and that is exactly the backlog the bound limits.
        let written = writer.write_all(&chunk).and_then(|()| writer.flush());
        let Ok(mut queue) = shared.queue.lock() else {
            return;
        };
        if written.is_err() {
            queue.closed = true;
            queue.chunks.clear();
            queue.bytes = 0;
            break;
        }
        queue.bytes = queue.bytes.saturating_sub(chunk.len());
        if queue.chunks.is_empty() {
            queue.discarding = false;
        }
    }
    // Dropping a Unix master writer writes a final newline and EOF, which can block like any
    // other write; it happens here rather than on whichever thread closed the session.
    drop(writer);
    #[cfg(test)]
    if let Ok(mut queue) = shared.queue.lock() {
        queue.writer_exited = true;
    }
}
