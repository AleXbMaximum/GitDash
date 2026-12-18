//! The only doorway to the git binary. This is the sole layer in the crate that touches
//! `std::process::Command`.
//!
//! Why shell out to git rather than use libgit2: credential helpers, the SSH agent,
//! ~/.gitconfig, hooks, includeIf, credential.helper=osxkeychain — only the real git
//! binary honours all of the things a user has already configured. libgit2 would need
//! each one reimplemented, and authentication during fetch/push is exactly where things
//! go wrong most easily. The price is one process per call, and that bill is paid by a
//! six-call clean-repository baseline and by running repositories in parallel. Dirty ones
//! add one local numstat query per changed index side; untracked files add one batched
//! attribute query and streaming filesystem reads so the listing can report complete line
//! churn without loading patch bodies (see features::fleet::probe and support::pool).
//!
//! Dependency direction: standard library only.

pub(crate) mod command;
pub(crate) mod credentials;
pub(crate) mod output;
pub(crate) mod redaction;
pub(crate) mod rename_detection;
pub(crate) mod rev;
pub(crate) mod sequencer;
mod ssh_command;
pub(crate) mod ssh_config;
pub(crate) mod url;
pub(crate) mod working_tree;
