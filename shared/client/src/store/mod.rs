//! The one thread that owns all client state.
//!
//! Everything that can change state arrives as a message: a call from a UI, a finished piece of
//! work, a timer. Each message is one *turn*, handled to completion before the next one starts, so
//! a check and the change that depends on it can never be separated by somebody else's change.
//!
//! Work with several steps is written as an `async` function and started with [`Ctx::spawn`]. It
//! runs on this thread only, and between two awaits it is as uninterrupted as a plain function.
//! Across an await anything may have changed, so a decision made before one must be made again
//! after it. Blocking work goes through [`Ctx::blocking`] and never runs here.
//!
//! When a turn ends, everything it changed leaves as one patch with one revision. A reply to a
//! caller is sent after that patch and carries its revision, so a UI that waits for the revision
//! before acting on the reply never sees the answer without its effects.

mod context;
mod derived;
#[cfg(test)]
pub(crate) mod fake_hosts;
pub(crate) mod router;
mod state;
mod tasks;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
mod turn;
mod workers;

pub(crate) use context::{Ctx, Reporter};
pub(crate) use state::State;

use crate::api::patch::{ClientSink, Settled};
use crate::ports::Ports;
use futures_channel::oneshot;
use std::future::Future;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub(crate) type Turn = Box<dyn FnOnce(&Ctx) + Send>;

pub(crate) enum Message {
    Turn(Turn),
    Wake(tasks::TaskId),
    Stop,
}

/// The way into the store from any other thread.
pub(crate) struct Store {
    inbox: Sender<Message>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Store {
    /// `first` runs before any message is taken, and is the only code here that may block.
    pub(crate) fn start(
        ports: Ports,
        sink: Arc<dyn ClientSink>,
        first: impl FnOnce(&Ctx) + Send + 'static,
    ) -> Self {
        let (inbox, messages) = channel();
        let worker_inbox = inbox.clone();
        let thread = std::thread::Builder::new()
            .name("gitdash-store".to_string())
            .spawn(move || {
                let _guard = AbortOnPanic;
                let workers = Box::new(workers::Threads);
                let store = turn::Loop::new(ports, sink, worker_inbox, workers);
                first(&store.ctx);
                store.run(messages);
            })
            .expect("the store thread could not be started");
        Self {
            inbox,
            thread: Mutex::new(Some(thread)),
        }
    }

    /// Finish what is being saved, then stop. Returns when the thread has ended.
    pub(crate) fn stop(&self) {
        let _ = self.inbox.send(Message::Stop);
        let thread = self.thread.lock().ok().and_then(|mut thread| thread.take());
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    /// Run `work` as one turn. Nothing is reported back; use [`Store::ask`] for an answer.
    pub(crate) fn post(&self, work: impl FnOnce(&Ctx) + Send + 'static) {
        // The store only stops when the app is closing, and then there is nobody to tell.
        let _ = self.inbox.send(Message::Turn(Box::new(work)));
    }

    /// Run an async function on the store and wait for its answer.
    pub(crate) async fn ask<T, F, Fut>(&self, work: F) -> Result<Settled<T>, String>
    where
        T: Send + 'static,
        F: FnOnce(Ctx) -> Fut + Send + 'static,
        Fut: Future<Output = T> + 'static,
    {
        let (answer, answered) = oneshot::channel();
        self.post(move |ctx| {
            let running = work(ctx.clone());
            let ctx_after = ctx.clone();
            ctx.spawn(async move {
                let value = running.await;
                ctx_after.after_patch(move |revision| {
                    let _ = answer.send(Settled { revision, value });
                });
            });
        });
        answered.await.map_err(|_| STOPPED.to_string())
    }
}

/// After a panic here the state may be half changed and no patch will ever follow, so the app would
/// go on showing something nobody can vouch for. A crash is visible and leaves a report.
struct AbortOnPanic;

impl Drop for AbortOnPanic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::process::abort();
        }
    }
}

const STOPPED: &str = "GitDash is closing, so this did not run.";

impl Drop for Store {
    fn drop(&mut self) {
        self.stop();
    }
}
