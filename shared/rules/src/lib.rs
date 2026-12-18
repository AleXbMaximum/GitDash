//! What GitDash decides and what it says.
//!
//! Values in, values out: nothing here remembers anything, reads a file or a clock, or starts a
//! process. A rule that needs the time is given it. Both apps get their answers and their
//! sentences from here, so neither can disagree with the other.
//!
//! A folder per capability, named as everywhere else in GitDash. `repository` and `operation` hold
//! what several capabilities share.

pub mod agent_chat;
pub mod change;
pub mod commands;
pub mod credentials;
pub mod details;
pub mod dialog;
pub mod file_editor;
pub mod git_log;
pub mod history;
pub mod name_order;
pub mod operation;
pub mod phrase;
pub mod platform;
pub mod remote_sync;
pub mod repository;
pub mod repository_catalog;
pub mod repository_filter;
pub mod repository_publishing;
pub mod repository_transfer;
pub mod repository_trust;
pub mod stashes;
pub mod terminal;
pub mod time;
pub mod wording;
pub mod working_tree;
pub mod workspaces;
pub mod worktrees;

// The derives behind the `uniffi` feature resolve `crate::UniFfiTag` from here.
#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!("rules");
