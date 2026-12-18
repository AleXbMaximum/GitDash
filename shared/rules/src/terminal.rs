//! The Terminal tab, worded: the user's own shell, or a provider's CLI they chose to run there.

use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TerminalWording {
    pub title: String,
    /// The title once the session's process has ended.
    pub exited_title: String,
    pub suffix: String,
    /// Written into the terminal when its process ends.
    pub exited_line: String,
    pub end_title: String,
}

impl TerminalWording {
    /// `native_cli` names the provider whose CLI runs here, if one does.
    pub fn of(native_cli: Option<&str>, rel: &str) -> Self {
        let (title, exited_title, suffix) = match native_cli {
            Some(label) => (
                format!("Native CLI — {label}"),
                format!("Native CLI — {label} (exited)"),
                format!("Agent floor does not apply · {rel}"),
            ),
            None => ("Terminal".to_string(), "Terminal".to_string(), rel.to_string()),
        };
        Self {
            title,
            exited_title,
            suffix,
            exited_line: "[the session exited — End session to start a shell]".to_string(),
            end_title: "End this session. The next time you open this tab, a new shell starts"
                .to_string(),
        }
    }
}
