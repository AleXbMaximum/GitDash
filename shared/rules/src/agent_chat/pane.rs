//! The Agent tab, worded: which agent answers, what it may do, and what to do when it cannot.
//!
//! Nothing here names a provider. Every difference between them arrives as `ProviderCaps`, and
//! each one turns a control on or off.

use super::tiers::{runs_commands, tier_help, tier_name};
use super::transcript::Activity;
use super::vocabulary::{EndpointAddress, Probe, Problem, ProviderCaps, Tier};
use crate::dialog::{Confirmation, Prompt};
use crate::platform::DesktopPlatform;
use serde::Serialize;
use specta::Type;

pub struct Input<'a> {
    pub path: &'a str,
    pub rel: &'a str,
    /// Every provider there is, in the order the picker lists them.
    pub providers: &'a [ProviderCaps],
    /// The one answering here.
    pub caps: &'a ProviderCaps,
    pub probe: Option<&'a Probe>,
    pub tier: Tier,
    pub project_settings: bool,
    pub streaming: bool,
    pub has_blocks: bool,
    pub platform: DesktopPlatform,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct AgentPane {
    pub path: String,
    pub provider: String,
    pub label: String,
    /// A turn is running, so the conversation cannot be switched or started again.
    pub streaming: bool,
    pub picker: Picker,
    /// Nothing when there is only one thing the agent may do here.
    pub tiers: Option<TierBar>,
    /// Nothing when the provider cannot load a repository's own configuration.
    pub project_settings: Option<Toggle>,
    pub new_conversation: Button,
    /// What the provider calls itself, once it has answered a probe.
    pub version: Option<Labelled>,
    /// Why it cannot be used, in place of the conversation.
    pub problem: Option<ProblemView>,
    pub composer: Composer,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Picker {
    pub title: String,
    pub items: Vec<PickerItem>,
    /// Shown for a provider that needs a key.
    pub configure: Option<String>,
    pub add: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PickerItem {
    pub id: String,
    pub label: String,
    pub checked: bool,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TierBar {
    pub label: String,
    pub choices: Vec<TierChoice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct TierChoice {
    pub tier: Tier,
    pub name: String,
    pub help: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Toggle {
    pub on: bool,
    pub label: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Button {
    pub enabled: bool,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Labelled {
    pub text: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ProblemView {
    pub title: String,
    pub message: String,
    pub fix: Option<Fix>,
}

/// The one thing that gets a provider working again, where there is one.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Fix {
    ChooseExecutable { label: String },
    CopyCommand { label: String, command: String },
    Configure { label: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Composer {
    pub label: String,
    pub placeholder: String,
    pub stop_title: String,
    pub send_title: String,
}

impl AgentPane {
    pub fn of(input: &Input) -> Self {
        let caps = input.caps;
        let label = &caps.label;
        let items = input.providers.iter().map(|provider| {
            let checked = provider.id == caps.id;
            PickerItem {
                id: provider.id.clone(),
                label: provider.label.clone(),
                checked,
                title: (!checked).then(|| {
                    "Switching starts a new conversation — the one you have cannot be handed over"
                        .to_string()
                }),
            }
        });
        let tiers = (caps.tiers.len() > 1).then(|| TierBar {
            label: "What the agent may do".to_string(),
            choices: caps
                .tiers
                .iter()
                .map(|&tier| TierChoice {
                    tier,
                    name: tier_name(tier).to_string(),
                    help: tier_help(caps, tier),
                    on: tier == input.tier,
                })
                .collect(),
        });
        let project_settings = caps.project_settings.then(|| {
            if input.project_settings {
                Toggle {
                    on: true,
                    label: "Repository settings on".to_string(),
                    title: "This repository's own agent configuration is being loaded — press \
                            to stop"
                        .to_string(),
                }
            } else {
                Toggle {
                    on: false,
                    label: "Repository settings".to_string(),
                    title: "Load this repository's own agent configuration and instructions"
                        .to_string(),
                }
            }
        });
        let version = input
            .probe
            .filter(|probe| probe.problem.is_none())
            .map(|probe| Labelled {
                text: probe.version.clone(),
                title: format!("{}\n{}", probe.origin, probe.detail),
            });
        let problem = input
            .probe
            .and_then(|probe| probe.problem.as_ref())
            .map(|problem| problem_view(caps, problem));
        Self {
            path: input.path.to_string(),
            provider: caps.id.clone(),
            label: label.clone(),
            streaming: input.streaming,
            picker: Picker {
                title: "Which agent answers here".to_string(),
                items: items.collect(),
                configure: caps.needs_key.then(|| format!("Configure {label}…")),
                add: "Add a model endpoint…".to_string(),
            },
            tiers,
            project_settings,
            new_conversation: Button {
                enabled: !input.streaming && input.has_blocks,
                title: "Forget this conversation and start again. Every turn replays the whole \
                        of it, so a long one costs more than a short one"
                    .to_string(),
            },
            version,
            problem,
            composer: Composer {
                label: format!("Ask {label} about {}", input.rel),
                placeholder: format!("Ask {label} about {}…", input.rel),
                stop_title: "Stop this turn (Escape)".to_string(),
                send_title: format!("Send ({}⏎)", accelerator(input.platform)),
            },
        }
    }
}

fn accelerator(platform: DesktopPlatform) -> &'static str {
    match platform {
        DesktopPlatform::Macos => "⌘",
        DesktopPlatform::Windows | DesktopPlatform::Linux => "Ctrl+",
        DesktopPlatform::Other => "Shortcut+",
    }
}

fn problem_view(caps: &ProviderCaps, problem: &Problem) -> ProblemView {
    let label = &caps.label;
    let (title, message, fix) = match problem {
        Problem::Missing { message } => (
            format!("{label} isn't installed"),
            message,
            caps.needs_exe.then(|| Fix::ChooseExecutable {
                label: "Choose the executable…".to_string(),
            }),
        ),
        Problem::SignedOut { message, command } => (
            format!("{label} isn't signed in"),
            message,
            Some(Fix::CopyCommand {
                label: format!("Copy `{command}`"),
                command: command.clone(),
            }),
        ),
        Problem::Unconfigured { message } => (
            format!("{label} isn't set up yet"),
            message,
            Some(Fix::Configure {
                label: "Configure…".to_string(),
            }),
        ),
        Problem::Broken { message } => (format!("{label} isn't answering"), message, None),
    };
    ProblemView {
        title,
        message: message.clone(),
        fix,
    }
}

/// A probe that could not even be asked, because the provider is not known or its program could
/// not be run.
pub fn unanswered_probe(caps: ProviderCaps, message: String) -> Probe {
    Probe {
        caps,
        origin: String::new(),
        version: String::new(),
        detail: String::new(),
        problem: Some(Problem::Broken { message }),
    }
}

/// What an endpoint's settings look like while they are being edited.
pub struct ConfigInput<'a> {
    pub caps: &'a ProviderCaps,
    pub probe: Option<&'a Probe>,
    pub base_url: &'a str,
    pub model: &'a str,
    pub has_key: bool,
    pub models: &'a [String],
    pub listing: bool,
    /// What the last listing said.
    pub listed: Option<&'a str>,
}

/// Where a direct endpoint gets its address, its model and its key.
///
/// The key goes in and never comes back: the view says only whether one is stored.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub provider: String,
    pub title: String,
    pub address: Address,
    pub model: String,
    pub model_placeholder: String,
    pub models: Vec<String>,
    pub key_placeholder: String,
    pub message: String,
    pub listing: bool,
    pub list_label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Address {
    None,
    /// The adapter owns it, so it is shown and not offered for editing.
    Fixed {
        origin: String,
    },
    Editable {
        value: String,
        placeholder: String,
    },
}

impl AgentConfig {
    pub fn of(input: &ConfigInput) -> Self {
        let caps = input.caps;
        let origin = input.probe.map(|probe| probe.origin.clone());
        let address = match caps.endpoint_address {
            EndpointAddress::None => Address::None,
            EndpointAddress::Fixed => Address::Fixed {
                origin: origin.unwrap_or_default(),
            },
            EndpointAddress::Editable => Address::Editable {
                value: input.base_url.to_string(),
                placeholder: "http://localhost:11434/v1".to_string(),
            },
        };
        Self {
            provider: caps.id.clone(),
            title: format!("Configure {}", caps.label),
            address,
            model: input.model.to_string(),
            model_placeholder: input
                .probe
                .map(|probe| probe.version.clone())
                .unwrap_or_default(),
            models: input.models.to_vec(),
            key_placeholder: if input.has_key {
                "Saved — type to replace"
            } else {
                "Not set"
            }
            .to_string(),
            message: input.listed.map(str::to_string).unwrap_or_else(|| {
                "The key is written to a file beside your settings that only you can read, and \
                 is never shown again. Requests are made by GitDash itself, so it never reaches \
                 the browser side of this window."
                    .to_string()
            }),
            listing: input.listing,
            list_label: if input.listing {
                "Listing…"
            } else {
                "List models"
            }
            .to_string(),
        }
    }
}

/// What a listing found, said in the dialog.
pub fn listed(found: usize) -> String {
    format!("{found} models")
}

/// What the list says about an agent at work in a repository.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct AgentMark {
    pub path: String,
    pub activity: Activity,
    pub text: String,
    pub title: String,
}

impl AgentMark {
    pub fn of(path: &str, activity: Activity) -> Self {
        let (text, title) = match activity {
            Activity::Running => (
                "agent running",
                "An agent is answering in this repository. Open Details ▸ Agent to watch it, or \
                 to stop it",
            ),
            Activity::Failed => (
                "agent failed",
                "The last agent turn here ended in an error. Open Details ▸ Agent to read what it \
                 said",
            ),
        };
        Self {
            path: path.to_string(),
            activity,
            text: text.to_string(),
            title: title.to_string(),
        }
    }
}

/// Asked instead of setting a tier that brings a shell: the grant is made knowingly, never by
/// clicking one more segment along.
pub fn command_grant(caps: &ProviderCaps, rel: &str, tier: Tier) -> Option<Confirmation> {
    runs_commands(caps, tier).then(|| {
        Confirmation::one(
            format!("Let {} run commands in {rel}?", caps.label),
            super::tiers::command_grant_message(caps),
            "Let it run commands",
            true,
        )
    })
}

pub fn project_settings_grant(caps: &ProviderCaps, rel: &str) -> Confirmation {
    Confirmation::one(
        format!("Load {rel}'s own agent settings?"),
        format!(
            "{} would then read this repository's own configuration and instructions, instead \
             of only your own settings.\n\n\
             That configuration can include hooks, which are shell commands that run \
             automatically — they are outside the tool system, so the agent having no shell \
             does not stop them. Turn this on only for repositories whose contents you trust as \
             much as your own machine.",
            caps.label
        ),
        "Load them",
        true,
    )
}

/// The default label for an endpoint the user did not name.
pub const UNNAMED_ENDPOINT: &str = "Custom endpoint";

pub fn add_endpoint() -> Prompt {
    Prompt::one(
        "Add a model endpoint".to_string(),
        "Any server that answers at /chat/completions the way OpenAI's does — Ollama, \
         LM Studio, OpenRouter, vLLM, or one of your own.\n\n\
         Give it a name here; its address and model come next."
            .to_string(),
        "Local Ollama",
        "Add",
        "",
    )
}
