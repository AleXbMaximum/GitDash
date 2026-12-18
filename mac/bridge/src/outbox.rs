//! Delivery to Swift on a thread of its own.
//!
//! Swift reads a patch on the thread that delivers it, about 10 µs a row, so delivering on the
//! store's thread would hold up the store behind a long list.

use crate::ClientListener;
use gitdash_client::api::patch::{ClientSink, Patch, PlatformEffect};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

enum Out {
    Patch(Patch),
    Effect(PlatformEffect),
}

pub(crate) struct Outbox {
    to_swift: Sender<Out>,
}

impl Outbox {
    /// The thread ends once the client that writes here is gone.
    pub(crate) fn start(listener: Arc<dyn ClientListener>) -> Arc<Self> {
        let (to_swift, outgoing) = channel();
        std::thread::Builder::new()
            .name("gitdash-outbox".to_string())
            .spawn(move || {
                for out in outgoing {
                    match out {
                        Out::Patch(patch) => listener.patch(patch),
                        Out::Effect(effect) => listener.effect(effect),
                    }
                }
            })
            .expect("the outbox thread could not be started");
        Arc::new(Self { to_swift })
    }
}

impl ClientSink for Outbox {
    // A send fails only once the outbox thread has ended, which happens only after Swift is gone.
    fn patch(&self, patch: Patch) {
        let _ = self.to_swift.send(Out::Patch(patch));
    }

    fn effect(&self, effect: PlatformEffect) {
        let _ = self.to_swift.send(Out::Effect(effect));
    }
}
