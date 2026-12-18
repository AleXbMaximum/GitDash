//! The providers there are, how each is reached, and whether each can answer right now.

use super::{sessions, Configuring, CustomEndpoint, Endpoint};
use crate::api::agent_chat::Secret;
use crate::api::window::DialogKind;
use crate::dialogs::{self, Dialog};
use crate::settings;
use crate::store::Ctx;
use gitdash_rules::agent_chat::pane::{self, unanswered_probe, UNNAMED_ENDPOINT};
use gitdash_rules::agent_chat::vocabulary::ProviderCaps;
use serde_json::json;

/// Read the providers, which keys are stored, and the transcripts kept from the last run. Then
/// ask the default provider whether it can answer.
pub(crate) async fn start(ctx: Ctx) {
    ctx.spawn(sessions::load_log(ctx.clone()));
    load(&ctx).await;
    let default = ctx.read(|state| state.agent_chat.default_provider.clone());
    probe(&ctx, &default);
}

/// The built-in providers, followed by the endpoints the user added.
async fn load(ctx: &Ctx) {
    let custom = ctx.read(|state| state.agent_chat.custom.clone());
    let found = ctx
        .blocking(move |ports| {
            let mut providers = ports.agents.caps();
            for entry in custom {
                if let Ok(found) = ports.agents.lookup(&entry.id) {
                    let label = entry.label;
                    providers.push(ProviderCaps {
                        label,
                        ..found.caps()
                    });
                }
            }
            let keyed = providers
                .iter()
                .filter(|caps| caps.needs_key && ports.agent_keys.present(&caps.id))
                .map(|caps| caps.id.clone())
                .collect();
            Ok((providers, keyed))
        })
        .await;
    let Ok((providers, keyed)) = found else {
        return;
    };
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        chat.providers = Some(providers);
        chat.keyed = keyed;
        chat.vet_restored();
        chat.changed = true;
    });
}

/// Ask whether a provider can be used right now, and what it is. "Not installed" and "not signed
/// in" are answers the pane draws; only a provider nobody knows fails to be asked.
pub(crate) fn probe(ctx: &Ctx, provider: &str) {
    let provider = provider.to_string();
    let (caps, config) = ctx.read(|state| {
        let chat = &state.agent_chat;
        (chat.caps(&provider), chat.config(&provider))
    });
    let here = ctx.clone();
    ctx.spawn(async move {
        let asked = provider.clone();
        let probe = here
            .blocking(move |ports| {
                let found = ports.agents.lookup(&asked)?;
                Ok(found.probe(&config, ports.agent_keys.as_ref()))
            })
            .await
            .unwrap_or_else(|error| unanswered_probe(caps, error));
        here.update(|state| {
            let chat = &mut state.agent_chat;
            chat.probes.insert(provider, probe);
            chat.changed = true;
        });
    });
}

pub(crate) fn set_exe(ctx: &Ctx, provider: &str, path: String) {
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        chat.exes.insert(provider.to_string(), path);
    });
    save(ctx);
    probe(ctx, provider);
}

/// The provider settings, all of them, as they are now.
pub(super) fn save(ctx: &Ctx) {
    let values = ctx.read(|state| {
        let chat = &state.agent_chat;
        [
            ("agentExes", json!(chat.exes)),
            ("agentDefault", json!(chat.default_provider)),
            ("agentEndpoints", json!(chat.endpoints)),
            ("agentCustom", json!(chat.custom)),
        ]
    });
    settings::save(ctx, values);
}

/// Ask for the name of an endpoint to add. Its address and model are asked for next.
pub(crate) fn add_endpoint(ctx: &Ctx) {
    dialogs::ask(ctx, |_| {
        Some(Dialog::prompt(
            DialogKind::AddAgentEndpoint,
            pane::add_endpoint(),
            |ctx, texts, _| {
                let name = texts.into_iter().next().unwrap_or_default();
                let here = ctx.clone();
                ctx.spawn(async move { added(&here, name).await });
            },
        ))
    });
}

async fn added(ctx: &Ctx, name: String) {
    let id = format!("custom:{}", base36(ctx.ports().clock.wall_millis()));
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let label = if name.is_empty() {
            UNNAMED_ENDPOINT.to_string()
        } else {
            name
        };
        chat.custom.push(CustomEndpoint {
            id: id.clone(),
            label,
        });
        chat.endpoints.insert(id.clone(), Endpoint::default());
    });
    save(ctx);
    load(ctx).await;
    configure(ctx, &id);
}

/// Hidden ids keep a renamed endpoint attached to its key and settings. Time makes them unique
/// for anything a person can add by hand.
fn base36(mut number: i64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(number.rem_euclid(36)) as usize]);
        number = number.div_euclid(36);
        if number <= 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Open the settings of one provider, which need not be the one answering.
pub(crate) fn configure(ctx: &Ctx, provider: &str) {
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        chat.configuring = Some(Configuring {
            provider: provider.to_string(),
            models: Vec::new(),
            listing: false,
            listed: None,
        });
        chat.changed = true;
    });
}

pub(crate) fn close_config(ctx: &Ctx) {
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        chat.configuring = None;
        chat.changed = true;
    });
}

/// Keep the address and model, and the key when one was typed. An untouched key field is not an
/// instruction to clear the key; only an emptied one is. A key that could not be stored leaves
/// the dialog open to say so.
pub(crate) async fn save_config(
    ctx: Ctx,
    provider: String,
    base_url: String,
    model: String,
    key: Option<Secret>,
) {
    if keep_endpoint(&ctx, &provider, &base_url, &model, key).await {
        ctx.update(|state| {
            let chat = &mut state.agent_chat;
            if chat.configuring.as_ref().is_some_and(|c| c.provider == provider) {
                chat.configuring = None;
                chat.changed = true;
            }
        });
    }
    probe(&ctx, &provider);
}

/// Listing the models is the connection test: a list that comes back proves the address, the key
/// and the network at once. What is in the fields is kept first, so that it is what gets tested.
pub(crate) async fn list_models(
    ctx: Ctx,
    provider: String,
    base_url: String,
    model: String,
    key: Option<Secret>,
) {
    let listing = ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let configuring = chat
            .configuring
            .as_mut()
            .filter(|c| c.provider == provider)?;
        configuring.listing = true;
        configuring.listed = None;
        chat.changed = true;
        Some(())
    });
    if listing.is_none() {
        return;
    }
    keep_endpoint(&ctx, &provider, &base_url, &model, key).await;
    probe(&ctx, &provider);
    let config = ctx.read(|state| state.agent_chat.config(&provider));
    let asked = provider.clone();
    let found = ctx
        .blocking(move |ports| {
            let found = ports.agents.lookup(&asked)?;
            found.models(&config, ports.agent_keys.as_ref())
        })
        .await;
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let Some(configuring) = chat.configuring.as_mut().filter(|c| c.provider == provider) else {
            return;
        };
        configuring.listing = false;
        match found {
            Ok(models) => {
                configuring.listed = Some(pane::listed(models.len()));
                configuring.models = models;
            }
            Err(error) => {
                configuring.models = Vec::new();
                configuring.listed = Some(error);
            }
        }
        chat.changed = true;
    });
}

/// Whether all of it was kept.
async fn keep_endpoint(
    ctx: &Ctx,
    provider: &str,
    base_url: &str,
    model: &str,
    key: Option<Secret>,
) -> bool {
    ctx.update(|state| {
        let endpoint = Endpoint {
            base_url: base_url.trim().to_string(),
            model: model.trim().to_string(),
        };
        let chat = &mut state.agent_chat;
        chat.endpoints.insert(provider.to_string(), endpoint);
        chat.changed = true;
    });
    save(ctx);
    let Some(key) = key else {
        return true;
    };
    let stored = !key.0.trim().is_empty();
    let id = provider.to_string();
    let set = ctx
        .blocking(move |ports| ports.agent_keys.set(&id, &key.0))
        .await;
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        chat.changed = true;
        match set {
            Ok(()) if stored => {
                chat.keyed.insert(provider.to_string());
                true
            }
            Ok(()) => {
                chat.keyed.remove(provider);
                true
            }
            Err(error) => {
                if let Some(configuring) = chat.configuring.as_mut() {
                    configuring.listed = Some(error);
                }
                false
            }
        }
    })
}
