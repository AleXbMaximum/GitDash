//! The settings file: one owner, one format, no silent resets.

mod document;
#[cfg(test)]
mod tests;

use crate::api::patch::PlatformEffect;
use crate::store::Ctx;
use document::{Document, Opened};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

#[derive(Default)]
pub(crate) struct Settings {
    document: Document,
    /// Why nothing may be written this session: writing would destroy a file we could not keep.
    read_only: bool,
    changed: bool,
    writing: bool,
    reported: bool,
}

impl Settings {
    pub(crate) fn values(&self) -> &Map<String, Value> {
        self.document.values()
    }

    /// One setting, or `None` where there is none of the right kind. A person can edit the file, and
    /// one wrong value should not cost them the others.
    pub(crate) fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_value(self.values().get(key)?.clone()).ok()
    }

    pub(crate) fn is_saving(&self) -> bool {
        self.writing
    }
}

/// Read the file once, before the store takes its first message, so nothing can ever see settings
/// that have not been loaded.
pub(crate) fn load(ctx: &Ctx) {
    let storage = &ctx.ports().storage;
    let text = match storage.read_settings() {
        Ok(text) => text,
        Err(error) => {
            // The file is there but will not open. It may be fine, so leave it exactly as it is.
            ctx.update(|state| state.settings.read_only = true);
            return notice(
                ctx,
                format!(
                    "GitDash couldn't open its settings, so it started with the defaults. \
                     Changes won't be saved until it can. {error}"
                ),
            );
        }
    };
    let (document, keep) = match text.as_deref().map(Document::open) {
        None => return,
        Some(Opened::Current(document)) => (document, None),
        Some(Opened::Older(document)) => (document, Some("before-v1".to_string())),
        Some(Opened::Newer(document)) => {
            ctx.update(|state| {
                state.settings.document = document;
                state.settings.read_only = true;
            });
            return notice(
                ctx,
                "These settings were saved by a newer GitDash, so changes made here won't be saved."
                    .to_string(),
            );
        }
        Some(Opened::Damaged) => {
            let label = format!("damaged-{}", ctx.ports().clock.wall_millis());
            (Document::default(), Some(label))
        }
    };
    let damaged = keep.as_deref().is_some_and(|label| label != "before-v1");
    let kept = keep.map(|label| storage.keep_settings(&label));
    ctx.update(|state| {
        state.settings.document = document;
        state.settings.read_only = matches!(kept, Some(Err(_)));
    });
    match kept {
        Some(Ok(name)) if damaged => notice(
            ctx,
            format!(
                "GitDash couldn't read its settings, so it started with the defaults. \
                 The old file is kept as {name}."
            ),
        ),
        Some(Err(error)) => notice(
            ctx,
            format!(
                "GitDash couldn't make a copy of its old settings, so changes won't be saved. {error}"
            ),
        ),
        _ => {}
    }
}

/// Keep these values for the next start.
pub(crate) fn save<const N: usize>(ctx: &Ctx, values: [(&str, Value); N]) {
    let values = values.map(|(key, value)| (key.to_string(), value));
    merge(ctx, values.into_iter().collect());
}

/// Replace the given values, keep every other one, and save.
pub(crate) fn merge(ctx: &Ctx, values: Map<String, Value>) {
    let start = ctx.update(|state| {
        let settings = &mut state.settings;
        if !settings.document.merge(values) || settings.read_only {
            return false;
        }
        settings.changed = true;
        !std::mem::replace(&mut settings.writing, true)
    });
    if start {
        ctx.spawn(write(ctx.clone()));
    }
}

/// One write at a time, always of the newest values, until there is nothing left to write.
async fn write(ctx: Ctx) {
    while let Some(text) = ctx.update(|state| {
        let settings = &mut state.settings;
        settings.writing = std::mem::take(&mut settings.changed);
        settings.writing.then(|| settings.document.text())
    }) {
        let written = ctx
            .blocking(move |ports| ports.storage.write_settings(&text))
            .await;
        let first_failure = ctx.update(|state| {
            let failed = written.is_err();
            failed && !std::mem::replace(&mut state.settings.reported, failed)
        });
        if let (true, Err(error)) = (first_failure, written) {
            notice(&ctx, format!("GitDash couldn't save its settings. {error}"));
        }
    }
}

fn notice(ctx: &Ctx, message: String) {
    ctx.effect(PlatformEffect::Notice { message });
}
