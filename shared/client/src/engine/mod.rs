//! Running the Git engine.
//!
//! Every call is classified as a read or a write, written to the log, and has its secrets removed
//! before anything else sees it. Whether a call may run at all is not decided here:
//! `operations::gate` does that, and is the only caller of [`run`].

pub(crate) mod access;
mod log;
pub(crate) mod redact;
#[cfg(test)]
mod tests;

pub(crate) use log::EngineLog;

use crate::ports::engine::{EngineOutput, ObjectSink};
use crate::store::{Ctx, Reporter};
use access::Access;
use gitdash_core::{OpResult, Request};
use log::Finished;
use redact::Redactor;
use serde_json::Value;
use std::sync::Arc;

const TRACE_PREFIX: &str = "[git] ";

/// An engine call that has been read and classified, but not yet allowed.
pub(crate) struct Call {
    arguments: Vec<String>,
    access: Access,
    /// Why the engine would refuse to read it. The call then fails with this, without a process.
    unreadable: Option<String>,
}

impl Call {
    pub(crate) fn from_arguments(arguments: Vec<String>) -> Self {
        let (access, unreadable) = match gitdash_core::parse(&arguments) {
            Ok(request) => (access::access(&request), None),
            // The parser answers these three by refusing to make a request. They only print.
            Err(asked) if matches!(asked.as_str(), "--log-dir" | "--version" | "--help") => {
                (Access::Read, None)
            }
            // Needs no lease to fail: it never runs.
            Err(error) => (Access::Read, Some(error)),
        };
        Self {
            arguments,
            access,
            unreadable,
        }
    }

    pub(crate) fn of(request: &Request) -> Self {
        match request.encode() {
            Ok(arguments) => Self::from_arguments(arguments),
            Err(error) => Self {
                arguments: Vec::new(),
                access: Access::Read,
                unreadable: Some(error),
            },
        }
    }

    pub(crate) fn access(&self) -> Access {
        self.access
    }

    pub(crate) fn redactor(&self) -> Redactor {
        Redactor::for_arguments(&self.arguments)
    }
}

pub(crate) type Observer = dyn Fn(&Ctx, Value) + Send + Sync;

/// Run one engine call to completion. With an observer, every JSON object the engine prints is
/// handed over as it arrives, and [`cancel`] can stop the run.
///
/// `Err` is an engine that could not start, or that failed without an answer.
pub(crate) async fn run(
    ctx: &Ctx,
    call: Call,
    observer: Option<Arc<Observer>>,
) -> Result<EngineOutput, String> {
    let mut arguments = call.arguments;
    if ctx.read(|state| state.engine_log.tracing()) {
        arguments.push("--trace-git".to_string());
    }
    let redactor = Redactor::for_arguments(&arguments);
    let started_at = ctx.ports().clock.wall_millis();
    let unix = started_at.div_euclid(1000);
    let local = (
        ctx.ports().clock.local_time(unix),
        unix.rem_euclid(60) as u8,
    );
    let started = ctx.elapsed();

    let sent = arguments.clone();
    let reports = observer.map(|observer| Reports {
        reporter: ctx.reporter(),
        observer,
        redactor: redactor.clone(),
    });
    let output = match call.unreadable {
        Some(error) => Err(error),
        None => {
            ctx.blocking(move |ports| {
                let sink = reports.as_ref().map(|reports| reports as &dyn ObjectSink);
                let output = ports.engine.run(&sent, sink)?;
                // An answer can be megabytes, and reading it on the store's thread would hold up
                // every other message.
                Ok((log::describe(&output.stdout), output))
            })
            .await
        }
    };

    let millis = (ctx.elapsed() - started).as_millis() as u32;
    let finished = |ok, said: &str, answer: String| {
        let (git, notes) = split_trace(said);
        ctx.update(|state| {
            state.engine_log.add(Finished {
                arguments: &arguments,
                redactor: &redactor,
                started_at,
                local,
                millis,
                ok,
                git: &git,
                notes: &notes,
                answer,
            });
        });
        notes
    };
    match output {
        // The engine's own exit code: a run can fail and still have printed an answer.
        Ok((answer, output)) => {
            let notes = finished(output.ok, &output.stderr, answer);
            Ok(EngineOutput {
                stderr: redactor.text(&notes),
                ..output
            })
        }
        Err(message) => {
            finished(false, &message, String::new());
            Err(redactor.text(&message))
        }
    }
}

/// Stop every run that has an observer.
pub(crate) async fn cancel(ctx: &Ctx) {
    // Having nothing to stop is not an error: the run can finish while this is on its way.
    let _ = ctx
        .blocking(|ports| {
            ports.engine.cancel();
            Ok(())
        })
        .await;
}

/// Separate the traced Git commands from the engine's own words. The words go to the caller, and
/// some are shown to the user, so turning tracing on must not change them.
fn split_trace(said: &str) -> (Vec<String>, String) {
    let (git, notes): (Vec<&str>, Vec<&str>) = said
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .partition(|line| line.starts_with(TRACE_PREFIX));
    (
        git.into_iter().map(String::from).collect(),
        notes.join("\n"),
    )
}

struct Reports {
    reporter: Reporter,
    observer: Arc<Observer>,
    redactor: Redactor,
}

impl ObjectSink for Reports {
    fn send(&self, object: String) {
        // What is not JSON is dropped: one missed tick of progress is better than a failed batch.
        let Ok(mut value) = serde_json::from_str::<Value>(&object) else {
            return;
        };
        redact_receipt(&mut value, "", &self.redactor);
        let observer = self.observer.clone();
        self.reporter.report(move |ctx| observer(ctx, value));
    }
}

/// The result of a single command, with its secrets removed. Text that is not one, or a list of
/// one, holds none.
pub(crate) fn receipt(answer: &str, redactor: &Redactor) -> Option<OpResult> {
    let mut value = match serde_json::from_str::<Value>(answer).ok()? {
        Value::Array(results) => results.into_iter().next()?,
        one => one,
    };
    redact_receipt(&mut value, "", redactor);
    serde_json::from_value(value).ok()
}

/// The fields of a receipt that repeat what Git or a server said. The others are GitDash's own.
const QUOTING_FIELDS: [&str; 4] = ["message", "gitSays", "git_says", "advice"];

fn redact_receipt(value: &mut Value, key: &str, redactor: &Redactor) {
    match value {
        Value::String(text) if QUOTING_FIELDS.contains(&key) => *text = redactor.text(text),
        Value::Array(items) => {
            for item in items {
                redact_receipt(item, key, redactor);
            }
        }
        Value::Object(fields) => {
            for (key, field) in fields {
                redact_receipt(field, key, redactor);
            }
        }
        _ => {}
    }
}
