//! Internal state shared by discard planning, recovery persistence, and filesystem writes.

use super::contract::{DiscardPathAction, DiscardPathKind, DiscardPathPlan, DiscardUndoPathEffect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    RestoreFromIndex,
    RemoveUntracked,
    KeepAbsent,
}

impl Action {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::RestoreFromIndex => "r",
            Self::RemoveUntracked => "u",
            Self::KeepAbsent => "n",
        }
    }

    pub(super) fn parse(code: &str) -> Option<Self> {
        match code {
            "r" => Some(Self::RestoreFromIndex),
            "u" => Some(Self::RemoveUntracked),
            "n" => Some(Self::KeepAbsent),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PreKind {
    Missing,
    Regular,
    Symlink,
}

impl PreKind {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Missing => "m",
            Self::Regular => "f",
            Self::Symlink => "l",
        }
    }

    pub(super) fn parse(code: &str) -> Option<Self> {
        match code {
            "m" => Some(Self::Missing),
            "f" => Some(Self::Regular),
            "l" => Some(Self::Symlink),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IndexEntry {
    pub(super) mode: String,
    pub(super) oid: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorktreeDescriptor {
    pub(super) kind: PreKind,
    pub(super) mode: String,
    pub(super) oid: String,
    /// Full Unix permission bits, not merely Git's executable bit. `None` is used for
    /// missing paths, symlinks, and platforms where Rust has no Unix mode to preserve.
    pub(super) permissions: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UndoPathState {
    /// This path already has its original byte-and-mode state, for example because the
    /// discard stopped before reaching it. Undo must leave it alone.
    Original,
    /// This path has the verified discard post-state and needs recovery.
    Discarded,
    /// An external writer left a third exact state during discard. Undo records and preserves
    /// it while still allowing independently discarded paths to be restored.
    Diverged,
}

impl UndoPathState {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Original => "o",
            Self::Discarded => "d",
            Self::Diverged => "x",
        }
    }

    pub(super) fn parse(code: &str) -> Option<Self> {
        match code {
            "o" => Some(Self::Original),
            "d" => Some(Self::Discarded),
            "x" => Some(Self::Diverged),
            _ => None,
        }
    }

    pub(super) const fn public_effect(self) -> DiscardUndoPathEffect {
        match self {
            Self::Original => DiscardUndoPathEffect::AlreadyOriginal,
            Self::Discarded => DiscardUndoPathEffect::Restore,
            Self::Diverged => DiscardUndoPathEffect::PreserveDiverged,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RecordedPost {
    pub(super) state: UndoPathState,
    pub(super) descriptor: WorktreeDescriptor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PathState {
    pub(super) path: String,
    pub(super) action: Action,
    pub(super) pre_kind: PreKind,
    pub(super) pre_mode: String,
    pub(super) pre_oid: String,
    pub(super) pre_permissions: Option<u32>,
    pub(super) index: Option<IndexEntry>,
    /// Filled only after the write attempt and durably sealed into the recovery ref.
    pub(super) post: Option<RecordedPost>,
}

impl PathState {
    pub(super) fn discard_result_path(&self) -> DiscardPathPlan {
        DiscardPathPlan {
            path: self.path.clone(),
            kind: match self.action {
                Action::RestoreFromIndex => DiscardPathKind::Tracked,
                Action::RemoveUntracked => DiscardPathKind::Untracked,
                Action::KeepAbsent => DiscardPathKind::StagedAbsent,
            },
            action: match self.action {
                Action::RestoreFromIndex => DiscardPathAction::RestoreFromIndex,
                Action::RemoveUntracked => DiscardPathAction::RemoveUntracked,
                Action::KeepAbsent => DiscardPathAction::KeepAbsent,
            },
            undo_effect: None,
        }
    }

    pub(super) fn undo_result_path(&self, state: UndoPathState) -> DiscardPathPlan {
        DiscardPathPlan {
            undo_effect: Some(state.public_effect()),
            ..self.discard_result_path()
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Snapshot {
    pub(super) head: String,
    pub(super) confirmation_token: String,
    pub(super) paths: Vec<PathState>,
}

#[derive(Clone, Debug)]
pub(super) struct Recovery {
    pub(super) id: String,
    pub(super) oid: String,
    pub(super) tree: String,
    pub(super) index_tree: String,
    pub(super) worktree_id: String,
    pub(super) created_at_ms: u64,
    pub(super) head: String,
    pub(super) pre_confirmation_token: String,
    pub(super) paths: Vec<PathState>,
}

pub(super) struct PreparedUndo {
    pub(super) recovery: Recovery,
    pub(super) confirmation_token: String,
    pub(super) states: Vec<UndoPathState>,
}
