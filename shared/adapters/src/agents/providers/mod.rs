//! Registry of provider identities and adapter implementations.

pub(crate) mod chat;
pub(crate) mod claude;
pub(crate) mod codex;

use chat::Chat;
use gitdash_rules::agent_chat::vocabulary::ProviderCaps;
use gitdash_client::ports::agent_provider::{Provider, ProviderCatalog};

const CUSTOM_PREFIX: &str = "custom:";

#[derive(Clone, Copy)]
enum BuiltIn {
    Claude,
    Codex,
    Anthropic,
    OpenAi,
    Gemini,
}

const BUILT_INS: [BuiltIn; 5] = [
    BuiltIn::Claude,
    BuiltIn::Codex,
    BuiltIn::Anthropic,
    BuiltIn::OpenAi,
    BuiltIn::Gemini,
];

impl BuiltIn {
    fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
        }
    }

    fn provider(self) -> Box<dyn Provider> {
        match self {
            Self::Claude => Box::new(claude::Claude),
            Self::Codex => Box::new(codex::Codex),
            Self::Anthropic => Box::new(Chat::anthropic()),
            Self::OpenAi => Box::new(Chat::openai()),
            Self::Gemini => Box::new(Chat::gemini()),
        }
    }
}

fn built_in(id: &str) -> Option<BuiltIn> {
    BUILT_INS.iter().copied().find(|entry| entry.id() == id)
}

pub struct Catalog;

impl ProviderCatalog for Catalog {
    fn lookup(&self, id: &str) -> Result<Box<dyn Provider>, String> {
        if let Some(entry) = built_in(id) {
            return Ok(entry.provider());
        }
        if id.starts_with(CUSTOM_PREFIX) {
            return Ok(Box::new(Chat::custom(id)));
        }
        Err(format!("No agent provider is called `{id}`."))
    }

    fn caps(&self) -> Vec<ProviderCaps> {
        BUILT_INS
            .iter()
            .copied()
            .map(|entry| entry.provider().caps())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capability_list_is_the_registry_in_order() {
        assert_eq!(
            Catalog
                .caps()
                .into_iter()
                .map(|caps| caps.id)
                .collect::<Vec<_>>(),
            ["claude", "codex", "anthropic", "openai", "gemini"]
        );
    }

    #[test]
    fn only_the_custom_namespace_creates_an_unregistered_endpoint() {
        assert!(Catalog.lookup("custom:local").is_ok());
        assert!(Catalog.lookup("local").is_err());
    }

    #[test]
    fn only_native_cli_providers_offer_the_terminal_menu() {
        let offered: Vec<(String, String)> = Catalog
            .caps()
            .into_iter()
            .filter(|caps| caps.interactive_cli)
            .map(|caps| (caps.id, caps.label))
            .collect();
        assert_eq!(
            offered,
            vec![
                ("claude".into(), "Claude Code".into()),
                ("codex".into(), "Codex".into())
            ]
        );
    }
}
