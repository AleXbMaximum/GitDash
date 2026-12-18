//! Git's directory-ownership refusal, and the one exception that lifts it.
//!
//! Git will not touch a repository owned by another user. That is the state a folder copied
//! from another machine, restored from a backup, or reached across a mount arrives in, and
//! nothing inside the repository can be read until an exception is recorded — not its branch,
//! not its remote, not whether it has uncommitted work. Fleet probing meets the refusal and
//! reports it; this feature is the remedy, kept apart from the discovery that finds it because
//! it is the only write in GitDash aimed at the user's **global** Git configuration.
//!
//! There is no query half. What would be asked — "is this directory refused, and for that
//! reason" — is already answered by the probe that produced the row, and asking Git a second
//! time would let the two answers disagree.

pub(crate) mod command;
