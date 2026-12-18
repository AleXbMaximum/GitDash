//! Who may change repositories right now.
//!
//! Holders nest: a workflow (Push, from planning to the last push) may hold a transaction (one
//! command and the refresh after it), which may hold a run (one streamed batch). Only the
//! innermost holder may act or take a further lease, so two operations can never interleave and a
//! holder is never blocked by its own lease.

use gitdash_rules::operation::{BusyKind, WorkflowKind};

/// Names one holder. A number from an earlier holder never matches a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LeaseId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Holding {
    Workflow {
        kind: WorkflowKind,
        cancelled: bool,
    },
    Transaction,
    Run {
        kind: BusyKind,
        done: u32,
        total: u32,
    },
}

impl Holding {
    fn depth(&self) -> u8 {
        match self {
            Self::Workflow { .. } => 0,
            Self::Transaction => 1,
            Self::Run { .. } => 2,
        }
    }
}

#[derive(Debug)]
struct Holder {
    lease: LeaseId,
    holding: Holding,
    /// Engine calls still running under this lease.
    calls: u32,
    /// Its owner is done with it, or gone.
    ended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Someone else holds the repositories, or the given lease is not the innermost one.
    Busy,
    /// The workflow was asked to stop, so it may not start anything further.
    Cancelled,
}

#[derive(Default)]
pub(crate) struct Holders {
    stack: Vec<Holder>,
    last: u64,
}

impl Holders {
    /// Take a lease inside `parent`, or with no parent when nothing is held.
    pub(crate) fn take(
        &mut self,
        parent: Option<LeaseId>,
        holding: Holding,
    ) -> Result<LeaseId, Refusal> {
        self.admit(parent)?;
        if let Some(outer) = self.stack.last() {
            if outer.holding.depth() >= holding.depth() {
                return Err(Refusal::Busy);
            }
        }
        self.last += 1;
        let lease = LeaseId(self.last);
        self.stack.push(Holder {
            lease,
            holding,
            calls: 0,
            ended: false,
        });
        Ok(lease)
    }

    /// Whether the holder of `lease`, or nobody in particular, may act now.
    pub(crate) fn admit(&self, lease: Option<LeaseId>) -> Result<(), Refusal> {
        let innermost = self.stack.last();
        if innermost.map(|holder| holder.lease) != lease
            || innermost.is_some_and(|holder| holder.ended)
        {
            return Err(Refusal::Busy);
        }
        if lease.is_some() && self.is_stopping() {
            return Err(Refusal::Cancelled);
        }
        Ok(())
    }

    /// Whether someone other than the holder of `lease` is at work. A workflow that was asked to
    /// stop does not count: the refresh that ends it still has to run.
    pub(crate) fn blocks(&self, lease: Option<LeaseId>) -> bool {
        matches!(self.admit(lease), Err(Refusal::Busy))
    }

    /// Count an engine call that changes something. It needs a lease; a read does not come here.
    pub(crate) fn start_call(&mut self, lease: LeaseId) -> Result<(), Refusal> {
        self.admit(Some(lease))?;
        if let Some(holder) = self.stack.last_mut() {
            holder.calls += 1;
        }
        Ok(())
    }

    pub(crate) fn finish_call(&mut self, lease: LeaseId) {
        if let Some(holder) = self.find(lease) {
            holder.calls = holder.calls.saturating_sub(1);
        }
        self.release_ended();
    }

    pub(crate) fn end(&mut self, lease: LeaseId) {
        if let Some(holder) = self.find(lease) {
            holder.ended = true;
        }
        self.release_ended();
    }

    /// Ask the running workflow to stop before its next step. False when there is none.
    pub(crate) fn stop_workflow(&mut self) -> bool {
        self.stack
            .iter_mut()
            .any(|holder| match &mut holder.holding {
                Holding::Workflow { cancelled, .. } => {
                    *cancelled = true;
                    true
                }
                Holding::Transaction | Holding::Run { .. } => false,
            })
    }

    pub(crate) fn advance(&mut self, lease: LeaseId) {
        if let Some(Holder {
            holding: Holding::Run { done, total, .. },
            ..
        }) = self.find(lease)
        {
            *done = (*done + 1).min(*total);
        }
    }

    pub(crate) fn is_stopping(&self) -> bool {
        self.stack.iter().any(|holder| {
            matches!(
                holder.holding,
                Holding::Workflow {
                    cancelled: true,
                    ..
                }
            )
        })
    }

    pub(crate) fn holdings(&self) -> impl Iterator<Item = &Holding> {
        self.stack.iter().map(|holder| &holder.holding)
    }

    pub(crate) fn holding(&self, lease: LeaseId) -> Option<&Holding> {
        self.stack
            .iter()
            .find(|holder| holder.lease == lease)
            .map(|holder| &holder.holding)
    }

    fn find(&mut self, lease: LeaseId) -> Option<&mut Holder> {
        self.stack.iter_mut().find(|holder| holder.lease == lease)
    }

    /// From the inside out, and only what is idle: an outer lease outlives everything it contains.
    fn release_ended(&mut self) {
        while self
            .stack
            .last()
            .is_some_and(|holder| holder.ended && holder.calls == 0)
        {
            self.stack.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workflow() -> Holding {
        Holding::Workflow {
            kind: WorkflowKind::PushPlan,
            cancelled: false,
        }
    }

    fn run() -> Holding {
        Holding::Run {
            kind: BusyKind::Pushing,
            done: 0,
            total: 2,
        }
    }

    #[test]
    fn a_second_operation_is_refused_until_the_first_ends() {
        for (first, second) in [
            (workflow(), workflow()),
            (workflow(), Holding::Transaction),
            (workflow(), run()),
            (Holding::Transaction, workflow()),
            (Holding::Transaction, Holding::Transaction),
            (Holding::Transaction, run()),
            (run(), workflow()),
            (run(), Holding::Transaction),
            (run(), run()),
        ] {
            let mut holders = Holders::default();
            let held = holders.take(None, first.clone()).unwrap();
            assert_eq!(
                holders.take(None, second.clone()),
                Err(Refusal::Busy),
                "{second:?} beside {first:?}"
            );
            holders.end(held);
            assert!(holders.take(None, second).is_ok());
        }
    }

    #[test]
    fn a_holder_may_go_further_in_but_not_sideways() {
        let mut holders = Holders::default();
        let outer = holders.take(None, workflow()).unwrap();
        let middle = holders.take(Some(outer), Holding::Transaction).unwrap();
        assert_eq!(
            holders.take(Some(middle), Holding::Transaction),
            Err(Refusal::Busy),
            "a transaction inside a transaction"
        );
        let inner = holders.take(Some(middle), run()).unwrap();
        assert_eq!(holders.admit(Some(outer)), Err(Refusal::Busy));
        assert_eq!(holders.admit(Some(middle)), Err(Refusal::Busy));
        assert_eq!(holders.admit(Some(inner)), Ok(()));
        holders.end(inner);
        assert_eq!(holders.admit(Some(middle)), Ok(()));
    }

    #[test]
    fn a_lease_that_ended_never_works_again() {
        let mut holders = Holders::default();
        let first = holders.take(None, Holding::Transaction).unwrap();
        holders.end(first);
        assert_eq!(holders.start_call(first), Err(Refusal::Busy));
        let second = holders.take(None, Holding::Transaction).unwrap();
        assert_eq!(holders.start_call(first), Err(Refusal::Busy));
        assert_eq!(holders.start_call(second), Ok(()));
    }

    #[test]
    fn a_stopped_workflow_finishes_its_call_and_starts_nothing_else() {
        let mut holders = Holders::default();
        let outer = holders.take(None, workflow()).unwrap();
        let inner = holders.take(Some(outer), run()).unwrap();
        holders.start_call(inner).unwrap();

        assert!(holders.stop_workflow());
        holders.finish_call(inner);
        holders.end(inner);

        assert_eq!(holders.start_call(outer), Err(Refusal::Cancelled));
        assert_eq!(holders.take(Some(outer), run()), Err(Refusal::Cancelled));
        holders.end(outer);
        assert_eq!(holders.admit(None), Ok(()));
    }

    #[test]
    fn stopping_reports_whether_there_was_a_workflow() {
        let mut holders = Holders::default();
        assert!(!holders.stop_workflow());
        holders.take(None, run()).unwrap();
        assert!(!holders.stop_workflow());
    }

    #[test]
    fn progress_never_passes_the_total() {
        let mut holders = Holders::default();
        let lease = holders.take(None, run()).unwrap();
        for _ in 0..3 {
            holders.advance(lease);
        }
        assert_eq!(
            holders.holdings().last(),
            Some(&Holding::Run {
                kind: BusyKind::Pushing,
                done: 2,
                total: 2
            })
        );
    }
}
