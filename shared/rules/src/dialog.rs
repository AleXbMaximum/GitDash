//! What a simple question says. A dialog with more in it than this has its own type.

use serde::Serialize;
use specta::Type;

/// A question answered with one of its actions, or by closing it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    /// Peers in the order they are drawn. An answer names one by its place here. Empty for a
    /// report that can only be closed.
    pub actions: Vec<Choice>,
    /// None of the actions is the default, so Enter and a countdown start nothing.
    pub no_default: bool,
    pub dismiss: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub label: String,
    /// Drawn as a warning, and never the default button.
    pub danger: bool,
}

impl Confirmation {
    pub fn default_choice(&self) -> Option<u32> {
        if self.no_default {
            return None;
        }
        self.actions
            .iter()
            .position(|a| !a.danger)
            .map(|i| i as u32)
    }

    /// The usual question: one action beside Cancel.
    pub fn one(title: String, message: String, action: &str, danger: bool) -> Self {
        Self {
            title,
            message,
            actions: vec![Choice {
                label: action.to_string(),
                danger,
            }],
            no_default: false,
            dismiss: "Cancel".to_string(),
        }
    }

    /// Something to be told, with nothing to decide.
    pub fn report(title: String, message: String) -> Self {
        Self {
            title,
            message,
            actions: Vec::new(),
            no_default: false,
            dismiss: "Close".to_string(),
        }
    }
}

/// A dialog that ends by itself. Any input holds it for good.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Countdown {
    pub seconds: u32,
    pub then: CountdownEnd,
    /// Said beside it, with `{left}` standing for the seconds that are left.
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum CountdownEnd {
    /// The default action is pressed, exactly as if the user had.
    Act,
    Close,
}

impl Countdown {
    const SECONDS: u32 = 3;

    pub fn to_act() -> Self {
        Self {
            seconds: Self::SECONDS,
            then: CountdownEnd::Act,
            text: "Starts on its own in {left}s — press now to start; any other input holds it."
                .to_string(),
        }
    }

    pub fn to_close() -> Self {
        Self {
            seconds: Self::SECONDS,
            then: CountdownEnd::Close,
            text: "Closes automatically in {left}s — any other input keeps it open.".to_string(),
        }
    }
}

/// A question answered with one or more lines of text and one of its actions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    pub title: String,
    pub message: String,
    /// At least one. The first has the focus.
    pub fields: Vec<Field>,
    /// Drawn after Cancel in this order. The last is the default, which Enter presses. An answer
    /// names one by its place here.
    pub actions: Vec<PromptAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Field {
    /// What a screen reader calls it. Without one, the title names it.
    pub label: Option<String>,
    pub placeholder: String,
    pub initial: String,
    /// No action can be taken while it is empty.
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PromptAction {
    pub label: String,
    /// Said on hover.
    pub hint: Option<String>,
    /// Whether the dialog's subject allows it at all. A moment that is not free is `ready`.
    pub disabled: bool,
}

impl PromptAction {
    pub fn new(label: &str) -> Self {
        Self {
            label: label.to_string(),
            hint: None,
            disabled: false,
        }
    }
}

impl Field {
    pub fn required(placeholder: &str, initial: &str) -> Self {
        Self {
            label: None,
            placeholder: placeholder.to_string(),
            initial: initial.to_string(),
            required: true,
        }
    }
}

impl Prompt {
    pub fn default_choice(&self) -> Option<u32> {
        let (index, action) = self.actions.iter().enumerate().next_back()?;
        (!action.disabled).then_some(index as u32)
    }

    /// The usual question: one name, one action beside Cancel.
    pub fn one(
        title: String,
        message: String,
        placeholder: &str,
        action: &str,
        initial: &str,
    ) -> Self {
        Self {
            title,
            message,
            fields: vec![Field::required(placeholder, initial)],
            actions: vec![PromptAction::new(action)],
        }
    }
}

#[test]
fn only_safe_non_peer_actions_can_be_defaults() {
    let mut question = Confirmation::one("Title".into(), String::new(), "Delete", true);
    assert_eq!(question.default_choice(), None);
    question.actions.push(Choice {
        label: "Save".into(),
        danger: false,
    });
    assert_eq!(question.default_choice(), Some(1));
    question.no_default = true;
    assert_eq!(question.default_choice(), None);
    assert_eq!(
        Confirmation::report(String::new(), String::new()).default_choice(),
        None
    );
}

pub fn waiting_to_quit() -> Confirmation {
    let mut question = Confirmation::report(
        "Waiting to quit".into(),
        "GitDash will quit when the current operation finishes. Cancel quit to keep working."
            .into(),
    );
    question.dismiss = "Cancel quit".into();
    question
}
