//! Granting git's directory-ownership exception for one repository.
//!
//! Its own feature rather than a part of the catalog: the catalog discovers and re-reads and
//! writes nothing, and this is a write — the only one aimed outside a repository. Keeping them
//! apart is what stops "scan the tree" from quietly acquiring the ability to change global git
//! configuration.
//!
//! Two steps on purpose. The engine reads back what the grant would be before anything is asked,
//! because what goes into the config is the path git itself named when it refused the
//! repository, which on Windows is spelled differently from the row's.

#[cfg(test)]
mod tests;

use crate::api::window::{DialogContent, DialogKind};
use crate::dialogs::plan::{self, Planned};
use crate::dialogs::{Dialog, Reply};
use crate::engine::Call;
use crate::features::repository_catalog::scan;
use crate::operations::gate;
use crate::operations::run::{self, Subject};
use crate::store::router::{self, FollowUp};
use crate::store::Ctx;
use gitdash_core::{Command, OpResult};
use gitdash_rules::repository::{identity, state::can_trust};
use gitdash_rules::repository_trust::{self, Preview, NOTHING_REPORTED};

/// Read what the grant would be and ask. A failed read is asked about too, as a dialog that says
/// so: a press that produces no visible answer is what this feature exists to stop.
pub(crate) async fn ask(ctx: Ctx, path: String) {
    plan::plan(&ctx, |ctx| async move {
        let found = ctx.read(|state| {
            let repo = state.catalog.repo(&path)?;
            let offered = can_trust(repo) && state.operations.is_idle();
            offered.then(|| {
                let mut request = state.catalog.request(Command::Trust).on([path.clone()]);
                request.dry_run = true;
                (request, identity::folder_name(repo).to_string())
            })
        });
        let (request, name) = found?;
        let preview = match gate::read::<Vec<OpResult>>(&ctx, &request).await {
            Ok(lines) => {
                let lines = lines.unwrap_or_default();
                let line = lines
                    .iter()
                    .find(|line| line.path == path)
                    .or(lines.first());
                match line {
                    Some(line) => Preview::Command(line.message.clone()),
                    None => Preview::Failed(NOTHING_REPORTED.to_string()),
                }
            }
            Err(error) => Preview::Failed(error),
        };
        let question = repository_trust::question(&name, &path, &preview);
        let grantable = question.action.is_some();
        let content = DialogContent::Trust { question };
        let dialog = Dialog::new(DialogKind::Trust, content, move |ctx, reply: Reply| {
            if grantable && reply.choice == 0 {
                ctx.spawn(trust(ctx.clone(), path));
            }
        });
        Some(Planned::ask(dialog.when_free()))
    })
    .await;
}

/// Grant it, then read the repository again whatever happened.
async fn trust(ctx: Ctx, path: String) {
    let call = ctx.read(|state| {
        let repo = state.catalog.repo(&path)?;
        let allowed = can_trust(repo) && !state.catalog.is_scanning();
        allowed.then(|| {
            // No path argument: the engine re-reads git's refusal as the command starts, so what
            // lands in the config is never a value this app carried around.
            let request = state.catalog.request(Command::Trust).on([path.clone()]);
            let subject = Subject {
                path: path.clone(),
                rel: repo.rel.clone(),
            };
            (subject, Call::of(&request))
        })
    });
    let Some((subject, call)) = call else {
        return;
    };
    let Ok(run) = run::command(&ctx, subject, call, None).await else {
        return;
    };
    router::follow(&ctx, FollowUp::DetailsReceipt(Box::new(run.receipt))).await;
    // The engine settles the grant by asking git to open the repository again, and a re-probe is
    // how that answer reaches the row: a grant that did not help leaves the row unavailable with
    // git's new reason, which is the truthful outcome and not one to hide.
    scan::reprobe(&ctx, vec![path], None).await;
}
