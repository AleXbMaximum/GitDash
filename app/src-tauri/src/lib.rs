//! GitDash's host process.
//!
//! It understands no git itself — all git logic lives in the standalone engine under
//! `core/`. This file is the public runtime boundary; `bootstrap` is the composition root
//! that fixes plugin ordering, installs shared states and the IPC surface, and connects the
//! native desktop lifecycle before handing control to Tauri.
//!
//! The dividing line is deliberate: the UI and the command line share the engine's
//! application and feature tree, so their behaviour cannot drift apart.

mod adapters;
mod bootstrap;
mod ipc;

pub use ipc::export_bindings;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    bootstrap::run();
}
