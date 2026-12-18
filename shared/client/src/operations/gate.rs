//! The gate in front of the engine. Nothing else may start it.

use super::{LeaseId, Refusal};
use crate::engine::access::Access;
use crate::engine::{self, Call, Observer};
use crate::ports::engine::EngineOutput;
use crate::store::Ctx;
use gitdash_core::Request;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The operation lock did not allow it, and nothing ran.
    Refused(Refusal),
    /// The engine could not start, or failed without an answer.
    Engine(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(Refusal::Busy) => {
                f.write_str("Another operation is running, so nothing was changed.")
            }
            Self::Refused(Refusal::Cancelled) => {
                f.write_str("The operation was stopped, so nothing further was changed.")
            }
            Self::Engine(message) => f.write_str(message),
        }
    }
}

/// Run one engine call to completion. One that can change something needs a live lease.
pub(crate) async fn call(
    ctx: &Ctx,
    call: Call,
    lease: Option<LeaseId>,
) -> Result<EngineOutput, Failure> {
    run(ctx, call, lease, None).await
}

/// Ask the engine something that changes nothing. `None` when it had no answer.
pub(crate) async fn read<T: DeserializeOwned + Send + 'static>(
    ctx: &Ctx,
    request: &Request,
) -> Result<Option<T>, String> {
    Ok(read_with_notes(ctx, request).await?.0)
}

/// The same, with what the engine said about its answer.
pub(crate) async fn read_with_notes<T: DeserializeOwned + Send + 'static>(
    ctx: &Ctx,
    request: &Request,
) -> Result<(Option<T>, String), String> {
    let output = call(ctx, Call::of(request), None)
        .await
        .map_err(|failure| failure.to_string())?;
    let notes = output.stderr.trim().to_string();
    // A long list takes a moment to read, and the store's thread has other things to do.
    let answer = ctx.blocking(move |_| {
        let text = output.stdout.trim();
        if text.is_empty() {
            return Ok(None);
        }
        serde_json::from_str(text)
            .map(Some)
            .map_err(|error| format!("The engine sent an answer GitDash can't read: {error}"))
    });
    Ok((answer.await?, notes))
}

/// The same, with every JSON object the engine prints handed over as it arrives.
pub(crate) async fn stream(
    ctx: &Ctx,
    call: Call,
    lease: LeaseId,
    on_object: impl Fn(&Ctx, Value) + Send + Sync + 'static,
) -> Result<EngineOutput, Failure> {
    run(ctx, call, Some(lease), Some(Arc::new(on_object))).await
}

/// The check and the start are one step on the store thread. The lease stays counted until the
/// engine has exited, so it cannot be released while the repository is still being changed.
async fn run(
    ctx: &Ctx,
    call: Call,
    lease: Option<LeaseId>,
    observer: Option<Arc<Observer>>,
) -> Result<EngineOutput, Failure> {
    let held = match call.access() {
        Access::Read => None,
        Access::Write => Some(lease.ok_or(Failure::Refused(Refusal::Busy))?),
    };
    if let Some(lease) = held {
        ctx.update(|state| state.operations.start_call(lease))
            .map_err(Failure::Refused)?;
    }
    let answer = engine::run(ctx, call, observer).await;
    if let Some(lease) = held {
        ctx.update(|state| state.operations.finish_call(lease));
    }
    answer.map_err(Failure::Engine)
}
