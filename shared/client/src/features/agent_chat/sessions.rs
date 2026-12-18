//! Keeping conversations between runs: their settings with the others, their transcripts in a
//! file of their own.

use crate::settings::{self, Settings};
use crate::store::Ctx;
use gitdash_rules::agent_chat::sessions::{self as rules, Saved, LOG};
use gitdash_rules::agent_chat::transcript::Transcript;
use std::time::Duration;

/// Turns end in bursts and every one changes the transcripts, so they are written once things
/// have been quiet this long.
const LOG_QUIET: Duration = Duration::from_millis(500);

pub(super) fn restored(settings: &Settings) -> Vec<(String, Saved)> {
    rules::restore(settings.values().get("agentSessions"))
}

pub(super) fn save(ctx: &Ctx) {
    let sessions = ctx.read(|state| {
        let chat = &state.agent_chat;
        let kept = chat.threads.iter().filter_map(|(path, thread)| {
            let saved = Saved {
                provider: thread.provider.clone(),
                session: thread.session.clone(),
                tier: thread.tier,
                project_settings: thread.project_settings,
                at: thread.at,
            };
            let starting = chat.starting_tier(&thread.provider);
            rules::worth_keeping(&saved, &chat.default_provider, starting)
                .then(|| (path.clone(), saved))
        });
        rules::store(kept.collect())
    });
    settings::save(ctx, [("agentSessions", sessions)]);
}

/// The transcripts of the conversations the settings brought back.
pub(super) async fn load_log(ctx: Ctx) {
    let Ok(text) = ctx
        .blocking(|ports| Ok(ports.storage.load_blob(LOG.to_string())))
        .await
    else {
        return;
    };
    let saved = rules::read_log(&text);
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        for (path, blocks) in saved {
            // A turn started before the file was read has the newer transcript.
            let thread = chat.threads.get_mut(&path);
            if let Some(thread) = thread.filter(|thread| thread.transcript.blocks().is_empty()) {
                thread.transcript = Transcript::of(blocks);
                chat.changed = true;
                chat.note_activity(&path);
            }
        }
    });
}

pub(super) fn save_log(ctx: &Ctx) {
    let version = ctx.update(|state| {
        state.agent_chat.log_version += 1;
        state.agent_chat.log_version
    });
    let ctx = ctx.clone();
    ctx.clone().spawn(async move {
        ctx.sleep(LOG_QUIET).await;
        let text =
            ctx.read(|state| {
                let chat = &state.agent_chat;
                (chat.log_version == version).then(|| {
                    let threads = chat.threads.iter();
                    rules::write_log(threads.map(|(path, thread)| {
                        (path.as_str(), thread.at, thread.transcript.blocks())
                    }))
                })
            });
        if let Some(text) = text {
            let saved = ctx
                .blocking(move |ports| ports.storage.save_blob(LOG.to_string(), text))
                .await;
            if let Err(error) = saved {
                ctx.effect(crate::api::patch::PlatformEffect::Notice {
                    message: rules::log_not_kept(&error),
                });
            }
        }
    });
}
