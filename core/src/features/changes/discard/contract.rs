//! Fixed JSON/TypeScript contract for discard planning, execution, and recovery inventory.

use crate::domain::repository::Repo;
use crate::support::json::{self, raw_array, Obj};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum DiscardOperation {
    #[default]
    Discard,
    Undo,
}

impl DiscardOperation {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[Self::Discard, Self::Undo];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Discard => "discard",
            Self::Undo => "undo",
        }
    }
}

/// Recovery behavior selected only when a reviewed discard plan is confirmed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum DiscardRecoveryMode {
    #[default]
    Create,
    Omit,
}

impl DiscardRecoveryMode {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[Self::Create, Self::Omit];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Omit => "omit",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum DiscardStatus {
    #[default]
    Ready,
    Applied,
    Undone,
    Refused,
    Failed,
}

impl DiscardStatus {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[
        Self::Ready,
        Self::Applied,
        Self::Undone,
        Self::Refused,
        Self::Failed,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Applied => "applied",
            Self::Undone => "undone",
            Self::Refused => "refused",
            Self::Failed => "failed",
        }
    }

    pub const fn failed(self) -> bool {
        matches!(self, Self::Refused | Self::Failed)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum DiscardPathKind {
    #[default]
    Tracked,
    Untracked,
    StagedAbsent,
}

impl DiscardPathKind {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[Self::Tracked, Self::Untracked, Self::StagedAbsent];

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Tracked => "tracked",
            Self::Untracked => "untracked",
            Self::StagedAbsent => "stagedAbsent",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum DiscardPathAction {
    #[default]
    RestoreFromIndex,
    RemoveUntracked,
    KeepAbsent,
}

impl DiscardPathAction {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[
        Self::RestoreFromIndex,
        Self::RemoveUntracked,
        Self::KeepAbsent,
    ];

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::RestoreFromIndex => "restoreFromIndex",
            Self::RemoveUntracked => "removeUntracked",
            Self::KeepAbsent => "keepAbsent",
        }
    }
}

/// Per-path disposition computed from the current state when Undo is prepared.
///
/// The disposition is carried into the receipt; the receipt status reports whether the
/// operation completed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum DiscardUndoPathEffect {
    #[default]
    Restore,
    AlreadyOriginal,
    PreserveDiverged,
}

impl DiscardUndoPathEffect {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] =
        &[Self::Restore, Self::AlreadyOriginal, Self::PreserveDiverged];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Restore => "restore",
            Self::AlreadyOriginal => "alreadyOriginal",
            Self::PreserveDiverged => "preserveDiverged",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct DiscardPathPlan {
    pub path: String,
    pub kind: DiscardPathKind,
    /// Discard action recorded in the recovery; it does not describe an Undo effect.
    pub action: DiscardPathAction,
    /// Null for discard plans and receipts; every Undo plan and receipt carries an explicit effect.
    pub undo_effect: Option<DiscardUndoPathEffect>,
}

impl DiscardPathPlan {
    pub fn to_json(&self) -> String {
        let undo_effect = self
            .undo_effect
            .map(DiscardUndoPathEffect::as_str)
            .map(json::string)
            .unwrap_or_else(|| "null".to_string());
        Obj::new()
            .s("path", &self.path)
            .s("kind", self.kind.as_str())
            .s("action", self.action.as_str())
            .raw("undoEffect", &undo_effect)
            .done()
    }
}

/// One wire shape for a discard plan or execution receipt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct DiscardOperationResult {
    pub operation: DiscardOperation,
    /// Null while reviewing a mode-neutral discard plan and for every Undo result. A confirmed
    /// discard receipt records whether recovery creation was selected or explicitly omitted.
    pub recovery_mode: Option<DiscardRecoveryMode>,
    pub repo: String,
    pub status: DiscardStatus,
    pub message: String,
    pub confirmation_token: String,
    pub recovery_id: String,
    pub paths: Vec<DiscardPathPlan>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct DiscardRecoverySummary {
    pub recovery_id: String,
    pub expected_recovery_oid: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at_ms: u64,
    pub head_oid: Option<String>,
    pub sealed: bool,
    pub paths: Vec<String>,
}

impl DiscardRecoverySummary {
    pub fn to_json(&self) -> String {
        let head = self
            .head_oid
            .as_deref()
            .map(json::string)
            .unwrap_or_else(|| "null".to_string());
        Obj::new()
            .s("recoveryId", &self.recovery_id)
            .s("expectedRecoveryOid", &self.expected_recovery_oid)
            .raw("createdAtMs", &self.created_at_ms.to_string())
            .raw("headOid", &head)
            .b("sealed", self.sealed)
            .arr("paths", &self.paths)
            .done()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct DiscardRecoveryInventory {
    pub repo: String,
    pub recoveries: Vec<DiscardRecoverySummary>,
}

impl DiscardRecoveryInventory {
    pub fn to_json(&self) -> String {
        let recoveries: Vec<String> = self
            .recoveries
            .iter()
            .map(DiscardRecoverySummary::to_json)
            .collect();
        Obj::new()
            .s("repo", &self.repo)
            .raw("recoveries", &raw_array(&recoveries))
            .done()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub enum DiscardRecoveryDropStatus {
    #[default]
    Ready,
    Dropped,
    Refused,
}

impl DiscardRecoveryDropStatus {
    #[cfg(all(test, any(feature = "ts", feature = "wire")))]
    pub const ALL: &'static [Self] = &[Self::Ready, Self::Dropped, Self::Refused];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Dropped => "dropped",
            Self::Refused => "refused",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "ts",
    derive(ts_rs::TS),
    ts(
        export,
        export_to = "../../app/src/client/generated/engine/",
        rename_all = "camelCase"
    )
)]
#[cfg_attr(
    feature = "wire",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase")
)]
pub struct DiscardRecoveryDropResult {
    pub repo: String,
    pub recovery_id: String,
    pub expected_recovery_oid: String,
    pub status: DiscardRecoveryDropStatus,
    pub message: String,
}

impl DiscardRecoveryDropResult {
    pub fn to_json(&self) -> String {
        Obj::new()
            .s("repo", &self.repo)
            .s("recoveryId", &self.recovery_id)
            .s("expectedRecoveryOid", &self.expected_recovery_oid)
            .s("status", self.status.as_str())
            .s("message", &self.message)
            .done()
    }

    pub const fn failed(&self) -> bool {
        matches!(self.status, DiscardRecoveryDropStatus::Refused)
    }
}

impl DiscardOperationResult {
    pub fn to_json(&self) -> String {
        let paths: Vec<String> = self.paths.iter().map(DiscardPathPlan::to_json).collect();
        let recovery_mode = self
            .recovery_mode
            .map(DiscardRecoveryMode::as_str)
            .map(json::string)
            .unwrap_or_else(|| "null".to_string());
        Obj::new()
            .s("operation", self.operation.as_str())
            .raw("recoveryMode", &recovery_mode)
            .s("repo", &self.repo)
            .s("status", self.status.as_str())
            .s("message", &self.message)
            .s("confirmationToken", &self.confirmation_token)
            .s("recoveryId", &self.recovery_id)
            .raw("paths", &raw_array(&paths))
            .done()
    }

    pub const fn failed(&self) -> bool {
        self.status.failed()
    }

    pub(super) fn refused(
        repo: &Repo,
        operation: DiscardOperation,
        message: impl Into<String>,
    ) -> Self {
        Self {
            operation,
            repo: repo.path.clone(),
            status: DiscardStatus::Refused,
            message: message.into(),
            ..Self::default()
        }
    }

    pub(super) fn refused_discard(
        repo: &Repo,
        recovery_mode: DiscardRecoveryMode,
        message: impl Into<String>,
    ) -> Self {
        Self {
            recovery_mode: Some(recovery_mode),
            ..Self::refused(repo, DiscardOperation::Discard, message)
        }
    }

    pub(super) fn failed_after(
        repo: &Repo,
        operation: DiscardOperation,
        recovery_mode: Option<DiscardRecoveryMode>,
        recovery_id: &str,
        paths: Vec<DiscardPathPlan>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            operation,
            recovery_mode,
            repo: repo.path.clone(),
            status: DiscardStatus::Failed,
            message: message.into(),
            recovery_id: recovery_id.to_string(),
            paths,
            ..Self::default()
        }
    }
}
