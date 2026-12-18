//! Delivering the client's patches and effects to the page that is open.

use gitdash_client::api::patch::{ClientSink, Patch, PlatformEffect};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::ipc::Channel;

/// A page comes and goes, on reload for one, while the client keeps running.
#[derive(Default)]
pub(crate) struct Page {
    open: Mutex<Open>,
}

#[derive(Default)]
struct Open {
    patches: Option<Channel<Patch>>,
    effects: Option<Channel<PlatformEffect>>,
    /// Effects from before the first page, such as a notice about the settings file. Patches need
    /// no such list, because a page is sent everything when it attaches.
    waiting: Vec<PlatformEffect>,
}

impl Page {
    pub(crate) fn replace(&self, patches: Channel<Patch>, effects: Channel<PlatformEffect>) {
        let mut open = self.open();
        for effect in open.waiting.drain(..) {
            let _ = effects.send(effect);
        }
        open.patches = Some(patches);
        open.effects = Some(effects);
    }

    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

// A failed send means the page has gone, and the next one is sent everything.
impl ClientSink for Page {
    fn patch(&self, patch: Patch) {
        if let Some(channel) = &self.open().patches {
            let _ = channel.send(patch);
        }
    }

    fn effect(&self, effect: PlatformEffect) {
        let mut open = self.open();
        match &open.effects {
            Some(channel) => {
                let _ = channel.send(effect);
            }
            None => open.waiting.push(effect),
        }
    }
}
