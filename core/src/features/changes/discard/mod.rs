//! Compare-and-stop working-tree discard with an explicit recovery choice.

pub(crate) mod contract;
pub(super) mod filesystem;
pub(super) mod model;
pub(crate) mod operation;
pub(crate) mod recovery;
pub(super) mod snapshot;
pub(super) mod worktree;

#[cfg(test)]
mod tests;
