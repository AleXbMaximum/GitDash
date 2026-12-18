//! Talking to a model endpoint directly, with the user's own key.
//!
//! Four families are asked for — Anthropic, OpenAI, Gemini, and whatever server the user points
//! at — and they are **two wire formats, not four**. Anthropic's Messages API is its own shape;
//! everything else answers at `/chat/completions` in OpenAI's, Gemini included through its
//! compatibility endpoint, and so does every local server worth naming. Provider and dialect
//! are separate ideas here for exactly that reason: adding an endpoint is a row of
//! configuration, not another decoder.
//!
//! **No tools, on purpose.** A raw endpoint brings no harness — no sandbox, no permission
//! model, no file access of its own — so giving it tools would mean GitDash building an agent
//! loop and then answering, on behalf of a server it knows nothing about, every safety question
//! the CLI providers already answer for themselves. Text in, text out. `caps()` therefore
//! reports no tiers at all, and the pane draws no tier control rather than one whose two
//! positions would mean the same thing.
//!
//! **No sampling controls, also on purpose.** Current Anthropic models reject `temperature`
//! outright and Gemini is deprecating it; a slider that fails on the newest models of two
//! providers is worse than no slider.

mod decode;
mod http;

use crate::agents::wire;
use gitdash_client::ports::agent_keys::CredentialStore;
use gitdash_client::ports::agent_provider::Provider;
use gitdash_client::ports::agent_provider::Turn;
use gitdash_client::ports::agent_provider::{ChatMessage, ProviderConfig, TurnRequest};
use gitdash_rules::agent_chat::vocabulary::{AgentEvent, CommandPolicy, EndpointAddress, Probe, Problem, ProviderCaps};
use serde_json::{json as jval, Value};

/// How long a single answer may be. The Messages API requires the number and has no "as much
/// as the model allows", so it is spelled once here at a value every current model of every
/// provider accepts, rather than guessed per model.
const MAX_TOKENS: u32 = 8192;

/// The version of the Messages API this file was written against. Anthropic requires it on
/// every request and uses it to keep old callers working, so it is pinned rather than tracked.
const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialect {
    Anthropic,
    OpenAi,
}

pub(super) struct Chat {
    id: String,
    label: String,
    dialect: Dialect,
    custom: bool,
    /// Where to send it when the user has not said otherwise.
    base: &'static str,
    /// What to ask for when no model has been chosen. A starting point the model list replaces,
    /// not a claim about which is best.
    model: &'static str,
    /// Whether to ask for usage on the final chunk. An OpenAI extension: the servers that
    /// implement it report tokens, and a strict server refuses a body carrying a field it does
    /// not know, so it is sent only where it is understood.
    ask_usage: bool,
}

impl Chat {
    pub(super) fn anthropic() -> Self {
        Chat {
            id: "anthropic".into(),
            label: "Anthropic API".into(),
            dialect: Dialect::Anthropic,
            custom: false,
            base: "https://api.anthropic.com",
            model: "claude-sonnet-5",
            ask_usage: false,
        }
    }

    pub(super) fn openai() -> Self {
        Chat {
            id: "openai".into(),
            label: "OpenAI API".into(),
            dialect: Dialect::OpenAi,
            custom: false,
            base: "https://api.openai.com/v1",
            model: "gpt-5.6",
            ask_usage: true,
        }
    }

    /// Gemini through its OpenAI-compatible endpoint rather than its own. One decoder covers it,
    /// its native shape would need a third, and nothing GitDash asks for is missing from the
    /// compatible one.
    pub(super) fn gemini() -> Self {
        Chat {
            id: "gemini".into(),
            label: "Gemini API".into(),
            dialect: Dialect::OpenAi,
            custom: false,
            base: "https://generativelanguage.googleapis.com/v1beta/openai",
            model: "gemini-3.6-flash",
            ask_usage: false,
        }
    }

    /// A server the user added. Everything about it — address, model, whether it wants a key at
    /// all — arrives in the configuration, because there is nothing to know in advance.
    pub(super) fn custom(id: &str) -> Self {
        Chat {
            id: id.to_owned(),
            label: "Custom endpoint".into(),
            dialect: Dialect::OpenAi,
            custom: true,
            base: "",
            model: "",
            ask_usage: false,
        }
    }

    fn is_custom(&self) -> bool {
        self.custom
    }

    fn base_url(&self, cfg: &ProviderConfig) -> String {
        let chosen = cfg
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        chosen.unwrap_or(self.base).trim_end_matches('/').to_owned()
    }

    fn model_name(&self, cfg: &ProviderConfig) -> String {
        let chosen = cfg
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        chosen.unwrap_or(self.model).to_owned()
    }

    /// The headers that carry the key, and the one header that is always required.
    ///
    /// A missing key is not an error here: a server on this machine — Ollama, LM Studio — wants
    /// none and refuses nothing for the lack of one, so the header is simply left off. Whether
    /// the *provider* needs one is decided in `probe`, where it can be said in words.
    fn auth(&self, credentials: &dyn CredentialStore) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if self.dialect == Dialect::Anthropic {
            out.push(("anthropic-version".into(), ANTHROPIC_VERSION.into()));
        }
        let Some(key) = credentials.get(&self.id) else {
            return out;
        };
        match self.dialect {
            Dialect::Anthropic => out.push(("x-api-key".into(), key)),
            Dialect::OpenAi => out.push(("authorization".into(), format!("Bearer {key}"))),
        }
        out
    }
    /// Which models this endpoint has.
    ///
    /// Also the connection test the configuration dialog runs: an address that answers with a
    /// list has proved itself in a way that saving a key never could.
    fn list_models(
        &self,
        cfg: &ProviderConfig,
        credentials: &dyn CredentialStore,
    ) -> Result<Vec<String>, String> {
        let base = self.base_url(cfg);
        if base.is_empty() {
            return Err("This endpoint has no address yet.".into());
        }
        let url = match self.dialect {
            Dialect::Anthropic => format!("{base}/v1/models?limit=1000"),
            Dialect::OpenAi => format!("{base}/models"),
        };

        let body = http::get_json(&url, &self.auth(credentials))?;
        // Both shapes put the list under `data` and the name under `id`. Sorted because the
        // servers disagree about ordering, and a picker that reshuffles between openings is one
        // nobody trusts.
        let mut names: Vec<String> = body
            .get("data")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|m| wire::opt_str(m, "id")).collect())
            .unwrap_or_default();
        names.sort();
        if names.is_empty() {
            return Err(format!("{url} answered, but listed no models."));
        }
        Ok(names)
    }
}

fn caps_for(id: &str, label: &str, endpoint_address: EndpointAddress) -> ProviderCaps {
    ProviderCaps {
        id: id.to_owned(),
        label: label.to_owned(),
        tiers: Vec::new(),
        runs_commands: Vec::new(),
        command_policy: CommandPolicy::None,
        project_settings: false,
        needs_exe: false,
        interactive_cli: false,
        needs_key: true,
        endpoint_address,
        // The endpoint remembers nothing. GitDash holds the transcript and sends it each turn,
        // which is what "resume" would otherwise have meant.
        resumable: false,
    }
}

impl Provider for Chat {
    fn caps(&self) -> ProviderCaps {
        let address = if self.is_custom() {
            EndpointAddress::Editable
        } else {
            EndpointAddress::Fixed
        };
        caps_for(&self.id, &self.label, address)
    }

    fn interactive_executable(&self, _cfg: &ProviderConfig) -> Result<std::path::PathBuf, String> {
        Err(format!("{} has no interactive CLI.", self.label))
    }

    /// Deliberately local. Probing runs at startup and whenever the tab is opened, and a network
    /// round trip per provider on each of those would make opening a tab wait on three servers.
    /// What the configuration can answer is answered here; whether the endpoint actually works
    /// is what the model list in the configuration dialog is for.
    fn probe(&self, cfg: &ProviderConfig, credentials: &dyn CredentialStore) -> Probe {
        let base = self.base_url(cfg);
        let model = self.model_name(cfg);
        let has_key = credentials.get(&self.id).is_some();

        let problem = if base.is_empty() {
            Some("This endpoint has no address yet.".to_owned())
        } else if model.is_empty() {
            Some("No model chosen for this endpoint.".to_owned())
        } else if !has_key && !self.is_custom() {
            // Only the built-in providers are known to require one. A custom endpoint may be a
            // server on this machine that wants no key, and refusing to talk to it until one is
            // invented would be GitDash being wrong out loud.
            Some(format!(
                "{} needs an API key. It is kept on this machine in a file only you can read, \
                 and is never shown again once saved.",
                self.label
            ))
        } else {
            None
        };

        Probe {
            caps: self.caps(),
            origin: base,
            version: model,
            detail: if has_key {
                "Key saved".into()
            } else {
                "No key".into()
            },
            problem: problem.map(|message| Problem::Unconfigured { message }),
        }
    }

    fn run(
        &self,
        cfg: &ProviderConfig,
        req: &TurnRequest,
        credentials: &dyn CredentialStore,
        turn: &Turn,
    ) -> Result<(), String> {
        let base = self.base_url(cfg);
        let model = self.model_name(cfg);
        if base.is_empty() || model.is_empty() {
            return Err("This endpoint still needs an address and a model.".into());
        }

        // The transcript is the state. `history` is what was said before this message, and the
        // prompt is appended here so the two cannot disagree about what was actually sent.
        let mut messages: Vec<Value> = req
            .history
            .iter()
            .map(|m: &ChatMessage| jval!({ "role": role(&m.role), "content": m.text }))
            .collect();
        messages.push(jval!({ "role": "user", "content": req.prompt }));

        // There is no conversation on the far side to resume, so this names the one GitDash is
        // keeping. Reported anyway, because everything above hangs "has started" off it.
        turn.emit(AgentEvent::Started {
            session: req.session.clone().unwrap_or_else(|| self.id.clone()),
            model: Some(model.clone()),
            tools: Vec::new(),
        });

        let (url, body) = match self.dialect {
            Dialect::Anthropic => (
                format!("{base}/v1/messages"),
                jval!({
                    "model": model,
                    "max_tokens": MAX_TOKENS,
                    "stream": true,
                    "messages": messages,
                }),
            ),
            Dialect::OpenAi => {
                let mut body = jval!({ "model": model, "stream": true, "messages": messages });
                if self.ask_usage {
                    body["stream_options"] = jval!({ "include_usage": true });
                }
                (format!("{base}/chat/completions"), body)
            }
        };

        let mut reply = decode::Reply::default();
        let dialect = self.dialect;
        http::post_sse(
            &url,
            &self.auth(credentials),
            &body.to_string(),
            turn,
            &mut |event, turn| {
                let emit = &mut |e| turn.emit(e);
                match dialect {
                    Dialect::Anthropic => decode::anthropic(event, emit, &mut reply),
                    Dialect::OpenAi => decode::openai(event, emit, &mut reply),
                }
            },
        )?;

        // A stream that stopped without saying so still ends the turn. Otherwise the pane spins
        // forever on a provider that simply closed the connection.
        reply.finish(&mut |e| turn.emit(e));
        Ok(())
    }

    fn models(
        &self,
        cfg: &ProviderConfig,
        credentials: &dyn CredentialStore,
    ) -> Result<Vec<String>, String> {
        self.list_models(cfg, credentials)
    }
}

/// Only two roles cross the wire. Anything else in stored history — a note the interface wrote,
/// a role from a later version — is sent as the user's own words rather than dropped, because
/// losing a turn silently would change what the model is answering.
fn role(raw: &str) -> &str {
    if raw == "assistant" {
        "assistant"
    } else {
        "user"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_endpoint_address_never_ends_up_with_two_slashes() {
        let cfg = ProviderConfig {
            base_url: Some("http://localhost:11434/v1/".into()),
            ..ProviderConfig::default()
        };
        assert_eq!(
            Chat::custom("custom:x").base_url(&cfg),
            "http://localhost:11434/v1"
        );
    }

    #[test]
    fn a_blank_setting_falls_back_rather_than_blanking_the_endpoint() {
        let cfg = ProviderConfig {
            base_url: Some("   ".into()),
            model: Some("".into()),
            ..ProviderConfig::default()
        };
        let openai = Chat::openai();
        assert_eq!(openai.base_url(&cfg), "https://api.openai.com/v1");
        assert_eq!(openai.model_name(&cfg), "gpt-5.6");
    }

    #[test]
    fn a_custom_endpoint_with_no_address_is_unconfigured_rather_than_broken() {
        let chat = Chat::custom("custom:abc");
        assert!(chat.base_url(&ProviderConfig::default()).is_empty());
    }

    #[test]
    fn capabilities_distinguish_fixed_and_user_supplied_addresses() {
        assert_eq!(
            Chat::openai().caps().endpoint_address,
            EndpointAddress::Fixed
        );
        assert_eq!(
            Chat::custom("custom:abc").caps().endpoint_address,
            EndpointAddress::Editable
        );
        assert_eq!(Chat::openai().caps().command_policy, CommandPolicy::None);
    }

    #[test]
    fn only_the_two_roles_the_wire_knows_are_ever_sent() {
        assert_eq!(role("assistant"), "assistant");
        assert_eq!(role("user"), "user");
        assert_eq!(
            role("note"),
            "user",
            "a turn dropped silently changes what is being answered"
        );
    }
}
