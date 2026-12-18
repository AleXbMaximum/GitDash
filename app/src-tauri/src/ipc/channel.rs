//! Tauri channel adapters for framework-independent application sinks.

use tauri::ipc::Channel;

pub(crate) struct StringChannel(Channel<String>);

impl StringChannel {
    pub(crate) fn new(channel: Channel<String>) -> Self {
        Self(channel)
    }
}

impl TerminalOutputSink for StringChannel {
    fn send(&self, text: String) {
        let _ = self.0.send(text);
    }
}
use gitdash_client::ports::terminal::TerminalOutputSink;
