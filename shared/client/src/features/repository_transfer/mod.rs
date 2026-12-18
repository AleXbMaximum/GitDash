//! Exporting the repository list, restoring from one, and cloning one repository.
//!
//! Choosing the file or folder is the window's: it sends the path it was given.

#[cfg(test)]
mod tests;

use crate::api::window::DialogKind;
use crate::dialogs::plan::{self, Planned};
use crate::dialogs::{self, Dialog};
use crate::engine::Call;
use crate::features::repository_catalog::scan::{self, Others};
use crate::operations::gate;
use crate::operations::run::{self, Batch};
use crate::store::Ctx;
use gitdash_core::{Command, OpResult, Status};
use gitdash_rules::dialog::Countdown;
use gitdash_rules::operation::BusyKind;
use gitdash_rules::repository_transfer::{self as rules, Line, RestorePlan};
use serde_json::Value;
use std::path::PathBuf;

pub(crate) fn stale_export(ctx: &Ctx) {
    if !ctx.read(dialogs::has_modal) {
        let report = rules::exported("", None, Some(rules::WORKSPACE_CHANGED));
        dialogs::ask(ctx, |_| {
            Some(Dialog::confirm(DialogKind::Exported, report, |_| {}))
        });
    }
}

/// Write the list of `paths` to `target`, or of every repository when `paths` is `None`. An empty
/// list is not everything, and the engine would not tell the two apart, so it is refused here.
pub(crate) async fn export(ctx: Ctx, target: String, paths: Option<Vec<String>>) {
    let (notes, error) = match paths {
        Some(paths) if paths.is_empty() => (None, Some(rules::EMPTY_WORKSPACE.to_string())),
        paths => {
            let request = ctx.read(|state| {
                let request = state.catalog.request(Command::Export {
                    out: Some(PathBuf::from(&target)),
                });
                match paths {
                    Some(paths) => request.on(paths),
                    None => request,
                }
            });
            // The manifest goes to the file, so the engine's account of writing it is all there
            // is to show.
            match gate::call(&ctx, Call::of(&request), None).await {
                Ok(output) => (Some(output.stderr), None),
                Err(failure) => (None, Some(failure.to_string())),
            }
        }
    };
    let report = rules::exported(&target, notes.as_deref(), error.as_deref());
    dialogs::ask(&ctx, |_| {
        Some(Dialog::confirm(DialogKind::Exported, report, |_| {}))
    });
}

/// Read what restoring `source` would do, and ask.
pub(crate) async fn preview_restore(ctx: Ctx, source: String) {
    plan::plan(&ctx, |ctx| async move {
        let (request, root) = ctx.read(|state| {
            let mut request = state.catalog.request(Command::Restore {
                manifest: PathBuf::from(&source),
            });
            request.dry_run = true;
            (request, state.catalog.folders().first().cloned())
        });
        // A line the engine refuses to place is reported, and the dry run then exits 1, so the
        // exit code alone says nothing.
        let preview = match gate::call(&ctx, Call::of(&request), None).await {
            Ok(output) => read_preview(&output.stdout),
            Err(failure) => Err(failure.to_string()),
        };
        let dialog = match preview {
            Ok(preview) => restore_question(preview, source, root.unwrap_or_default()),
            Err(message) => {
                Dialog::confirm(DialogKind::Restore, rules::restore_failed(message), |_| {})
            }
        };
        Some(Planned::ask(dialog))
    })
    .await;
}

struct Preview {
    to_clone: Vec<OpResult>,
    already_there: u32,
    refused: Vec<OpResult>,
}

/// A malformed preview must never be read as "nothing to do": no write is offered from one.
fn read_preview(stdout: &str) -> Result<Preview, String> {
    let entries = match serde_json::from_str::<Value>(stdout.trim()) {
        Ok(Value::Array(entries)) => entries,
        Ok(entry @ Value::Object(_)) => vec![entry],
        _ => Vec::new(),
    };
    if entries.is_empty() {
        return Err(rules::NO_PREVIEW_ENTRIES.to_string());
    }
    let results = entries
        .into_iter()
        .map(|entry| {
            let result = serde_json::from_value::<OpResult>(entry).ok()?;
            matches!(
                result.status,
                Status::Nothing | Status::Manual | Status::Failed
            )
            .then_some(result)
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| rules::UNEXPECTED_PREVIEW.to_string())?;
    let (mut to_clone, mut refused, mut already_there) = (Vec::new(), Vec::new(), 0);
    for result in results {
        match result.status {
            Status::Manual => to_clone.push(result),
            Status::Failed => refused.push(result),
            _ => already_there += 1,
        }
    }
    Ok(Preview {
        to_clone,
        already_there,
        refused,
    })
}

fn restore_question(preview: Preview, source: String, root: String) -> Dialog {
    let (to_clone, refused) = (lines(&preview.to_clone), lines(&preview.refused));
    let plan = RestorePlan {
        to_clone: &to_clone,
        already_there: preview.already_there,
        refused: &refused,
    };
    let question = rules::restore_question(&plan, &root);
    if question.closes_itself {
        return Dialog::confirm(DialogKind::Restore, question.confirmation, |_| {})
            .ending(Countdown::to_close());
    }
    let count = preview.to_clone.len() as u32;
    let offered = !question.confirmation.actions.is_empty();
    let dialog = Dialog::confirm(DialogKind::Restore, question.confirmation, move |ctx| {
        ctx.spawn(restore(ctx.clone(), source, count));
    });
    if offered {
        dialog.when_free()
    } else {
        dialog
    }
}

/// The engine reads the list again as it runs and keeps every check of the preview.
async fn restore(ctx: Ctx, source: String, count: u32) {
    let request = ctx.read(|state| {
        state.catalog.request(Command::Restore {
            manifest: PathBuf::from(&source),
        })
    });
    let Some(results) = create(&ctx, Call::of(&request), count).await else {
        return;
    };
    // A line that was not restored has no row to carry its receipt, so it gets a report of its
    // own, but only over a clear surface: the restore can take minutes, and its report must not
    // replace whatever was opened meanwhile.
    let failed: Vec<OpResult> = results
        .into_iter()
        .filter(|result| result.status == Status::Failed)
        .collect();
    if failed.is_empty() {
        return;
    }
    let report = rules::restore_report(&lines(&failed));
    dialogs::ask(&ctx, |state| {
        let clear = !state.dialogs.is_open() && !state.details.is_open();
        clear.then(|| Dialog::confirm(DialogKind::RestoreReport, report, |_| {}))
    });
}

pub(crate) fn ask_clone(ctx: &Ctx) {
    dialogs::ask(ctx, |state| {
        let prompt = rules::clone_prompt(state.catalog.folders().first().map(String::as_str));
        let dialog = Dialog::prompt(DialogKind::Clone, prompt, |ctx, texts, _| {
            let url = texts.into_iter().next().unwrap_or_default();
            ctx.spawn(clone(ctx.clone(), url));
        });
        Some(dialog.when_free())
    });
}

/// Into the first folder, under the name the URL ends with.
async fn clone(ctx: Ctx, url: String) {
    let request = ctx.read(|state| {
        state.catalog.request(Command::Clone {
            url,
            into: String::new(),
        })
    });
    create(&ctx, Call::of(&request), 1).await;
}

/// Run what makes repositories, then find them and keep everything that is not found.
async fn create(ctx: &Ctx, call: Call, total: u32) -> Option<Vec<OpResult>> {
    if !ctx.read(dialogs::is_free) {
        return None;
    }
    let batch = Batch {
        kind: BusyKind::Restoring,
        total,
        keep_receipts: true,
        clear: Vec::new(),
    };
    let results = run::batch(ctx, batch, call, None).await.ok()?;
    scan::rescan(ctx, Others::Keep, None).await;
    Some(results)
}

fn lines(results: &[OpResult]) -> Vec<Line<'_>> {
    results
        .iter()
        .map(|result| Line {
            rel: &result.rel,
            message: &result.message,
        })
        .collect()
}
