//! What GitDash remembers and coordinates, independent of any framework or operating system.
//!
//! Two doors: `api` for the apps, and `ports` for the adapters that reach the outside world.
//! Nothing here touches a file, a process or the network, and only `store` starts threads.

pub mod api;
mod dialogs;
mod engine;
mod operations;
pub mod ports;
mod settings;
mod store;
mod window;

mod features {
    pub(crate) mod agent_chat;
    pub(crate) mod credentials;
    pub(crate) mod file_editor;
    pub(crate) mod git_log;
    pub(crate) mod history;
    pub(crate) mod remote_sync;
    pub(crate) mod repository_catalog;
    pub(crate) mod repository_filter;
    pub(crate) mod repository_publishing;
    pub(crate) mod repository_transfer;
    pub(crate) mod repository_trust;
    pub(crate) mod stashes;
    pub(crate) mod terminal;
    pub(crate) mod working_tree;
    pub(crate) mod workspaces;
    pub(crate) mod worktrees;
}

// The derives behind the `uniffi` feature resolve `crate::UniFfiTag` from here.
#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!("client");
