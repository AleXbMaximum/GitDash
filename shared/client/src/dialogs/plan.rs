//! A press whose answer has to be worked out first, and ends in a dialog or in the act itself.
//!
//! The number is taken at the press, so anything that changes what the user is looking at while
//! the plan is made leaves it out of date, and it lands on nothing.

use super::{is_free, Dialog};
use crate::store::Ctx;
use std::future::Future;

/// What became of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Landing {
    /// The user moved on while it was being made, so it was dropped.
    Stale,
    /// There was nothing in it to decide, so it was carried out.
    Apply,
    Show,
}

/// Starts the plan, taking its lease before it returns. False when it could not, and then the
/// plan is shown instead.
type CarryOut = Box<dyn FnOnce(&Ctx) -> bool>;

/// What a plan that has been made leads to.
pub(crate) struct Planned {
    dialog: Dialog,
    /// Present only where the plan holds nothing for the user to decide.
    routine: Option<CarryOut>,
}

impl Planned {
    /// A plan the user decides on.
    pub(crate) fn ask(dialog: Dialog) -> Self {
        Self {
            dialog,
            routine: None,
        }
    }

    /// A plan that is carried out at once when nothing else is running. `carry_out` runs in the
    /// same turn that found the plan current, so the lease it takes is the next thing to happen.
    /// Otherwise `dialog` asks, as for any other plan.
    #[allow(dead_code)] // First used by the Push and Sync plans of Track 3B.
    pub(crate) fn routine(dialog: Dialog, carry_out: impl FnOnce(&Ctx) -> bool + 'static) -> Self {
        Self {
            dialog,
            routine: Some(Box::new(carry_out)),
        }
    }
}

/// Make a plan and land it. `None` from `make` means there is nothing to show; `make` reports why
/// itself.
pub(crate) async fn plan<Fut>(ctx: &Ctx, make: impl FnOnce(Ctx) -> Fut) -> Landing
where
    Fut: Future<Output = Option<Planned>>,
{
    let number = ctx.update(|state| state.dialogs.begin_plan());
    let Some(planned) = make(ctx.clone()).await else {
        return Landing::Stale;
    };
    land(ctx, number, planned)
}

/// Everything here is one turn: the plan is found current, then carried out or shown, with nothing
/// in between.
fn land(ctx: &Ctx, number: u32, planned: Planned) -> Landing {
    let (current, free) = ctx.read(|state| (state.dialogs.is_current(number), is_free(state)));
    if !current {
        return Landing::Stale;
    }
    let Planned { dialog, routine } = planned;
    if let Some(carry_out) = routine.filter(|_| free) {
        if carry_out(ctx) {
            return Landing::Apply;
        }
    }
    ctx.update(|state| state.dialogs.show(dialog));
    Landing::Show
}
