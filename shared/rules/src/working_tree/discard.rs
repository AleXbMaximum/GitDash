//! Whether a discard, Undo or Forget answer from the engine may be acted on, and what its dialog
//! says.
//!
//! One rule, [`contract_error`], decides whether a plan or a receipt is whole enough to offer an
//! action from. It is the union of the two checks the interface used to make separately: the
//! dialog's shape check and the confirmation's status check. [`planned`] and [`confirmed`] add
//! what only the request knows: which repository, which operation and which recovery mode it was.

use crate::dialog::Choice;
use gitdash_core::{
    DiscardOperation as Operation, DiscardOperationResult as Result_, DiscardPathAction,
    DiscardPathPlan, DiscardRecoveryDropResult, DiscardRecoveryDropStatus as DropStatus,
    DiscardRecoveryInventory, DiscardRecoveryMode as Mode, DiscardRecoverySummary,
    DiscardStatus as Status, DiscardUndoPathEffect as Effect,
};
use serde::Serialize;
use specta::Type;

/// What a GitDash discard workflow is doing. Forget is its own engine command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Workflow {
    Discard,
    Undo,
    Forget,
}

impl Workflow {
    pub fn label(self) -> &'static str {
        match self {
            Self::Discard => "Discard",
            Self::Undo => "Undo",
            Self::Forget => "Forget recovery",
        }
    }
}

impl From<Operation> for Workflow {
    fn from(operation: Operation) -> Self {
        match operation {
            Operation::Discard => Self::Discard,
            Operation::Undo => Self::Undo,
        }
    }
}

/// Where an answer is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// Something still to decide: a plan, or a refusal to look at again.
    Review,
    /// What happened.
    Receipt,
}

pub const BUSY: &str = "Wait for the current repository operation to finish.";
pub const OTHER_RUNNING: &str = "Another repository operation is still running.";
pub const INVENTORY_BUSY: &str =
    "The recovery inventory was not refreshed because another repository operation is running.";
pub const INVENTORY_FAILED: &str = "The recovery inventory could not be refreshed.";
pub const UNSEALED: &str =
    "This recovery has no sealed discard post-state, so automatic Undo is unavailable.";

/// Whether this plan or receipt is whole enough to act on. `None` is the only answer that lets
/// a confirmation or an Undo be offered.
pub fn contract_error(result: &Result_) -> Option<String> {
    let text = |text: &str| Some(text.to_string());
    let label = Workflow::from(result.operation).label();
    // The confirmation's rule: a discard is never undone and an Undo never applied. The dialog
    // alone let such a receipt offer Undo.
    if !status_matches(result.status, result.operation) {
        return Some(format!(
            "{label} returned an invalid {} receipt.",
            result.status.as_str()
        ));
    }
    if result.operation == Operation::Undo {
        if result.recovery_mode.is_some() {
            return text("Undo is unavailable because it unexpectedly contains a discard recovery mode. No operation can be confirmed from this data.");
        }
        return result
            .paths
            .iter()
            .any(|path| path.undo_effect.is_none())
            .then(|| "Undo is unavailable because at least one exact path has no Undo disposition. No operation can be confirmed from this data.".to_string());
    }
    if result.paths.iter().any(|path| path.undo_effect.is_some()) {
        return text("Discard is unavailable because an exact path unexpectedly contains an Undo disposition. No operation can be confirmed from this data.");
    }
    if result.status == Status::Ready && result.recovery_mode.is_some() {
        return text("Discard is unavailable because its review unexpectedly chose a recovery mode before confirmation.");
    }
    if result.status == Status::Applied && result.recovery_mode.is_none() {
        return text("Discard result is unavailable because it does not identify the confirmed recovery mode.");
    }
    if result.recovery_mode == Some(Mode::Omit) && !result.recovery_id.is_empty() {
        return text("Discard result is unavailable because a no-recovery operation unexpectedly returned a recovery identifier.");
    }
    if result.status == Status::Applied
        && result.recovery_mode == Some(Mode::Create)
        && result.recovery_id.is_empty()
    {
        return text("Discard result is unavailable because recoverable execution reported success without a recovery identifier.");
    }
    None
}

fn status_matches(status: Status, operation: Operation) -> bool {
    match status {
        Status::Applied => operation == Operation::Discard,
        Status::Undone => operation == Operation::Undo,
        _ => true,
    }
}

/// A plan, asked for without a confirmation. It is shown, even when it cannot be confirmed.
pub fn planned(plan: &Result_, repo: &str, operation: Operation) -> Result<(), String> {
    let label = Workflow::from(operation).label();
    if plan.repo != repo {
        return Err(format!("{label} returned a plan for another repository."));
    }
    if plan.operation != operation {
        return Err(format!("{label} returned a plan for another operation."));
    }
    if plan.recovery_mode.is_some() {
        return Err(format!(
            "{label} returned a mode-specific execution receipt while planning."
        ));
    }
    if matches!(plan.status, Status::Applied | Status::Undone) {
        return Err(format!(
            "{label} returned an execution receipt while planning."
        ));
    }
    Ok(())
}

/// Whether a reviewed plan may be confirmed with `mode`: a discard needs one and an Undo none.
pub fn may_confirm(review: &Result_, repo: &str, mode: Option<Mode>) -> bool {
    review.repo == repo
        && review.status == Status::Ready
        && !review.confirmation_token.is_empty()
        && review.recovery_mode.is_none()
        && (review.operation == Operation::Discard) == mode.is_some()
        // The engine reads a discard of no paths as a plain pull.
        && (review.operation == Operation::Undo || !review.paths.is_empty())
        && contract_error(review).is_none()
}

/// The answer to a confirmed plan.
pub fn confirmed(
    result: &Result_,
    repo: &str,
    operation: Operation,
    mode: Option<Mode>,
) -> Result<Surface, String> {
    let label = Workflow::from(operation).label();
    let expected_mode = if operation == Operation::Discard {
        mode
    } else {
        None
    };
    if result.repo != repo {
        return Err(format!(
            "{label} returned a receipt for another repository."
        ));
    }
    if result.operation != operation {
        return Err(format!("{label} returned a receipt for another operation."));
    }
    if result.recovery_mode != expected_mode {
        return Err(format!(
            "{label} returned a receipt for another recovery mode."
        ));
    }
    let discarding = result.operation == Operation::Discard;
    if discarding && result.recovery_mode == Some(Mode::Omit) && !result.recovery_id.is_empty() {
        return Err("Discard without recovery unexpectedly returned a recovery identifier.".into());
    }
    if discarding
        && result.status == Status::Applied
        && result.recovery_mode == Some(Mode::Create)
        && result.recovery_id.is_empty()
    {
        return Err("Recoverable discard reported success without a recovery identifier.".into());
    }
    if !status_matches(result.status, operation) {
        return Err(format!(
            "{label} returned an invalid {} receipt.",
            result.status.as_str()
        ));
    }
    match result.status {
        Status::Ready => Err(format!(
            "{label} returned another plan after its confirmation token was used."
        )),
        // A stale confirmation token and every other fail-closed refusal stay in review.
        Status::Refused => Ok(Surface::Review),
        Status::Applied | Status::Undone | Status::Failed => Ok(Surface::Receipt),
    }
}

/// Undo is offered from a receipt only for a recovery this discard made.
pub fn can_undo(receipt: &Result_) -> bool {
    !receipt.recovery_id.is_empty()
        && receipt.operation == Operation::Discard
        && receipt.recovery_mode == Some(Mode::Create)
        && contract_error(receipt).is_none()
}

/// `finished` is what went wrong while reading the repository again afterwards.
pub fn refresh_warning(workflow: Workflow, failures: &[String]) -> Option<String> {
    (!failures.is_empty()).then(|| {
        format!(
            "{} finished, but {}.",
            workflow.label(),
            failures.join("; ")
        )
    })
}

pub fn detail_refresh_failed(error: &str) -> String {
    format!("repository detail could not be refreshed: {error}")
}

pub fn catalog_refresh_failed(error: Option<&str>) -> String {
    match error {
        Some(error) => format!("repository catalog could not be refreshed: {error}"),
        None => "repository catalog could not be refreshed".to_string(),
    }
}

pub fn drop_contract_error(
    repo: &str,
    target: &DiscardRecoverySummary,
    result: &DiscardRecoveryDropResult,
) -> Option<&'static str> {
    if result.repo != repo {
        return Some("Forget recovery returned a result for another repository.");
    }
    if result.recovery_id != target.recovery_id {
        return Some("Forget recovery returned a result for another recovery.");
    }
    if result.expected_recovery_oid != target.expected_recovery_oid {
        return Some("Forget recovery returned a result for another recovery version.");
    }
    None
}

pub fn planned_drop(
    repo: &str,
    target: &DiscardRecoverySummary,
    plan: &DiscardRecoveryDropResult,
) -> Result<(), String> {
    if let Some(error) = drop_contract_error(repo, target, plan) {
        return Err(error.into());
    }
    if plan.status == DropStatus::Dropped {
        return Err("Forget recovery returned a deletion receipt while planning.".into());
    }
    Ok(())
}

pub fn confirmed_drop(
    repo: &str,
    target: &DiscardRecoverySummary,
    result: &DiscardRecoveryDropResult,
) -> Result<Surface, String> {
    if let Some(error) = drop_contract_error(repo, target, result) {
        return Err(error.into());
    }
    match result.status {
        DropStatus::Dropped => Ok(Surface::Receipt),
        DropStatus::Refused => Ok(Surface::Review),
        DropStatus::Ready => Err(
            "Forget recovery returned another plan after the reviewed OID was confirmed.".into(),
        ),
    }
}

/// The recoveries the engine listed, or why they cannot be trusted.
pub fn inventory(
    repo: &str,
    inventory: &DiscardRecoveryInventory,
) -> Result<Vec<DiscardRecoverySummary>, String> {
    if inventory.repo.is_empty() {
        return Err("The discard engine returned no recovery inventory.".into());
    }
    if inventory.repo != repo {
        return Err("The discard engine returned recoveries for another repository.".into());
    }
    Ok(inventory.recoveries.clone())
}

/// A discard, Undo or Forget dialog, worded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DiscardDialog {
    pub title: String,
    /// The engine's own sentence.
    pub message: Option<String>,
    pub summary: Option<String>,
    /// Names the path list for a screen reader.
    pub paths_label: String,
    pub paths: Vec<PathLine>,
    pub recovery: Option<RecoveryView>,
    pub safety: Option<String>,
    pub recovery_id: Option<String>,
    pub warnings: Vec<String>,
    /// Answered by place: a discard's are without recovery, then with one.
    pub actions: Vec<Choice>,
    pub dismiss: String,
    /// Drawn as a status that cannot be closed: the work runs whatever the dialog does.
    pub progress: bool,
    pub stage: Stage,
}

/// Which of the discard workflow's dialogs this is. The words are in the dialog; this is for an
/// interface that names each one apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    DiscardReview,
    UndoReview,
    Progress,
    Receipt,
    ForgetReview,
    ForgetReceipt,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PathLine {
    pub path: String,
    pub disposition: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RecoveryView {
    pub recovery_id: String,
    /// Shown in the reader's own clock. Absent when the engine gave none.
    #[specta(type = Option<specta_typescript::Number>)]
    pub created_at_ms: Option<i64>,
    pub created_unknown: String,
    pub head: Option<String>,
    pub head_short: Option<String>,
    pub head_missing: String,
    pub sealed: bool,
    pub seal: String,
    pub paths: Vec<String>,
    /// Why Undo is offered or is not, for its button.
    pub undo_help: String,
    pub forget_help: String,
}

pub fn recovery_view(recovery: &DiscardRecoverySummary) -> RecoveryView {
    let head = recovery.head_oid.clone().filter(|oid| !oid.is_empty());
    RecoveryView {
        recovery_id: recovery.recovery_id.clone(),
        created_at_ms: i64::try_from(recovery.created_at_ms).ok(),
        created_unknown: "at an unknown time".into(),
        head_short: head.as_ref().map(|oid| oid.chars().take(12).collect()),
        head,
        head_missing: "not recorded".into(),
        sealed: recovery.sealed,
        seal: if recovery.sealed {
            "Sealed recovery"
        } else {
            "Unsealed — automatic Undo unavailable"
        }
        .into(),
        paths: recovery.paths.clone(),
        undo_help: if recovery.sealed {
            "Plan a fail-closed Undo for this exact recovery"
        } else {
            "Undo is unavailable because this recovery has no sealed discard post-state"
        }
        .into(),
        forget_help: "Forget this recovery — GitDash will no longer be able to Undo it".into(),
    }
}

/// Said above the recoveries when the list could not be read. What is still listed may be old.
pub fn inventory_refresh_failed(error: &str, listed: bool) -> String {
    format!(
        "Could not refresh discard recoveries: {error}{}",
        if listed { " The records below may be stale." } else { "" }
    )
}

fn action(label: &str, danger: bool) -> Choice {
    Choice {
        label: label.into(),
        danger,
    }
}

fn body(result: &Result_, title: String, warning: Option<&str>) -> DiscardDialog {
    let undoing = result.operation == Operation::Undo;
    let mut warnings: Vec<String> = contract_error(result).into_iter().collect();
    warnings.extend(warning.map(str::to_string));
    DiscardDialog {
        title,
        message: Some(result.message.clone()),
        summary: (undoing && !result.paths.is_empty()).then(|| undo_summary(&result.paths)),
        paths_label: if undoing {
            "Exact Undo path dispositions"
        } else {
            "Exact discard path actions"
        }
        .into(),
        paths: result
            .paths
            .iter()
            .map(|path| PathLine {
                path: path.path.clone(),
                disposition: disposition(result.operation, path).into(),
            })
            .collect(),
        recovery: None,
        safety: Some(safety(result).into()),
        recovery_id: (!result.recovery_id.is_empty()).then(|| result.recovery_id.clone()),
        warnings,
        actions: Vec::new(),
        dismiss: "Close".into(),
        progress: false,
        stage: Stage::Receipt,
    }
}

/// A plan to confirm. `target` names what is discarded, for its title.
pub fn review_dialog(review: &Result_, target: &str, warning: Option<&str>) -> DiscardDialog {
    let ready = review.status == Status::Ready
        && !review.confirmation_token.is_empty()
        && contract_error(review).is_none();
    let discarding = review.operation == Operation::Discard;
    let title = match (ready, discarding) {
        (true, true) => format!("Discard working-tree changes in {target}?"),
        (true, false) => "Restore discarded working-tree changes?".into(),
        (false, true) => "Discard unavailable".into(),
        (false, false) => "Undo unavailable".into(),
    };
    let mut dialog = body(review, title, warning);
    dialog.stage = if discarding {
        Stage::DiscardReview
    } else {
        Stage::UndoReview
    };
    if ready {
        dialog.actions = if discarding {
            vec![
                action("Discard without recovery", true),
                action("Create recovery and discard", true),
            ]
        } else {
            vec![action("Restore changes", false)]
        };
        dialog.dismiss = "Cancel".into();
    }
    dialog
}

pub fn receipt_dialog(receipt: &Result_, warning: Option<&str>) -> DiscardDialog {
    let mut dialog = body(receipt, receipt_title(receipt).into(), warning);
    if can_undo(receipt) {
        dialog.actions = vec![action("Undo…", false)];
    }
    dialog
}

fn receipt_title(result: &Result_) -> &'static str {
    match (result.operation, result.status) {
        (Operation::Discard, Status::Failed) if result.recovery_mode == Some(Mode::Omit) => {
            "Discard failed without recovery"
        }
        (Operation::Discard, Status::Ready) => "Discard ready",
        (Operation::Discard, Status::Applied) => "Working-tree changes discarded",
        (Operation::Discard, Status::Undone) => "Discard result unavailable",
        (Operation::Discard, Status::Refused) => "Discard refused safely",
        (Operation::Discard, Status::Failed) => "Discard stopped safely",
        (Operation::Undo, Status::Ready) => "Undo ready",
        (Operation::Undo, Status::Applied) => "Undo result unavailable",
        (Operation::Undo, Status::Undone) => "Undo completed",
        (Operation::Undo, Status::Refused) => "Undo refused safely",
        (Operation::Undo, Status::Failed) => "Undo incomplete",
    }
}

fn drop_warnings(forgotten: bool, warning: Option<&str>) -> Vec<String> {
    let mut warnings = vec![if forgotten {
        "GitDash no longer has a private reference for this recovery. It cannot be used for Undo, and Git may eventually garbage-collect its unreachable data."
    } else {
        "Forget deletes only GitDash's private recovery reference when it still has the exact reviewed object ID. It does not change the working tree or index, but GitDash Undo will be permanently unavailable and Git may later garbage-collect the data."
    }
    .to_string()];
    warnings.extend(warning.map(str::to_string));
    warnings
}

fn drop_dialog(
    title: &str,
    message: &str,
    recovery: &DiscardRecoverySummary,
    forgotten: bool,
    warning: Option<&str>,
) -> DiscardDialog {
    DiscardDialog {
        title: title.into(),
        message: Some(message.into()),
        summary: None,
        paths_label: String::new(),
        paths: Vec::new(),
        recovery: Some(recovery_view(recovery)),
        safety: None,
        recovery_id: None,
        warnings: drop_warnings(forgotten, warning),
        actions: Vec::new(),
        dismiss: "Close".into(),
        progress: false,
        stage: if forgotten {
            Stage::ForgetReceipt
        } else {
            Stage::ForgetReview
        },
    }
}

pub fn drop_review_dialog(
    plan: &DiscardRecoveryDropResult,
    recovery: &DiscardRecoverySummary,
    warning: Option<&str>,
) -> DiscardDialog {
    let ready = plan.status == DropStatus::Ready;
    let title = if ready {
        "Forget this discard recovery?"
    } else {
        "Recovery cannot be forgotten"
    };
    let mut dialog = drop_dialog(title, &plan.message, recovery, false, warning);
    if ready {
        dialog.actions = vec![action("Forget recovery", true)];
        dialog.dismiss = "Cancel".into();
    }
    dialog
}

pub fn drop_receipt_dialog(
    result: &DiscardRecoveryDropResult,
    recovery: &DiscardRecoverySummary,
    warning: Option<&str>,
) -> DiscardDialog {
    drop_dialog(
        "Discard recovery forgotten",
        &result.message,
        recovery,
        true,
        warning,
    )
}

/// Why a workflow stopped before there was anything to show.
pub fn error_dialog(workflow: Option<Workflow>, message: &str) -> DiscardDialog {
    let title = match workflow {
        None => "Working-tree operation didn't start",
        Some(Workflow::Discard) => "Discard didn't start",
        Some(Workflow::Undo) => "Undo didn't start",
        Some(Workflow::Forget) => "Forget recovery didn't start",
    };
    DiscardDialog {
        title: title.into(),
        message: Some(message.into()),
        summary: None,
        paths_label: String::new(),
        paths: Vec::new(),
        recovery: None,
        safety: None,
        recovery_id: None,
        warnings: Vec::new(),
        actions: Vec::new(),
        dismiss: "Close".into(),
        progress: false,
        stage: Stage::Error,
    }
}

/// While a plan is read (`applying` false) or carried out.
pub fn progress_dialog(workflow: Workflow, applying: bool, paths: usize) -> DiscardDialog {
    let counted = format!("{paths} exact path{}", if paths == 1 { "" } else { "s" });
    let (title, message) = match (workflow, applying) {
        (Workflow::Discard, false) => (
            "Preparing discard…".to_string(),
            "Reading the index and every exact working-tree path before confirmation.".to_string(),
        ),
        (Workflow::Undo, false) => (
            "Preparing Undo…".into(),
            "Rechecking the recovery and every exact current path before confirmation.".into(),
        ),
        (Workflow::Forget, false) => (
            "Preparing to forget recovery…".into(),
            "Checking the recovery's exact Git object identity before confirmation.".into(),
        ),
        (Workflow::Discard, true) => (
            "Discarding working-tree changes…".into(),
            format!(
                "Applying the confirmed discard plan{}.",
                if paths > 0 { format!(" to {counted}") } else { String::new() }
            ),
        ),
        (Workflow::Undo, true) => (
            "Restoring discarded changes…".into(),
            format!(
                "Restoring the confirmed recovery{}.",
                if paths > 0 { format!(" across {counted}") } else { String::new() }
            ),
        ),
        (Workflow::Forget, true) => (
            "Forgetting discard recovery…".into(),
            "Deleting only the exact private recovery version that was reviewed; the working tree and index stay unchanged.".into(),
        ),
    };
    DiscardDialog {
        title,
        message: Some(message),
        summary: None,
        paths_label: String::new(),
        paths: Vec::new(),
        recovery: None,
        safety: None,
        recovery_id: None,
        warnings: Vec::new(),
        actions: Vec::new(),
        dismiss: String::new(),
        progress: true,
        stage: Stage::Progress,
    }
}

fn disposition(operation: Operation, path: &DiscardPathPlan) -> &'static str {
    if operation == Operation::Discard {
        return match path.action {
            DiscardPathAction::RestoreFromIndex => {
                "replace working copy with the current index version"
            }
            DiscardPathAction::RemoveUntracked => "remove the New file from the working copy",
            DiscardPathAction::KeepAbsent => "leave this already-absent path unchanged",
        };
    }
    match path.undo_effect {
        None => "Undo disposition unavailable",
        Some(Effect::Restore) => "restore — saved pre-discard working-copy state",
        Some(Effect::AlreadyOriginal) => "already original — leave unchanged",
        Some(Effect::PreserveDiverged) => "preserve — externally changed working-copy state",
    }
}

fn undo_summary(paths: &[DiscardPathPlan]) -> String {
    let count = |effect: Option<Effect>| {
        paths
            .iter()
            .filter(|path| path.undo_effect == effect)
            .count()
    };
    let noun = |count: usize| if count == 1 { "path" } else { "paths" };
    let (restore, original, preserve, unavailable) = (
        count(Some(Effect::Restore)),
        count(Some(Effect::AlreadyOriginal)),
        count(Some(Effect::PreserveDiverged)),
        count(None),
    );
    let summary = format!(
        "Undo path dispositions — restore: {restore} {}; already original: {original} {}; preserve external changes: {preserve} {}.",
        noun(restore),
        noun(original),
        noun(preserve)
    );
    if unavailable > 0 {
        format!("{summary} {unavailable} {} unavailable.", noun(unavailable))
    } else {
        summary
    }
}

fn safety(result: &Result_) -> &'static str {
    if result.operation == Operation::Discard {
        if result.status == Status::Ready {
            return "Both choices change only the working copy and preserve the index and staged content. Discard without recovery cannot be undone by GitDash.";
        }
        return match result.recovery_mode {
            None => "No discard choice was confirmed. The index and staged content remain unchanged.",
            Some(Mode::Omit) => "No private recovery was requested or created. The index and staged content stay unchanged, and GitDash cannot undo this discard.",
            Some(Mode::Create) if result.status == Status::Applied => "GitDash created a private recovery before changing any file. The index and staged content stayed unchanged.",
            Some(Mode::Create) => "Recovery creation was selected. GitDash changes no file before a private recovery is durable, and the index and staged content stay unchanged.",
        };
    }
    if result.status == Status::Failed {
        return "Undo is incomplete. The listed dispositions record what was reviewed; externally changed paths are preserved, Undo does not write the index, and the recovery remains available when the result above reports that it was kept.";
    }
    "Undo restores only paths still at the recorded discard state. Already-original paths stay unchanged, externally changed paths are preserved, and Undo does not write the index."
}

#[cfg(test)]
mod tests {
    //! What each dialog says and offers. These sentences were checked by the interface's
    //! `DiscardDialog.test.tsx` before they moved here, and are kept word for word.
    use super::*;
    use serde_json::{json, Value};

    fn plan(over: Value) -> Result_ {
        let mut base = json!({
            "operation": "discard", "recoveryMode": null, "repo": "/code/x", "status": "ready",
            "message": "Ready to recover and discard 2 exact working-tree paths",
            "confirmationToken": "discard-token", "recoveryId": "",
            "paths": [
                {"path": "src/changed.ts", "kind": "tracked", "action": "restoreFromIndex", "undoEffect": null},
                {"path": "new file.txt", "kind": "untracked", "action": "removeUntracked", "undoEffect": null},
                {"path": "src/old-name.ts", "kind": "stagedAbsent", "action": "keepAbsent", "undoEffect": null},
            ],
        });
        base.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    fn undo(over: Value) -> Result_ {
        let mut base = json!({
            "operation": "undo", "confirmationToken": "undo-token", "recoveryId": "recovery-42",
            "message": "Ready to restore exact paths from recovery recovery-42",
            "paths": [
                {"path": "src/changed.ts", "kind": "tracked", "action": "restoreFromIndex", "undoEffect": "restore"},
                {"path": "new file.txt", "kind": "untracked", "action": "removeUntracked", "undoEffect": "alreadyOriginal"},
                {"path": "src/external.ts", "kind": "tracked", "action": "restoreFromIndex", "undoEffect": "preserveDiverged"},
            ],
        });
        base.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        plan(base)
    }

    fn recovery() -> DiscardRecoverySummary {
        serde_json::from_value(json!({
            "recoveryId": "recovery-42",
            "expectedRecoveryOid": "1111111111111111111111111111111111111111",
            "createdAtMs": 1755000000000u64,
            "headOid": "2222222222222222222222222222222222222222",
            "sealed": true, "paths": ["src/changed.ts", "new file.txt"],
        }))
        .unwrap()
    }

    fn dropped(over: Value) -> DiscardRecoveryDropResult {
        let mut base = json!({
            "repo": "/code/x", "recoveryId": "recovery-42",
            "expectedRecoveryOid": "1111111111111111111111111111111111111111",
            "status": "ready", "message": "Ready to drop discard recovery recovery-42",
        });
        base.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    /// Everything a reader sees, in one string, the way the interface lays it out.
    fn text(dialog: &DiscardDialog) -> String {
        let mut all = vec![dialog.title.clone()];
        all.extend(dialog.message.clone());
        if let Some(recovery) = &dialog.recovery {
            all.push(format!("Recovery {}", recovery.recovery_id));
            all.extend(recovery.head_short.clone());
            all.push(recovery.seal.clone());
            all.extend(recovery.paths.clone());
        }
        all.extend(dialog.summary.clone());
        for line in &dialog.paths {
            all.push(format!("{} {}", line.path, line.disposition));
        }
        all.extend(dialog.safety.clone());
        all.extend(dialog.recovery_id.as_ref().map(|id| format!("Recovery: {id}")));
        all.extend(dialog.warnings.clone());
        all.extend(dialog.actions.iter().map(|action| action.label.clone()));
        all.join("\n")
    }

    fn labels(dialog: &DiscardDialog) -> Vec<&str> {
        dialog.actions.iter().map(|action| action.label.as_str()).collect()
    }

    #[test]
    fn dialogs_say_what_they_said() {
        let omitted = json!({"status": "applied", "recoveryMode": "omit", "confirmationToken": ""});
        // A name, the dialog, texts it says, texts it must not say, its actions, its dismiss.
        type Texts = Vec<&'static str>;
        type Case = (&'static str, DiscardDialog, Texts, Texts, Texts, &'static str);
        let cases: Vec<Case> = vec![
            (
                "a ready discard",
                review_dialog(&plan(json!({})), "src and new file.txt", None),
                vec![
                    "Discard working-tree changes in src and new file.txt?",
                    "src/changed.ts replace working copy with the current index version",
                    "new file.txt remove the New file from the working copy",
                    "src/old-name.ts leave this already-absent path unchanged",
                    "Both choices change only the working copy",
                    "preserve the index and staged content",
                    "Discard without recovery cannot be undone by GitDash",
                ],
                vec![],
                vec!["Discard without recovery", "Create recovery and discard"],
                "Cancel",
            ),
            (
                "an engine refusal",
                review_dialog(
                    &plan(json!({"status": "refused", "confirmationToken": "",
                        "message": "src/changed.ts changed after the plan was created"})),
                    "x",
                    None,
                ),
                vec!["Discard unavailable", "changed after the plan was created", "No discard choice was confirmed"],
                vec!["Recovery creation was selected", "Create recovery and discard"],
                vec![],
                "Close",
            ),
            (
                "a mode-neutral planning failure",
                review_dialog(
                    &plan(json!({"status": "failed", "confirmationToken": "",
                        "message": "The discard engine returned no operation result."})),
                    "x",
                    None,
                ),
                vec!["Discard unavailable", "No discard choice was confirmed"],
                vec!["does not identify the confirmed recovery mode", "Recovery creation was selected", "Discard without recovery"],
                vec![],
                "Close",
            ),
            (
                "a receipt with a recovery",
                receipt_dialog(
                    &plan(json!({"status": "applied", "recoveryMode": "create", "confirmationToken": "",
                        "recoveryId": "recovery-42",
                        "message": "Discarded 2 exact working-tree paths after writing recovery recovery-42"})),
                    None,
                ),
                vec!["Working-tree changes discarded", "Recovery: recovery-42", "The index and staged content stayed unchanged"],
                vec![],
                vec!["Undo…"],
                "Close",
            ),
            (
                "a receipt without a recovery",
                receipt_dialog(&plan(omitted.clone()), None),
                vec!["Working-tree changes discarded", "No private recovery was requested or created", "GitDash cannot undo this discard"],
                vec!["Recovery:", "Undo…"],
                vec![],
                "Close",
            ),
            (
                "a partial failure without a recovery",
                receipt_dialog(
                    &plan(json!({"status": "failed", "recoveryMode": "omit", "confirmationToken": "",
                        "message": "Earlier paths may already have been discarded"})),
                    None,
                ),
                vec!["Discard failed without recovery", "Earlier paths may already have been discarded"],
                vec!["Undo…"],
                vec![],
                "Close",
            ),
            (
                "a no-recovery receipt that names a recovery",
                receipt_dialog(
                    &plan(json!({"status": "applied", "recoveryMode": "omit", "confirmationToken": "",
                        "recoveryId": "unexpected-recovery"})),
                    None,
                ),
                vec!["a no-recovery operation unexpectedly returned a recovery identifier"],
                vec!["Undo…"],
                vec![],
                "Close",
            ),
            (
                "a ready Forget",
                drop_review_dialog(&dropped(json!({})), &recovery(), None),
                vec![
                    "Forget this discard recovery?", "Recovery recovery-42", "222222222222",
                    "src/changed.ts", "Sealed recovery", "does not change the working tree or index",
                    "Git may later garbage-collect the data",
                ],
                vec![],
                vec!["Forget recovery"],
                "Cancel",
            ),
            (
                "a Forget refused after review",
                drop_review_dialog(
                    &dropped(json!({"status": "refused",
                        "message": "Recovery changed after confirmation; nothing was dropped"})),
                    &recovery(),
                    None,
                ),
                vec!["Recovery cannot be forgotten", "changed after confirmation"],
                vec!["Forget recovery"],
                vec![],
                "Close",
            ),
            (
                "a ready Undo",
                review_dialog(&undo(json!({})), "x", None),
                vec![
                    "Undo path dispositions — restore: 1 path; already original: 1 path; preserve external changes: 1 path.",
                    "restore — saved pre-discard working-copy state",
                    "already original — leave unchanged",
                    "preserve — externally changed working-copy state",
                    "externally changed paths are preserved",
                    "Undo does not write the index",
                ],
                vec!["replace working copy with the current index", "remove the New file"],
                vec!["Restore changes"],
                "Cancel",
            ),
            (
                "an Undo plan missing a disposition",
                review_dialog(
                    &undo(json!({"paths": [
                        {"path": "src/changed.ts", "kind": "tracked", "action": "restoreFromIndex", "undoEffect": null},
                        {"path": "new file.txt", "kind": "untracked", "action": "removeUntracked", "undoEffect": "alreadyOriginal"},
                    ]})),
                    "x",
                    None,
                ),
                vec!["Undo unavailable", "1 path unavailable", "Undo disposition unavailable", "No operation can be confirmed from this data"],
                vec!["Restore changes"],
                vec![],
                "Close",
            ),
            (
                "a partial Undo",
                receipt_dialog(
                    &undo(json!({"status": "failed", "confirmationToken": "",
                        "message": "Undo restored 1 path, left 1 already-original path unchanged, and preserved 1 externally changed path; recovery recovery-42 was kept for inspection or retry"})),
                    None,
                ),
                vec![
                    "Undo incomplete",
                    "Undo path dispositions — restore: 1 path; already original: 1 path; preserve external changes: 1 path.",
                    "preserve — externally changed working-copy state",
                    "recovery recovery-42 was kept", "Undo is incomplete", "Undo does not write the index",
                ],
                vec!["Discard stopped safely"],
                vec![],
                "Close",
            ),
            (
                "a completed Undo",
                receipt_dialog(
                    &undo(json!({"status": "undone", "confirmationToken": "",
                        "message": "Undo restored 1 path; 1 path was already original",
                        "paths": [
                            {"path": "src/changed.ts", "kind": "tracked", "action": "restoreFromIndex", "undoEffect": "restore"},
                            {"path": "new file.txt", "kind": "untracked", "action": "removeUntracked", "undoEffect": "alreadyOriginal"},
                        ]})),
                    None,
                ),
                vec!["Undo completed", "restore: 1 path; already original: 1 path"],
                vec!["Discard undone"],
                vec![],
                "Close",
            ),
        ];
        for (name, dialog, says, never, actions, dismiss) in cases {
            let shown = text(&dialog);
            for words in says {
                assert!(shown.contains(words), "{name}: missing {words:?} in\n{shown}");
            }
            for words in never {
                assert!(!shown.contains(words), "{name}: has {words:?} in\n{shown}");
            }
            assert_eq!(labels(&dialog), actions, "{name}");
            if name == "a ready discard" || name == "a ready Forget" {
                assert!(dialog.actions.iter().all(|action| action.danger), "{name}");
            }
            assert_eq!(dialog.dismiss, dismiss, "{name}");
            assert!(!dialog.progress, "{name}");
        }
    }

    #[test]
    fn work_under_way_says_what_it_is_doing() {
        let cases = [
            (Workflow::Discard, false, 0, "Preparing discard…", "Reading the index and every exact working-tree path before confirmation."),
            (Workflow::Undo, false, 0, "Preparing Undo…", "Rechecking the recovery and every exact current path before confirmation."),
            (Workflow::Discard, true, 3, "Discarding working-tree changes…", "Applying the confirmed discard plan to 3 exact paths."),
            (Workflow::Undo, true, 3, "Restoring discarded changes…", "Restoring the confirmed recovery across 3 exact paths."),
            (Workflow::Forget, false, 0, "Preparing to forget recovery…", "Checking the recovery's exact Git object identity before confirmation."),
            (Workflow::Forget, true, 0, "Forgetting discard recovery…", "Deleting only the exact private recovery version that was reviewed; the working tree and index stay unchanged."),
        ];
        for (workflow, applying, paths, title, message) in cases {
            let dialog = progress_dialog(workflow, applying, paths);
            assert_eq!(dialog.title, title);
            assert_eq!(dialog.message.as_deref(), Some(message));
            assert!(dialog.progress && dialog.actions.is_empty(), "{title}");
        }
    }

    #[test]
    fn every_dialog_knows_its_stage() {
        let discard_receipt =
            plan(json!({"status": "applied", "recoveryMode": "create", "confirmationToken": "", "recoveryId": "r-1"}));
        let cases = [
            ("a discard review", review_dialog(&plan(json!({})), "x", None), Stage::DiscardReview),
            ("an Undo review", review_dialog(&undo(json!({})), "x", None), Stage::UndoReview),
            ("a receipt that made a recovery", receipt_dialog(&discard_receipt, None), Stage::Receipt),
            ("a forget review", drop_review_dialog(&dropped(json!({})), &recovery(), None), Stage::ForgetReview),
            ("a forget receipt", drop_receipt_dialog(&dropped(json!({"status": "dropped"})), &recovery(), None), Stage::ForgetReceipt),
            ("an error", error_dialog(None, "m"), Stage::Error),
            ("progress", progress_dialog(Workflow::Discard, true, 1), Stage::Progress),
        ];
        for (name, dialog, stage) in cases {
            assert_eq!(dialog.stage, stage, "{name}");
        }
        assert_eq!(labels(&receipt_dialog(&discard_receipt, None)), ["Undo…"]);
    }

    #[test]
    fn a_failed_refresh_says_when_what_is_listed_may_be_old() {
        assert_eq!(
            inventory_refresh_failed("no engine", false),
            "Could not refresh discard recoveries: no engine"
        );
        assert!(inventory_refresh_failed("no engine", true).ends_with(" The records below may be stale."));
        let mut unsealed = recovery();
        unsealed.sealed = false;
        assert!(recovery_view(&unsealed).undo_help.starts_with("Undo is unavailable"));
        assert!(recovery_view(&recovery()).undo_help.starts_with("Plan a fail-closed Undo"));
    }
}
