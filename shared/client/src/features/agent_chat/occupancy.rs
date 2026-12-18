//! The single per-repository assistant occupancy invariant.
//!
//! An Agent-pane turn and a provider's native interactive CLI can both edit the same worktree.
//! This common parent owns their mutual exclusion; the terminal only carries the seat it is
//! handed, and neither leaf feature knows about the other.
//!
//! Neither takes an operation lease. Their own rule is one agent per repository, and a GitDash
//! operation may still run beside one, as it may beside any other program the user started.
//!
//! The rule holds across processes too: whoever first occupies a repository here also holds it
//! through the assistant-locks port, and the last occupant to leave lets go of it.

use crate::ports::assistant_locks::{AssistantLocks, HeldRepository};
use crate::ports::terminal::NativeCliSeat;
use gitdash_rules::agent_chat::occupancy::{
    native_cli_refused, turn_refused, HELD_ELSEWHERE, UNUSABLE,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) trait TurnOccupant: Send + Sync {
    fn label(&self) -> &str;
    fn cancel(&self) -> bool;
}

enum Use {
    Turn(Arc<dyn TurnOccupant>),
    NativeCli(Arc<NativeCli>),
}

impl Use {
    fn label(&self) -> &str {
        match self {
            Self::Turn(turn) => turn.label(),
            Self::NativeCli(cli) => &cli.label,
        }
    }
}

struct NativeCli {
    label: String,
    started: AtomicBool,
    released: AtomicBool,
    /// The running CLI this launch is to replace. It holds the repository again if the launch
    /// never starts.
    previous: Option<Arc<NativeCli>>,
}

struct Occupant {
    by: Use,
    /// Kept while anyone here occupies the repository, across a native CLI's replacement.
    _across_processes: Box<dyn HeldRepository>,
}

#[derive(Clone, Default)]
pub(crate) struct Occupancy(Arc<Mutex<HashMap<String, Occupant>>>);

/// Hold an empty repository against other processes too.
fn hold(locks: &dyn AssistantLocks, repo: &str) -> Result<Box<dyn HeldRepository>, String> {
    locks.hold(repo)?.ok_or_else(|| HELD_ELSEWHERE.to_owned())
}

pub(crate) struct TurnClaim {
    repo: String,
    occupancy: Occupancy,
    turn: Arc<dyn TurnOccupant>,
}

impl Drop for TurnClaim {
    fn drop(&mut self) {
        if let Ok(mut uses) = self.occupancy.0.lock() {
            if matches!(
                uses.get(&self.repo).map(|occupant| &occupant.by),
                Some(Use::Turn(current)) if Arc::ptr_eq(current, &self.turn)
            ) {
                uses.remove(&self.repo);
            }
        }
    }
}

/// A repository held for one native CLI, from the moment its launch is confirmed.
pub(crate) struct Seat {
    repo: String,
    occupancy: Occupancy,
    cli: Arc<NativeCli>,
}

impl NativeCliSeat for Seat {
    fn started(&self) {
        self.cli.started.store(true, Ordering::Release);
    }

    fn release(&self) {
        if self.cli.released.swap(true, Ordering::AcqRel) {
            return;
        }
        let Ok(mut uses) = self.occupancy.0.lock() else {
            return;
        };
        if !matches!(
            uses.get(&self.repo).map(|occupant| &occupant.by),
            Some(Use::NativeCli(current)) if Arc::ptr_eq(current, &self.cli)
        ) {
            return;
        }
        let previous = self.cli.previous.as_ref().filter(|previous| {
            !self.cli.started.load(Ordering::Acquire) && !previous.released.load(Ordering::Acquire)
        });
        match previous {
            Some(previous) => {
                if let Some(occupant) = uses.get_mut(&self.repo) {
                    occupant.by = Use::NativeCli(Arc::clone(previous));
                }
            }
            None => {
                uses.remove(&self.repo);
            }
        }
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.release();
    }
}

impl Occupancy {
    pub(crate) fn claim_turn<T>(
        &self,
        repo: &str,
        turn: Arc<T>,
        locks: &dyn AssistantLocks,
    ) -> Result<TurnClaim, String>
    where
        T: TurnOccupant + 'static,
    {
        let turn: Arc<dyn TurnOccupant> = turn;
        let mut uses = self.0.lock().map_err(|_| UNUSABLE)?;
        if let Some(held) = uses.get(repo) {
            return Err(turn_refused(held.by.label()));
        }
        let occupant = Occupant {
            by: Use::Turn(Arc::clone(&turn)),
            _across_processes: hold(locks, repo)?,
        };
        uses.insert(repo.to_owned(), occupant);
        Ok(TurnClaim {
            repo: repo.to_owned(),
            occupancy: self.clone(),
            turn,
        })
    }

    /// Hold the repository for a native CLI. One already there is replaced once this one starts,
    /// which the user confirmed; an Agent-pane turn is not.
    pub(crate) fn seat_native_cli(
        &self,
        repo: &str,
        label: String,
        locks: &dyn AssistantLocks,
    ) -> Result<Seat, String> {
        let mut uses = self.0.lock().map_err(|_| UNUSABLE)?;
        let previous = match uses.get(repo).map(|occupant| &occupant.by) {
            None => None,
            Some(Use::Turn(turn)) => {
                return Err(native_cli_refused(turn.label()));
            }
            // A launch that never started stands in for the CLI it was to replace.
            Some(Use::NativeCli(active)) if !active.started.load(Ordering::Acquire) => {
                active.previous.clone()
            }
            Some(Use::NativeCli(active)) => Some(Arc::clone(active)),
        };
        let cli = Arc::new(NativeCli {
            label,
            started: AtomicBool::new(false),
            released: AtomicBool::new(false),
            previous,
        });
        let by = Use::NativeCli(Arc::clone(&cli));
        match uses.get_mut(repo) {
            Some(occupant) => occupant.by = by,
            None => {
                let occupant = Occupant {
                    by,
                    _across_processes: hold(locks, repo)?,
                };
                uses.insert(repo.to_owned(), occupant);
            }
        }
        Ok(Seat {
            repo: repo.to_owned(),
            occupancy: self.clone(),
            cli,
        })
    }

    /// Signal every turn to stop, as the app quits. Each claim stays until its process has been
    /// reaped: a stopped process and its tool children may still be writing to the work tree.
    pub(crate) fn cancel_all_turns(&self) {
        let turns = self
            .0
            .lock()
            .map(|uses| {
                uses.values()
                    .filter_map(|occupant| match &occupant.by {
                        Use::Turn(turn) => Some(Arc::clone(turn)),
                        Use::NativeCli(_) => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for turn in turns {
            turn.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::MemoryLocks;

    thread_local! {
        static LOCKS: MemoryLocks = MemoryLocks::default();
    }

    fn claim(occupancy: &Occupancy, label: &'static str) -> Result<TurnClaim, String> {
        LOCKS.with(|locks| occupancy.claim_turn("/repo", turn(label), locks))
    }

    fn seat(occupancy: &Occupancy, label: &str) -> Result<Seat, String> {
        LOCKS.with(|locks| occupancy.seat_native_cli("/repo", label.into(), locks))
    }

    fn locked() -> bool {
        LOCKS.with(|locks| locks.held_here("/repo"))
    }

    struct TestTurn(&'static str);

    impl TurnOccupant for TestTurn {
        fn label(&self) -> &str {
            self.0
        }

        fn cancel(&self) -> bool {
            true
        }
    }

    fn turn(label: &'static str) -> Arc<TestTurn> {
        Arc::new(TestTurn(label))
    }

    fn refusal(occupancy: &Occupancy) -> String {
        match claim(occupancy, "Claude Code") {
            Err(error) => error,
            Ok(_) => panic!("the repository is held, so a turn must be refused"),
        }
    }

    fn running(occupancy: &Occupancy, label: &str) -> Seat {
        let seat = seat(occupancy, label).expect("the repository can be held for a native CLI");
        seat.started();
        seat
    }

    #[test]
    fn a_stopped_turn_holds_the_repository_until_its_claim_is_dropped() {
        let occupancy = Occupancy::default();
        let held = claim(&occupancy, "Claude Code").expect("the empty repository can be claimed");

        occupancy.cancel_all_turns();
        assert!(claim(&occupancy, "Codex").is_err());
        let refused = seat(&occupancy, "Codex");
        assert!(refused.is_err_and(|error| error.contains("Agent-pane turn")));

        drop(held);
        assert!(claim(&occupancy, "Codex").is_ok());
    }

    #[test]
    fn a_native_cli_holds_the_repository_from_its_launch_until_it_ends() {
        let occupancy = Occupancy::default();
        let seat = seat(&occupancy, "Codex").expect("the empty repository can be held");
        assert!(refusal(&occupancy).contains("Codex"), "before it starts");
        seat.started();
        assert!(refusal(&occupancy).contains("Codex"), "while it runs");

        seat.release();
        assert!(claim(&occupancy, "Claude Code").is_ok());
    }

    #[test]
    fn a_launch_that_never_starts_hands_the_repository_back() {
        // Each: whether the CLI it was to replace is still running when the launch is dropped.
        for still_running in [true, false] {
            let occupancy = Occupancy::default();
            let original = running(&occupancy, "Codex");
            let replacement =
                seat(&occupancy, "Claude Code").expect("a running native CLI can be replaced");
            if !still_running {
                original.release();
            }
            drop(replacement);

            let free = claim(&occupancy, "Claude Code").is_ok();
            assert_eq!(
                free, !still_running,
                "original still running: {still_running}"
            );
        }
    }

    #[test]
    fn a_launch_replacing_an_unstarted_one_stands_in_for_the_running_cli() {
        let occupancy = Occupancy::default();
        let original = running(&occupancy, "Codex");
        let first = seat(&occupancy, "Claude Code");
        let second = seat(&occupancy, "Claude Code");
        drop(first);
        drop(second);
        assert!(refusal(&occupancy).contains("Codex"));

        original.release();
        assert!(claim(&occupancy, "Claude Code").is_ok());
    }

    #[test]
    fn a_started_replacement_frees_the_repository_when_it_ends() {
        let occupancy = Occupancy::default();
        let original = running(&occupancy, "Codex");
        let replacement = running(&occupancy, "Claude Code");
        original.release();
        assert!(refusal(&occupancy).contains("Claude Code"));
        drop(replacement);
        assert!(claim(&occupancy, "Claude Code").is_ok());
    }

    #[test]
    fn the_repository_is_held_across_processes_while_anyone_here_occupies_it() {
        let occupancy = Occupancy::default();
        let turn_claim = claim(&occupancy, "Claude Code").unwrap();
        assert!(locked(), "while a turn runs");
        drop(turn_claim);
        assert!(!locked());

        let original = running(&occupancy, "Codex");
        let replacement = running(&occupancy, "Claude Code");
        original.release();
        assert!(locked(), "the replacement keeps what the original took");
        drop(replacement);
        assert!(!locked());

        let launch = seat(&occupancy, "Codex").unwrap();
        assert!(locked(), "from the confirmed launch, before the CLI starts");
        drop(launch);
        assert!(!locked(), "a launch that never started lets go");
    }

    #[test]
    fn a_repository_another_process_holds_is_refused_to_both() {
        let occupancy = Occupancy::default();
        LOCKS.with(|locks| locks.elsewhere.lock().unwrap().insert("/repo".into()));
        assert_eq!(
            claim(&occupancy, "Claude Code").err().as_deref(),
            Some(HELD_ELSEWHERE)
        );
        assert_eq!(
            seat(&occupancy, "Codex").err().as_deref(),
            Some(HELD_ELSEWHERE)
        );
        LOCKS.with(|locks| locks.elsewhere.lock().unwrap().clear());
        assert!(
            claim(&occupancy, "Claude Code").is_ok(),
            "nothing was left behind"
        );
    }
}
