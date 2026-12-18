//! Outbound adapters for native frameworks and external systems. Each implements a port of
//! `gitdash-client`; the desktop shell constructs them and hands them in.

pub mod agents;
pub mod clock;
pub mod credentials;
pub mod engine_sidecar;
pub mod external_open;
mod github_cli;
mod platform;
pub mod repository_publishing;
pub mod storage;
pub mod terminal;
pub mod watcher;
pub mod working_file;
