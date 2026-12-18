//! Taking messages one at a time, and sending what each one changed.

use super::context::Ctx;
use super::workers::Workers;
use super::Message;
use crate::api::patch::{ClientSink, Patch};
use crate::ports::Ports;
use gitdash_rules::time::Now;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Longer than any write to a working disk, and short enough that a stuck one does not keep the app
/// from closing.
const SAVING_AT_QUIT: Duration = Duration::from_secs(2);

pub(super) struct Loop {
    pub(super) ctx: Ctx,
}

impl Loop {
    pub(super) fn new(
        ports: Ports,
        sink: Arc<dyn ClientSink>,
        inbox: Sender<Message>,
        workers: Box<dyn Workers>,
    ) -> Self {
        Self {
            ctx: Ctx::new(ports, sink, inbox, workers),
        }
    }

    pub(super) fn run(self, messages: Receiver<Message>) {
        while self.one(&messages) {}
        self.finish_saving(&messages);
        // A caller still waiting for an answer learns that none is coming.
        self.ctx.drop_tasks();
    }

    fn finish_saving(&self, messages: &Receiver<Message>) {
        // Settings changed a moment before quitting are still on their way to the disk.
        let deadline = self.ctx.elapsed() + SAVING_AT_QUIT;
        while self.ctx.read(|state| state.settings.is_saving()) {
            let left = deadline.saturating_sub(self.ctx.elapsed());
            match messages.recv_timeout(left) {
                Ok(message) => self.turn(message),
                Err(_) => return,
            }
        }
    }

    /// Take one message or wait for one timer. False when it was time to stop.
    fn one(&self, messages: &Receiver<Message>) -> bool {
        let message = match self.until_next_timer() {
            Some(wait) => messages.recv_timeout(wait),
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match message {
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return false,
            Ok(message) => self.turn(message),
            Err(RecvTimeoutError::Timeout) => {}
        }
        self.fire_timers();
        true
    }

    pub(super) fn turn(&self, message: Message) {
        match message {
            Message::Turn(work) => work(&self.ctx),
            Message::Wake(task) => self.ctx.resume(task),
            Message::Stop => {}
        }
        self.finish_turn();
    }

    fn finish_turn(&self) {
        super::router::settle(&self.ctx);
        let inner = &self.ctx.0;
        let clock = &inner.ports.clock;
        let now = Now {
            millis: clock.wall_millis(),
            local: &|unix| clock.local_time(unix),
        };
        let (complete, changes) = inner.state.borrow_mut().take_changes(&now);
        if complete || !changes.is_empty() {
            let revision = inner.revision.get() + 1;
            inner.revision.set(revision);
            inner.sink.patch(Patch {
                revision,
                complete,
                changes,
            });
        }
        let replies = std::mem::take(&mut *inner.replies.borrow_mut());
        for reply in replies {
            reply(inner.revision.get());
        }
    }

    pub(super) fn until_next_timer(&self) -> Option<Duration> {
        let timers = self.ctx.0.timers.borrow();
        let (deadline, _) = timers.keys().next()?;
        Some(deadline.saturating_sub(self.ctx.elapsed()))
    }

    /// Wake what is due. Each woken task still takes its own turn.
    pub(super) fn fire_timers(&self) {
        let now = self.ctx.elapsed();
        let mut timers = self.ctx.0.timers.borrow_mut();
        while timers
            .first_key_value()
            .is_some_and(|((deadline, _), _)| *deadline <= now)
        {
            if let Some((_, wake)) = timers.pop_first() {
                let _ = wake.send(());
            }
        }
    }
}
