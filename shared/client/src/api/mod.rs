//! What a user interface can see and ask for.
//!
//! An interface sends intents and gets nothing back; what they change arrives as patches, in
//! order, to be applied to a read-only copy. It never decides from that copy whether something is
//! safe to do. That is decided here, when the intent arrives.

pub mod agent_chat;
pub mod credentials;
pub mod details;
pub mod file_editor;
pub mod git_log;
pub mod history;
pub mod intent;
pub mod operations;
pub mod patch;
pub mod remote_sync;
pub mod repository_catalog;
pub mod repository_filter;
pub mod repository_publishing;
pub mod repository_transfer;
pub mod repository_trust;
pub mod stashes;
pub mod terminal;
pub mod window;
pub mod working_tree;
pub mod workspaces;
pub mod worktrees;

use crate::features::agent_chat::occupancy::Occupancy;
use crate::features::remote_sync::checks;
use crate::features::repository_catalog::scan;
use crate::ports::Ports;
use crate::store::{Ctx, Store};
use patch::{ClientSink, Settled};
use std::sync::Arc;

/// One running client. Dropping it finishes pending writes and stops its thread.
pub struct Client {
    store: Store,
    /// Reached from here only to stop every agent turn as the app quits.
    occupancy: Occupancy,
}

impl Client {
    pub fn start(ports: Ports, sink: Arc<dyn ClientSink>) -> Self {
        let occupancy = Occupancy::default();
        let held = occupancy.clone();
        Self {
            store: Store::start(ports, sink, move |ctx| {
                ctx.update(|state| state.agent_chat.occupancy = held);
                open_settings(ctx);
                crate::features::credentials::refresh(ctx);
                ctx.spawn(read_the_list(ctx.clone()));
                ctx.spawn(crate::window::keep_times_fresh(ctx.clone()));
                ctx.spawn(crate::features::agent_chat::start(ctx.clone()));
            }),
            occupancy,
        }
    }

    /// An interface has started, in place of any before it. It receives everything there is, and
    /// the answer settles once the patch that holds it has gone out.
    pub async fn attach(&self) -> Result<Settled<()>, String> {
        self.store
            .ask(|ctx| async move { ctx.update(|state| state.attach()) })
            .await
    }

    /// The host defers ordinary termination until this one-shot reply. Return false
    /// if the reply could not be delivered, so the client remains usable.
    pub fn request_quit(&self, reply: impl FnOnce(bool) -> bool + Send + 'static) {
        self.store
            .post(move |ctx| crate::window::quit::request(ctx, Box::new(reply)));
    }

    /// Stop the agent turns, finish what is being saved and stop. Anything asked of the client
    /// afterwards does not run.
    pub fn stop(&self) {
        self.occupancy.cancel_all_turns();
        self.store.stop();
    }
}

/// The checks wait for the list, because it says what there is to check.
async fn read_the_list(ctx: Ctx) {
    scan::start(ctx.clone()).await;
    checks::restart(&ctx);
}

/// Read the settings and start from what they say.
pub(crate) fn open_settings(ctx: &Ctx) {
    crate::settings::load(ctx);
    let default_folder = ctx.ports().default_folder.clone();
    ctx.update(|state| state.restore(&default_folder));
}
