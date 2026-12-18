//! Shared formatting for human-readable console output.

use crate::domain::operation::{OpResult, Tone};
use std::io::IsTerminal;

pub fn glyph(result: &OpResult) -> &'static str {
    match result.status.tone() {
        Tone::Ok => "✔",
        Tone::Neutral => "=",
        Tone::Warning => "!",
        Tone::Failed => "✗",
    }
}

/// Which slot this tone occupies in the summary counts.
pub fn tone_bucket(tone: Tone) -> usize {
    match tone {
        Tone::Ok => 0,
        Tone::Neutral => 1,
        Tone::Warning => 2,
        Tone::Failed => 3,
    }
}

/// Terminal colours. All empty strings when not a terminal — no escape sequence may leak
/// out when the output is piped.
pub struct Style {
    pub reset: &'static str,
    pub dim: &'static str,
    pub green: &'static str,
    pub yellow: &'static str,
    pub red: &'static str,
    pub bold: &'static str,
    pub cyan: &'static str,
}

impl Style {
    /// Whether colour is wanted at all.
    ///
    /// Being a terminal is necessary but not sufficient: `NO_COLOR` (any value, even empty)
    /// and `TERM=dumb` are both settled conventions for "write no escape sequences", and a
    /// tool that ignores them is one the user has no way to quieten. `CLICOLOR=0` is the
    /// BSD/macOS spelling of the same request, which is worth honouring on the platform it
    /// comes from.
    fn wanted() -> bool {
        if std::env::var_os("NO_COLOR").is_some() {
            return false;
        }
        if std::env::var("TERM").is_ok_and(|t| t == "dumb") {
            return false;
        }
        if std::env::var("CLICOLOR").is_ok_and(|v| v == "0") {
            return false;
        }
        std::io::stdout().is_terminal()
    }

    pub fn detect() -> Self {
        if Self::wanted() {
            Style {
                reset: "\x1b[0m",
                dim: "\x1b[2m",
                green: "\x1b[32m",
                yellow: "\x1b[33m",
                red: "\x1b[31m",
                bold: "\x1b[1m",
                cyan: "\x1b[36m",
            }
        } else {
            Style {
                reset: "",
                dim: "",
                green: "",
                yellow: "",
                red: "",
                bold: "",
                cyan: "",
            }
        }
    }
}
