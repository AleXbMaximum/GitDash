//! What is said when one agent per repository refuses another.

pub const UNUSABLE: &str = "The agent registry is unusable; restart GitDash.";

/// Another GitDash process holds the repository.
pub const HELD_ELSEWHERE: &str =
    "An agent is already running in this repository in another GitDash window.";

/// A turn is refused because `label` already holds the repository.
pub fn turn_refused(label: &str) -> String {
    format!("An agent session is already running in this repository ({label}).")
}

/// A native CLI is refused because a turn of `label` is running.
pub fn native_cli_refused(label: &str) -> String {
    format!(
        "An Agent-pane turn is already running in this repository ({label}). Stop it before \
         opening a native CLI."
    )
}
