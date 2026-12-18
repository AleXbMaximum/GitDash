//! One message to the agent, and everything it says back.
//!
//! The answer streams. What arrives is gathered and folded in at most every `GATHER`, so a long
//! answer costs a patch per moment rather than one per word, and each patch carries only what
//! was added.

use super::occupancy::{Occupancy, TurnOccupant};
use super::{now, sessions};
use crate::ports::agent_provider::{
    AgentEventSink, ChatMessage, ProviderConfig, Turn, TurnControl, TurnRequest,
};
use crate::ports::Ports;
use crate::store::router::{self, FollowUp};
use crate::store::{Ctx, Reporter};
use gitdash_rules::agent_chat::tiers;
use gitdash_rules::agent_chat::transcript::{
    self, history, Block, Speaker, TurnSoFar, EXPIRED, STOPPED,
};
use gitdash_rules::agent_chat::vocabulary::{AgentEvent, Tier};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const GATHER: Duration = Duration::from_millis(50);

/// Send `prompt` in the repository's conversation. Nothing happens while a turn is running.
pub(crate) fn send(ctx: &Ctx, path: &str, prompt: &str) {
    let prompt = prompt.trim().to_string();
    if prompt.is_empty() {
        return;
    }
    let now = now(ctx);
    let started = ctx.update(|state| {
        let chat = &mut state.agent_chat;
        if chat.thread(path, now).streaming {
            return false;
        }
        chat.vet(path);
        let thread = chat.thread(path, now);
        thread.streaming = true;
        thread.stopping = false;
        thread.at = now;
        thread.transcript.push(Block::You {
            text: prompt.clone(),
        });
        chat.note_activity(path);
        true
    });
    if started {
        ctx.spawn(run(ctx.clone(), path.to_string(), prompt));
    }
}

async fn run(ctx: Ctx, path: String, prompt: String) {
    let mut outcome = attempt(&ctx, &path, &prompt).await;
    // A resumed conversation the provider no longer has answers with nothing at all. It is
    // started again once, and never after the user pressed Stop.
    let expired = matches!(outcome, Ok(false))
        && ctx.update(|state| {
            let chat = &mut state.agent_chat;
            let Some(thread) = chat.threads.get_mut(&path) else {
                return false;
            };
            let retry = thread.session.is_some() && !thread.stopping;
            if retry {
                thread.session = None;
                thread.transcript.push(Block::Note {
                    text: EXPIRED.to_string(),
                });
                chat.changed = true;
            }
            retry
        });
    if expired {
        outcome = attempt(&ctx, &path, &prompt).await;
    }
    let read_only = ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let thread = chat.threads.get_mut(&path)?;
        if let Err(error) = outcome {
            if !thread.stopping {
                thread.transcript.push(Block::Error { text: error });
            }
        }
        if std::mem::take(&mut thread.stopping) {
            thread.transcript.push(Block::Note {
                text: STOPPED.to_string(),
            });
        }
        thread.streaming = false;
        thread.control = None;
        let read_only = thread.tier == Tier::Read;
        chat.note_activity(&path);
        chat.changed = true;
        Some(read_only)
    });
    sessions::save(&ctx);
    sessions::save_log(&ctx);
    // Any tier above reading may have changed files.
    if read_only == Some(false) {
        router::follow(&ctx, FollowUp::RefreshDetailsOf(vec![path])).await;
    }
}

/// One turn with the provider. Whether it said anything at all, or why it could not start.
async fn attempt(ctx: &Ctx, path: &str, prompt: &str) -> Result<bool, String> {
    let Some((provider, config, request, control, occupancy)) = ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let caps = chat.caps(&chat.threads.get(path)?.provider);
        let config: ProviderConfig = chat.config(&caps.id);
        let occupancy = chat.occupancy.clone();
        let thread = chat.threads.get_mut(path)?;
        let history = if caps.resumable {
            Vec::new()
        } else {
            history(thread.transcript.blocks())
                .into_iter()
                .map(|(speaker, text)| ChatMessage {
                    role: match speaker {
                        Speaker::User => "user",
                        Speaker::Assistant => "assistant",
                    }
                    .to_string(),
                    text,
                })
                .collect()
        };
        let request = TurnRequest {
            repo: path.to_string(),
            prompt: prompt.to_string(),
            tier: thread.tier,
            session: thread.session.clone(),
            project_settings: thread.project_settings,
            history,
        };
        let control = Arc::new(TurnControl::new(caps.label.clone()));
        if thread.stopping {
            control.stop();
        }
        thread.control = Some(Arc::clone(&control));
        thread.so_far = TurnSoFar::default();
        Some((thread.provider.clone(), config, request, control, occupancy))
    }) else {
        return Ok(false);
    };
    let pending = Arc::new(Pending {
        path: path.to_string(),
        events: Mutex::new(Vec::new()),
    });
    let sink: Arc<dyn AgentEventSink> = Arc::new(Feed {
        pending: Arc::clone(&pending),
        reporter: ctx.reporter(),
    });
    let ran = ctx
        .blocking(move |ports| {
            run_turn(
                ports, &occupancy, &provider, &config, &request, sink, control,
            )
        })
        .await;
    gather(ctx, &pending);
    let heard = ctx.read(|state| {
        let thread = state.agent_chat.threads.get(path);
        thread.is_some_and(|thread| thread.so_far.heard)
    });
    ran.map(|()| heard)
}

/// On a worker: the turn itself, holding the repository for as long as it runs.
fn run_turn(
    ports: &Ports,
    occupancy: &Occupancy,
    provider: &str,
    config: &ProviderConfig,
    request: &TurnRequest,
    events: Arc<dyn AgentEventSink>,
    control: Arc<TurnControl>,
) -> Result<(), String> {
    let adapter = ports.agents.lookup(provider)?;
    let caps = adapter.caps();
    if !caps.tiers.is_empty() && !caps.tiers.contains(&request.tier) {
        return Err(tiers::not_offered(&caps.label));
    }
    let _claim =
        occupancy.claim_turn(&request.repo, Arc::clone(&control), &*ports.assistant_locks)?;
    adapter.run(
        config,
        request,
        ports.agent_keys.as_ref(),
        &Turn::new(events, control),
    )
}

/// Ask the running turn to stop. The repository stays held until its process has gone.
pub(crate) fn stop(ctx: &Ctx, path: &str) {
    let control = ctx.update(|state| {
        let thread = state.agent_chat.threads.get_mut(path)?;
        if !thread.streaming {
            return None;
        }
        thread.stopping = true;
        let control = thread.control.clone()?;
        control.mark_stopped();
        Some(control)
    });
    if let Some(control) = control {
        ctx.spawn(async_stop(ctx.clone(), control));
    }
}

async fn async_stop(ctx: Ctx, control: Arc<TurnControl>) {
    let _ = ctx.blocking(move |_| Ok(control.stop())).await;
}

/// What a turn has said and the store has not taken in yet.
struct Pending {
    path: String,
    events: Mutex<Vec<AgentEvent>>,
}

/// Where a worker puts what the provider says. The first event of a quiet moment asks the store to
/// take in everything that has arrived a moment later.
struct Feed {
    pending: Arc<Pending>,
    reporter: Reporter,
}

impl AgentEventSink for Feed {
    fn send(&self, event: AgentEvent) {
        let Ok(mut events) = self.pending.events.lock() else {
            return;
        };
        let first = events.is_empty();
        events.push(event);
        drop(events);
        if first {
            let pending = Arc::clone(&self.pending);
            self.reporter.report(move |ctx| {
                let here = ctx.clone();
                ctx.spawn(async move {
                    here.sleep(GATHER).await;
                    gather(&here, &pending);
                });
            });
        }
    }
}

/// Fold in everything that has arrived.
fn gather(ctx: &Ctx, pending: &Pending) {
    let events = pending
        .events
        .lock()
        .map(|mut events| std::mem::take(&mut *events))
        .unwrap_or_default();
    if events.is_empty() {
        return;
    }
    ctx.update(|state| {
        let chat = &mut state.agent_chat;
        let Some(thread) = chat.threads.get_mut(&pending.path) else {
            return;
        };
        for event in events {
            let session = transcript::fold(&mut thread.transcript, event, &mut thread.so_far);
            if let Some(session) = session {
                thread.session = Some(session);
            }
        }
        chat.note_activity(&pending.path);
        chat.changed = true;
    });
}

impl TurnOccupant for TurnControl {
    fn label(&self) -> &str {
        TurnControl::label(self)
    }

    fn cancel(&self) -> bool {
        self.stop()
    }
}
