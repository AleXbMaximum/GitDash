//! Talking to an agent about one repository: what each provider may do there, what a turn leaves
//! in the transcript, and what is said about it.

pub mod native_cli;
pub mod occupancy;
pub mod pane;
pub mod sessions;
pub mod tiers;
pub mod transcript;
pub mod vocabulary;

#[cfg(test)]
mod tests;
