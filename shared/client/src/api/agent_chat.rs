//! Talking to an agent about the repository open in Details, and the providers that can answer.

use crate::features::agent_chat;
use crate::store::Ctx;
use gitdash_rules::agent_chat::pane::{AgentConfig, AgentPane};
use gitdash_rules::agent_chat::vocabulary::Tier;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    /// The Agent tab of the repository open in Details. Nothing when Details is closed.
    pub pane: Option<AgentPane>,
    /// The settings of one provider, while they are open.
    pub config: Option<AgentConfig>,
    /// The providers whose own CLI the repository menu can open.
    pub chat_with: Vec<ChatWith>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ChatWith {
    pub provider: String,
    pub label: String,
    pub title: String,
}

/// An API key on its way to be stored. It is never shown, written to a log or echoed in an error,
/// so it does not even print.
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(transparent)]
pub struct Secret(pub(crate) String);

// It crosses from Swift as plain text, and only into this type.
#[cfg(feature = "uniffi")]
uniffi::custom_type!(Secret, String, {
    lower: |secret| secret.0,
    try_lift: |text| Ok(Secret(text)),
});

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret(…)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentChatIntent {
    /// Ask whether a provider can answer right now. The pane asks each time it is shown.
    ProbeAgent {
        provider: String,
    },
    /// Starts a new conversation.
    SetAgentProvider {
        path: String,
        provider: String,
    },
    /// A tier that runs commands asks first.
    SetAgentTier {
        path: String,
        tier: Tier,
    },
    /// Turning it on asks first.
    SetAgentProjectSettings {
        path: String,
        on: bool,
    },
    NewAgentConversation {
        path: String,
    },
    SendAgent {
        path: String,
        prompt: String,
    },
    StopAgent {
        path: String,
    },
    SetAgentExe {
        provider: String,
        path: String,
    },
    /// Asks for its name, then opens its settings.
    AddAgentEndpoint,
    ConfigureAgent {
        provider: String,
    },
    CloseAgentConfig,
    /// `key` only when one was typed: an untouched field keeps the stored key, an emptied one
    /// clears it.
    SaveAgentConfig {
        provider: String,
        base_url: String,
        model: String,
        key: Option<Secret>,
    },
    /// Saves what is in the fields, then asks the endpoint for its models.
    ListAgentModels {
        provider: String,
        base_url: String,
        model: String,
        key: Option<Secret>,
    },
    /// Asks first, then starts the provider's own CLI in the repository's terminal.
    ChatWith {
        path: String,
        provider: String,
    },
}

impl AgentChatIntent {
    pub(super) fn perform(self, ctx: &Ctx) {
        let here = ctx.clone();
        match self {
            Self::ProbeAgent { provider } => agent_chat::probe(ctx, &provider),
            Self::SetAgentProvider { path, provider } => {
                agent_chat::set_provider(ctx, &path, &provider)
            }
            Self::SetAgentTier { path, tier } => agent_chat::set_tier(ctx, &path, tier),
            Self::SetAgentProjectSettings { path, on } => {
                agent_chat::set_project_settings(ctx, &path, on)
            }
            Self::NewAgentConversation { path } => agent_chat::new_conversation(ctx, &path),
            Self::SendAgent { path, prompt } => agent_chat::send(ctx, &path, &prompt),
            Self::StopAgent { path } => agent_chat::stop(ctx, &path),
            Self::SetAgentExe { provider, path } => agent_chat::set_exe(ctx, &provider, path),
            Self::AddAgentEndpoint => agent_chat::add_endpoint(ctx),
            Self::ConfigureAgent { provider } => agent_chat::configure(ctx, &provider),
            Self::CloseAgentConfig => agent_chat::close_config(ctx),
            Self::SaveAgentConfig {
                provider,
                base_url,
                model,
                key,
            } => ctx.spawn(agent_chat::save_config(
                here, provider, base_url, model, key,
            )),
            Self::ListAgentModels {
                provider,
                base_url,
                model,
                key,
            } => ctx.spawn(agent_chat::list_models(
                here, provider, base_url, model, key,
            )),
            Self::ChatWith { path, provider } => {
                agent_chat::native_cli::chat_with(ctx, &path, &provider)
            }
        }
    }
}
