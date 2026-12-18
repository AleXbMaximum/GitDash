//! What code running on the store thread can do.

use super::state::State;
use super::tasks::{self, TaskId, Tasks};
use super::workers::Workers;
use super::{Message, Turn};
use crate::api::patch::{ClientSink, PlatformEffect};
use crate::ports::Ports;
use futures_channel::oneshot;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::Future;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

type Reply = Box<dyn FnOnce(u64)>;

pub(super) struct Inner {
    pub(super) state: RefCell<State>,
    pub(super) sink: Arc<dyn ClientSink>,
    pub(super) ports: Ports,
    pub(super) tasks: RefCell<Tasks>,
    pub(super) timers: RefCell<BTreeMap<(Duration, u64), oneshot::Sender<()>>>,
    pub(super) replies: RefCell<Vec<Reply>>,
    pub(super) revision: Cell<u64>,
    inbox: Sender<Message>,
    workers: Box<dyn Workers>,
    next_timer: Cell<u64>,
}

/// A handle to the store, only usable on its own thread.
#[derive(Clone)]
pub(crate) struct Ctx(pub(super) Rc<Inner>);

impl Ctx {
    pub(super) fn new(
        ports: Ports,
        sink: Arc<dyn ClientSink>,
        inbox: Sender<Message>,
        workers: Box<dyn Workers>,
    ) -> Self {
        Self(Rc::new(Inner {
            state: RefCell::new(State::default()),
            sink,
            ports,
            tasks: RefCell::default(),
            timers: RefCell::default(),
            replies: RefCell::default(),
            revision: Cell::new(0),
            inbox,
            workers,
            next_timer: Cell::new(0),
        }))
    }

    /// Read state. The closure keeps the borrow from living across an await.
    pub(crate) fn read<T>(&self, look: impl FnOnce(&State) -> T) -> T {
        look(&self.0.state.borrow())
    }

    /// Change state. The closure must not call back into `Ctx`.
    pub(crate) fn update<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        change(&mut self.0.state.borrow_mut())
    }

    pub(crate) fn ports(&self) -> &Ports {
        &self.0.ports
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.0.ports.clock.elapsed()
    }

    /// Start an async function. It runs at once up to its first await, then continues in later
    /// turns.
    pub(crate) fn spawn(&self, work: impl Future<Output = ()> + 'static) {
        let id = self.0.tasks.borrow_mut().add(work);
        self.resume(id);
    }

    /// Start an async function now and take its answer later. No answer comes when the app closes.
    pub(crate) fn alongside<T: 'static>(
        &self,
        work: impl Future<Output = T> + 'static,
    ) -> oneshot::Receiver<T> {
        let (done, finished) = oneshot::channel();
        self.spawn(async move {
            let _ = done.send(work.await);
        });
        finished
    }

    pub(super) fn resume(&self, id: TaskId) {
        // Taken out while it runs: a running task may itself spawn.
        let Some(mut task) = self.0.tasks.borrow_mut().take(id) else {
            return;
        };
        if tasks::poll(&mut task, id, &self.0.inbox).is_pending() {
            self.0.tasks.borrow_mut().put_back(id, task);
        }
    }

    pub(super) fn drop_tasks(&self) {
        // Out of the cell first: a dropped task gives back its lease, which needs the store.
        let tasks = std::mem::take(&mut *self.0.tasks.borrow_mut());
        drop(tasks);
    }

    /// Do blocking work on another thread and wait for it here.
    pub(crate) async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Ports) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let (done, finished) = oneshot::channel();
        let ports = self.0.ports.clone();
        self.0.workers.start(Box::new(move || {
            let _ = done.send(work(&ports));
        }));
        finished
            .await
            .unwrap_or_else(|_| Err("The work stopped before it finished.".to_string()))
    }

    /// A way for a worker to report progress before it finishes. Reports are turns, in order, and
    /// all of them run before the worker's own answer is seen.
    pub(crate) fn reporter(&self) -> Reporter {
        Reporter(self.0.inbox.clone())
    }

    pub(crate) async fn sleep(&self, time: Duration) {
        let (wake, woken) = oneshot::channel();
        let order = self.0.next_timer.get() + 1;
        self.0.next_timer.set(order);
        let deadline = self.elapsed() + time;
        self.0.timers.borrow_mut().insert((deadline, order), wake);
        let _ = woken.await;
    }

    pub(crate) fn effect(&self, effect: PlatformEffect) {
        self.0.sink.effect(effect);
    }

    /// Run `reply` once this turn's patch has been sent, with the patch's revision.
    pub(super) fn after_patch(&self, reply: impl FnOnce(u64) + 'static) {
        self.0.replies.borrow_mut().push(Box::new(reply));
    }
}

#[derive(Clone)]
pub(crate) struct Reporter(Sender<Message>);

impl Reporter {
    pub(crate) fn report(&self, turn: impl FnOnce(&Ctx) + Send + 'static) {
        let turn: Turn = Box::new(turn);
        let _ = self.0.send(Message::Turn(turn));
    }
}
