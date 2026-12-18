//! The Git output pane: what GitDash actually ran.
//!
//! Every other surface reports outcomes. This one reports commands, because when an outcome is
//! surprising the next question is what was run, against which repository, and what Git said.

use crate::time::LocalTime;
use serde::Serialize;
use specta::Type;

/// One engine call as the pane draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct GitLogRow {
    /// When it started, on the user's clock.
    pub time: String,
    pub command: String,
    /// Said on hover.
    pub hint: String,
    /// What opens under the row. Without it there is nothing more to show.
    pub detail: Option<String>,
    /// How many Git commands it ran, when tracing recorded any.
    pub git_count: Option<String>,
    pub duration: String,
}

/// What the pane says around its rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct GitLogWords {
    pub title: String,
    pub message: String,
    pub tracing: String,
    pub clear: String,
    pub empty: String,
    pub close: String,
}

pub fn words() -> GitLogWords {
    GitLogWords {
        title: "Git output".to_string(),
        message: "Every engine call this session made, newest first. Turn on tracing to record \
                  the git commands behind each one — it costs a line per git process, so it stays \
                  off until asked for."
            .to_string(),
        tracing: "Trace git commands".to_string(),
        clear: "Clear".to_string(),
        empty: "Nothing yet — the next engine call appears here.".to_string(),
        close: "Close".to_string(),
    }
}

/// What one call recorded. The arguments and texts have had their secrets removed.
pub struct Call<'a> {
    pub arguments: &'a [String],
    pub at: LocalTime,
    pub second: u8,
    pub millis: u32,
    pub git: &'a [String],
    pub notes: &'a str,
    pub out: &'a str,
}

pub fn row(call: &Call<'_>) -> GitLogRow {
    let command = command_line(call.arguments);
    // The answer counts as detail too: a call whose whole answer went to stdout would otherwise
    // open to nothing, and the pane promises to say what Git said back.
    let lines: Vec<&str> = call
        .git
        .iter()
        .map(String::as_str)
        .chain([call.notes, call.out])
        .filter(|line| !line.is_empty())
        .collect();
    let detail = (!lines.is_empty()).then(|| lines.join("\n"));
    let more = if detail.is_some() {
        "Show what git ran"
    } else {
        "Nothing more was recorded for this call"
    };
    GitLogRow {
        time: clock(call.at, call.second),
        hint: format!("{command}\n\n{more}"),
        command,
        detail,
        git_count: (!call.git.is_empty()).then(|| format!("{} git", call.git.len())),
        duration: format!("{}ms", call.millis),
    }
}

/// The arguments as a command line, with the roots folded away: `--root` is on every call, and
/// repeating it would push the part that differs off the end of the line.
pub fn command_line(arguments: &[String]) -> String {
    let mut parts = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if word == "--root" {
            words.next();
            continue;
        }
        parts.push(word.as_str());
    }
    format!("gitdash {}", parts.join(" "))
}

/// `10:13:22 PM`.
pub fn clock(at: LocalTime, second: u8) -> String {
    let hour = match at.hour % 12 {
        0 => 12,
        hour => hour,
    };
    let half = if at.hour < 12 { "AM" } else { "PM" };
    format!("{hour}:{:02}:{second:02} {half}", at.minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    const AT: LocalTime = LocalTime {
        year: 2026,
        month: 12,
        day: 16,
        hour: 0,
        minute: 5,
    };

    struct Case {
        name: &'static str,
        git: &'static [&'static str],
        notes: &'static str,
        out: &'static str,
        detail: Option<&'static str>,
        count: Option<&'static str>,
    }

    #[test]
    fn a_row_says_what_ran_and_what_came_back() {
        let arguments = texts(&["--root", "/code", "--json", "--probe", "--root", "/x"]);
        let cases = [
            Case {
                name: "nothing more",
                git: &[],
                notes: "",
                out: "",
                detail: None,
                count: None,
            },
            Case {
                name: "traced",
                git: &["[git] git status", "[git] git log"],
                notes: "",
                out: "",
                detail: Some("[git] git status\n[git] git log"),
                count: Some("2 git"),
            },
            Case {
                name: "an answer",
                git: &[],
                notes: "slow",
                out: "stdout: JSON object (content not retained)",
                detail: Some("slow\nstdout: JSON object (content not retained)"),
                count: None,
            },
        ];
        for case in cases {
            let name = case.name;
            let git = texts(case.git);
            let row = row(&Call {
                arguments: &arguments,
                at: AT,
                second: 7,
                millis: 42,
                git: &git,
                notes: case.notes,
                out: case.out,
            });
            assert_eq!(row.command, "gitdash --json --probe", "{name}");
            assert_eq!(row.time, "12:05:07 AM", "{name}");
            assert_eq!(row.duration, "42ms", "{name}");
            assert_eq!(row.detail.as_deref(), case.detail, "{name}");
            assert_eq!(row.git_count.as_deref(), case.count, "{name}");
            let more = if case.detail.is_some() {
                "Show what git ran"
            } else {
                "Nothing more was recorded for this call"
            };
            assert_eq!(
                row.hint,
                format!("gitdash --json --probe\n\n{more}"),
                "{name}"
            );
        }
    }
}
