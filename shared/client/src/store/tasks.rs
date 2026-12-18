//! The unfinished async functions of the store thread.

use super::Message;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TaskId(u64);

type Task = Pin<Box<dyn Future<Output = ()>>>;

#[derive(Default)]
pub(super) struct Tasks {
    next: u64,
    waiting: HashMap<TaskId, Task>,
}

impl Tasks {
    pub(super) fn add(&mut self, task: impl Future<Output = ()> + 'static) -> TaskId {
        self.next += 1;
        let id = TaskId(self.next);
        self.waiting.insert(id, Box::pin(task));
        id
    }

    /// `None` for a task that already finished: a wake can arrive after the poll it asked for.
    pub(super) fn take(&mut self, id: TaskId) -> Option<Task> {
        self.waiting.remove(&id)
    }

    pub(super) fn put_back(&mut self, id: TaskId, task: Task) {
        self.waiting.insert(id, task);
    }
}

struct Waking {
    id: TaskId,
    inbox: Sender<Message>,
}

impl Wake for Waking {
    fn wake(self: Arc<Self>) {
        let _ = self.inbox.send(Message::Wake(self.id));
    }
}

/// Run a task until it finishes or has to wait. A wake becomes a message, so a woken task takes
/// its place in the same queue as everything else.
pub(super) fn poll(task: &mut Task, id: TaskId, inbox: &Sender<Message>) -> Poll<()> {
    let waker = Waker::from(Arc::new(Waking {
        id,
        inbox: inbox.clone(),
    }));
    task.as_mut().poll(&mut Context::from_waker(&waker))
}
