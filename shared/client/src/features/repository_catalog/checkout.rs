//! Switching a repository to another branch.

use super::{is_blocked, scan};
use crate::engine::Call;
use crate::operations::run::{self, Batch, Lease};
use crate::operations::Holding;
use crate::store::router::{self, FollowUp};
use crate::store::Ctx;
use gitdash_core::Command;
use gitdash_rules::operation::BusyKind;

pub(crate) async fn checkout(ctx: Ctx, path: String, branch: String) {
    let call = ctx.read(|state| {
        (!is_blocked(state, None)).then(|| {
            let request = state.catalog.request(Command::Checkout { branch });
            Call::of(&request.on([path.clone()]))
        })
    });
    let Some(call) = call else {
        return;
    };
    // Held until the list has been read again, so nothing can act on the branch before.
    let Ok(lease) = Lease::take(&ctx, None, Holding::Transaction) else {
        return;
    };
    let paths = vec![path];
    router::follow(&ctx, FollowUp::ForgetDetailsReceipt(paths.clone())).await;
    let batch = Batch {
        kind: BusyKind::Switching,
        total: 1,
        keep_receipts: true,
        clear: paths,
    };
    let switched = run::batch(&ctx, batch, call, Some(lease.id())).await;
    if switched.is_err() {
        return;
    }
    scan::refresh(&ctx, Some(lease.id())).await;
    router::follow(&ctx, FollowUp::RefreshDetails).await;
}
