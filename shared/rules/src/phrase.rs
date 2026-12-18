//! A sentence in which a few words are set apart, such as a command name.

use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[serde(transparent)]
pub struct Phrase(pub Vec<Span>);

#[cfg(feature = "uniffi")]
uniffi::custom_newtype!(Phrase, Vec<Span>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub text: String,
    pub mark: Mark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Mark {
    Plain,
    /// Something typed or run, such as `gh`.
    Code,
    Strong,
}

impl Phrase {
    pub fn plain(text: impl Into<String>) -> Self {
        Self(Vec::new()).and(text)
    }

    pub fn and(self, text: impl Into<String>) -> Self {
        self.with(text, Mark::Plain)
    }

    pub fn code(self, text: impl Into<String>) -> Self {
        self.with(text, Mark::Code)
    }

    pub fn strong(self, text: impl Into<String>) -> Self {
        self.with(text, Mark::Strong)
    }

    /// The words alone, as a screen reader or a test reads them.
    pub fn text(&self) -> String {
        self.0.iter().map(|span| span.text.as_str()).collect()
    }

    fn with(mut self, text: impl Into<String>, mark: Mark) -> Self {
        self.0.push(Span {
            text: text.into(),
            mark,
        });
        self
    }
}
