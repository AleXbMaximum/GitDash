//! The serde shapes behind the `wire` feature, against the JSON `to_json()` writes.
//!
//! The hand-written writers stay the engine's only output path; serde exists for a client
//! that links this crate and wants typed records instead of parsing text. Two independent
//! descriptions of one shape drift silently, so every exported record is compared here
//! value for value, and every enum variant spelling against `as_str()`.

use crate::domain::operation::{OpResult, Reason, Status, Tone};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::{
    PublishEligibility, RemoteBranchTip, Repo, RepoSkipKind, UnpushedBranch, WorkingTreeChange,
    WorkingTreeChangeCategory, WorkingTreeConflictKind, WorkingTreeSideStatus,
    WorkingTreeStatusEntry,
};
use crate::features::changes::discard::contract::{
    DiscardOperation, DiscardOperationResult, DiscardPathAction, DiscardPathKind, DiscardPathPlan,
    DiscardRecoveryDropResult, DiscardRecoveryDropStatus, DiscardRecoveryInventory,
    DiscardRecoveryMode, DiscardRecoverySummary, DiscardStatus, DiscardUndoPathEffect,
};
use crate::features::changes::query::diff::{FileDiff, FileDiffStatus, RepoDiff};
use crate::features::changes::query::ignore::IgnoreList;
use crate::features::history::query::detail::{GraphCommit, RepoDetail};
use crate::features::history::query::show::{CommitDetail, CommitFile};
use crate::features::remotes::query::RemoteCheck;
use crate::features::stash::query::{StashEntry, StashList};
use crate::features::worktrees::query::{Worktree, WorktreeList};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;

/// Exercises the escaping both writers must agree on: quotes, backslashes, newlines and a
/// control character, plus non-ASCII.
const AWKWARD: &str = "a \"quoted\" \\ path\nline\t\u{1} 中";

struct Record {
    name: String,
    /// `to_json()` parsed, minus the keys serde deliberately does not carry.
    written: Value,
    serialized: Value,
    /// `to_json()` text read back through serde and written out again.
    reserialized: Value,
}

fn record<T: Serialize + DeserializeOwned>(
    name: &str,
    value: T,
    to_json: fn(&T) -> String,
    not_carried: &[&str],
) -> Record {
    let text = to_json(&value);
    let mut written: Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{name}: to_json() is not valid JSON ({e}): {text}"));
    let object = written
        .as_object_mut()
        .unwrap_or_else(|| panic!("{name}: to_json() is not an object: {text}"));
    for key in not_carried {
        assert!(
            object.remove(*key).is_some(),
            "{name}: expected to_json() to write {key:?}, so that dropping it is a real exception"
        );
    }
    let back: T = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{name}: serde cannot read what to_json() wrote ({e}): {text}"));
    Record {
        name: name.to_string(),
        written,
        serialized: serde_json::to_value(&value).expect("serializes"),
        reserialized: serde_json::to_value(&back).expect("serializes"),
    }
}

fn op_result() -> OpResult {
    OpResult::new(AWKWARD, "rel", Status::Failed, "message")
        .count(3)
        .head_oid("1111111111111111111111111111111111111111")
        .git_says("fatal: something")
        .because(Reason::RemoteRejected)
}

fn working_tree_change() -> WorkingTreeChange {
    WorkingTreeChange {
        category: WorkingTreeChangeCategory::Renamed,
        file: "new.txt".into(),
        from: AWKWARD.into(),
        staged: true,
        unstaged: false,
        untracked: true,
        conflicted: false,
    }
}

fn remote_branch_tip() -> RemoteBranchTip {
    RemoteBranchTip {
        name: "origin/main".into(),
        oid: "2222222222222222222222222222222222222222".into(),
    }
}

fn unpushed_branch() -> UnpushedBranch {
    UnpushedBranch {
        name: "feature/login".into(),
        upstream: Some("origin/feature/login".into()),
        ahead: Some(2),
    }
}

fn status_entry() -> WorkingTreeStatusEntry {
    WorkingTreeStatusEntry {
        file: "a.txt".into(),
        from: "b.txt".into(),
        index_status: WorkingTreeSideStatus::TypeChanged,
        worktree_status: WorkingTreeSideStatus::Unmerged,
        conflict_kind: WorkingTreeConflictKind::DeletedByThem,
    }
}

fn repo() -> Repo {
    Repo {
        path: AWKWARD.into(),
        rel: "rel".into(),
        branch: "main".into(),
        upstream: "origin/main".into(),
        upstream_local_ref: "refs/remotes/origin/main".into(),
        upstream_remote: "origin".into(),
        upstream_remote_ref: "refs/heads/main".into(),
        remotes: vec!["origin".into(), "upstream".into()],
        staged: 1,
        ahead: -1,
        last_fetch: i64::MAX,
        working_tree_changes: vec![working_tree_change()],
        rename_detection_error: "too many".into(),
        stash_summaries: vec!["stash@{0}: wip".into()],
        skip_kind: RepoSkipKind::DetachedHead,
        publish_eligibility: PublishEligibility::Branch,
        remote_branch_tips: vec![remote_branch_tip()],
        unpushed_branches: vec![
            unpushed_branch(),
            UnpushedBranch {
                name: "local-only".into(),
                upstream: None,
                ahead: None,
            },
        ],
        push_access: PushAccess::Readonly,
        conflicts: vec!["c.txt".into()],
        ..Repo::default()
    }
}

fn discard_path_plan() -> DiscardPathPlan {
    DiscardPathPlan {
        path: "a.txt".into(),
        kind: DiscardPathKind::StagedAbsent,
        action: DiscardPathAction::KeepAbsent,
        undo_effect: Some(DiscardUndoPathEffect::PreserveDiverged),
    }
}

fn discard_recovery_summary() -> DiscardRecoverySummary {
    DiscardRecoverySummary {
        recovery_id: "r1".into(),
        expected_recovery_oid: "3333333333333333333333333333333333333333".into(),
        created_at_ms: u64::MAX,
        head_oid: Some("4444444444444444444444444444444444444444".into()),
        sealed: true,
        paths: vec!["a.txt".into()],
    }
}

fn graph_commit() -> GraphCommit {
    GraphCommit {
        sha: "5555555555555555555555555555555555555555".into(),
        parents: vec!["p1".into(), "p2".into()],
        refs: vec!["tag: v1".into()],
        head: true,
        author: AWKWARD.into(),
        time: 1_700_000_000,
        subject: "subject".into(),
    }
}

fn commit_file() -> CommitFile {
    CommitFile {
        file: "a.txt".into(),
        status: "M".into(),
        insertions: 4,
        deletions: 5,
        binary: true,
    }
}

fn file_diff() -> FileDiff {
    FileDiff {
        file: "a.txt".into(),
        status: FileDiffStatus::Unmerged,
        insertions: 6,
        deletions: 7,
        binary: false,
        truncated: true,
        body: AWKWARD.into(),
    }
}

fn stash_entry() -> StashEntry {
    StashEntry {
        index: 0,
        reference: "stash@{0}".into(),
        sha: "6666666666666666666666666666666666666666".into(),
        message: "wip".into(),
        date: 1_700_000_001,
        files: vec!["a.txt".into(), "b.txt".into()],
        new_files: vec!["b.txt".into()],
    }
}

fn worktree() -> Worktree {
    Worktree {
        path: "/w".into(),
        head: "7777777777777777777777777777777777777777".into(),
        branch: "side".into(),
        main: true,
        locked: true,
        locked_reason: "usb".into(),
        prunable: true,
        prunable_reason: "gone".into(),
        ..Worktree::default()
    }
}

/// Every exported record, populated so each optional key is present at least once and each
/// absent-key rule is exercised by a default value beside it.
fn records() -> Vec<Record> {
    vec![
        record("OpResult", op_result(), OpResult::to_json, &[]),
        record(
            "OpResult (absent optionals)",
            OpResult::new("", "", Status::Updated, ""),
            OpResult::to_json,
            &[],
        ),
        // `extra` splices a caller-shaped key that serde skips both ways.
        record(
            "OpResult (extra)",
            op_result().extra("branches", r#"["a","b"]"#.to_string()),
            OpResult::to_json,
            &["branches"],
        ),
        record("Repo", repo(), Repo::to_json, &["dirty"]),
        record("Repo (default)", Repo::default(), Repo::to_json, &["dirty"]),
        record(
            "WorkingTreeChange",
            working_tree_change(),
            WorkingTreeChange::to_json,
            &[],
        ),
        record(
            "RemoteBranchTip",
            remote_branch_tip(),
            RemoteBranchTip::to_json,
            &[],
        ),
        record(
            "UnpushedBranch",
            unpushed_branch(),
            UnpushedBranch::to_json,
            &[],
        ),
        record(
            "UnpushedBranch (default)",
            UnpushedBranch::default(),
            UnpushedBranch::to_json,
            &[],
        ),
        record(
            "WorkingTreeStatusEntry",
            status_entry(),
            WorkingTreeStatusEntry::to_json,
            &[],
        ),
        record(
            "DiscardPathPlan",
            discard_path_plan(),
            DiscardPathPlan::to_json,
            &[],
        ),
        record(
            "DiscardPathPlan (default)",
            DiscardPathPlan::default(),
            DiscardPathPlan::to_json,
            &[],
        ),
        record(
            "DiscardOperationResult",
            DiscardOperationResult {
                operation: DiscardOperation::Undo,
                recovery_mode: Some(DiscardRecoveryMode::Omit),
                repo: "/r".into(),
                status: DiscardStatus::Undone,
                message: AWKWARD.into(),
                confirmation_token: "token".into(),
                recovery_id: "r1".into(),
                paths: vec![discard_path_plan(), DiscardPathPlan::default()],
            },
            DiscardOperationResult::to_json,
            &[],
        ),
        record(
            "DiscardOperationResult (default)",
            DiscardOperationResult::default(),
            DiscardOperationResult::to_json,
            &[],
        ),
        record(
            "DiscardRecoverySummary",
            discard_recovery_summary(),
            DiscardRecoverySummary::to_json,
            &[],
        ),
        record(
            "DiscardRecoverySummary (default)",
            DiscardRecoverySummary::default(),
            DiscardRecoverySummary::to_json,
            &[],
        ),
        record(
            "DiscardRecoveryInventory",
            DiscardRecoveryInventory {
                repo: "/r".into(),
                recoveries: vec![
                    discard_recovery_summary(),
                    DiscardRecoverySummary::default(),
                ],
            },
            DiscardRecoveryInventory::to_json,
            &[],
        ),
        record(
            "DiscardRecoveryDropResult",
            DiscardRecoveryDropResult {
                repo: "/r".into(),
                recovery_id: "r1".into(),
                expected_recovery_oid: "8888888888888888888888888888888888888888".into(),
                status: DiscardRecoveryDropStatus::Dropped,
                message: "dropped".into(),
            },
            DiscardRecoveryDropResult::to_json,
            &[],
        ),
        record("FileDiff", file_diff(), FileDiff::to_json, &[]),
        record(
            "RepoDiff",
            RepoDiff {
                path: "/r".into(),
                rel: "r".into(),
                branch: "main".into(),
                staged: true,
                files: vec![file_diff(), FileDiff::default()],
            },
            RepoDiff::to_json,
            &[],
        ),
        record(
            "IgnoreList",
            IgnoreList {
                path: "/r".into(),
                rel: "r".into(),
                ignored: vec!["target/".into()],
                message: "".into(),
            },
            IgnoreList::to_json,
            &[],
        ),
        record("GraphCommit", graph_commit(), GraphCommit::to_json, &[]),
        record(
            "RepoDetail",
            RepoDetail {
                index_identity: "index".into(),
                path: "/r".into(),
                rel: "r".into(),
                branch: "main".into(),
                upstream: "origin/main".into(),
                remote: "github.com/o/r".into(),
                ahead: 1,
                behind: 2,
                graph: vec!["* abc".into()],
                changes: vec![status_entry()],
                commits: vec![graph_commit()],
                head: Some(graph_commit()),
            },
            RepoDetail::to_json,
            &[],
        ),
        record(
            "RepoDetail (default)",
            RepoDetail::default(),
            RepoDetail::to_json,
            &[],
        ),
        record(
            "CommitDetail",
            CommitDetail {
                sha: "9999999999999999999999999999999999999999".into(),
                short: "9999999".into(),
                parents: vec!["p".into()],
                author: "a".into(),
                email: "a@example.invalid".into(),
                time: 1,
                refs: vec!["main".into()],
                subject: "s".into(),
                body: AWKWARD.into(),
                files: vec![commit_file()],
            },
            CommitDetail::to_json,
            &[],
        ),
        record("CommitFile", commit_file(), CommitFile::to_json, &[]),
        record(
            "RemoteCheck",
            RemoteCheck {
                path: "/r".into(),
                rel: "r".into(),
                behind: true,
                message: "unreachable".into(),
            },
            RemoteCheck::to_json,
            &[],
        ),
        record("StashEntry", stash_entry(), StashEntry::to_json, &[]),
        record(
            "StashList",
            StashList {
                path: "/r".into(),
                rel: "r".into(),
                stashes: vec![stash_entry()],
            },
            StashList::to_json,
            &[],
        ),
        record("Worktree", worktree(), Worktree::to_json, &[]),
        record(
            "WorktreeList",
            WorktreeList {
                path: "/r".into(),
                rel: "r".into(),
                entries: vec![worktree(), Worktree::default()],
            },
            WorktreeList::to_json,
            &[],
        ),
    ]
}

#[test]
fn serde_writes_and_reads_exactly_what_to_json_writes() {
    for r in records() {
        assert_eq!(
            r.written, r.serialized,
            "{}: left is to_json(), right is serde's serialization",
            r.name
        );
        assert_eq!(
            r.written, r.reserialized,
            "{}: to_json() read back through serde and written again changed",
            r.name
        );
    }
}

#[test]
fn op_result_extra_is_written_by_to_json_only() {
    let with_extra = op_result().extra("branches", r#"["a"]"#.to_string());
    let text = with_extra.to_json();
    assert!(text.contains(r#""branches":["a"]"#), "{text}");

    let serialized = serde_json::to_value(&with_extra).expect("serializes");
    assert!(
        serialized.get("branches").is_none(),
        "serde must not invent the spliced key: {serialized}"
    );
    let back: OpResult = serde_json::from_str(&text).expect("reads to_json()");
    assert!(back.extra.is_none(), "the spliced key is not read back");
}

struct Spelling {
    enum_name: &'static str,
    wire: &'static str,
    serialized: Value,
    /// The variant serde reads from the wire string, spelled by `as_str()` again.
    read_back: String,
}

fn spellings<T: Serialize + DeserializeOwned>(
    enum_name: &'static str,
    all: &[T],
    as_str: fn(&T) -> &'static str,
) -> Vec<Spelling> {
    all.iter()
        .map(|variant| {
            let wire = as_str(variant);
            let back: T = serde_json::from_value(Value::String(wire.to_string()))
                .unwrap_or_else(|e| panic!("{enum_name}: serde cannot read {wire:?} ({e})"));
            Spelling {
                enum_name,
                wire,
                serialized: serde_json::to_value(variant).expect("serializes"),
                read_back: as_str(&back).to_string(),
            }
        })
        .collect()
}

#[test]
fn serde_spells_every_enum_variant_as_as_str_does() {
    let tones = [Tone::Ok, Tone::Neutral, Tone::Warning, Tone::Failed];
    let table = [
        spellings("Status", Status::ALL, |v| v.as_str()),
        spellings("Reason", Reason::ALL, |v| v.as_str()),
        spellings("Tone", &tones, |v| v.as_str()),
        spellings("PushAccess", PushAccess::ALL, |v| v.as_str()),
        spellings("RepoSkipKind", RepoSkipKind::ALL, |v| v.as_str()),
        spellings("PublishEligibility", PublishEligibility::ALL, |v| {
            v.as_str()
        }),
        spellings(
            "WorkingTreeChangeCategory",
            WorkingTreeChangeCategory::ALL,
            |v| v.as_str(),
        ),
        spellings("WorkingTreeSideStatus", WorkingTreeSideStatus::ALL, |v| {
            v.as_str()
        }),
        spellings(
            "WorkingTreeConflictKind",
            WorkingTreeConflictKind::ALL,
            |v| v.as_str(),
        ),
        spellings("DiscardOperation", DiscardOperation::ALL, |v| v.as_str()),
        spellings("DiscardRecoveryMode", DiscardRecoveryMode::ALL, |v| {
            v.as_str()
        }),
        spellings("DiscardStatus", DiscardStatus::ALL, |v| v.as_str()),
        spellings("DiscardPathKind", DiscardPathKind::ALL, |v| v.as_str()),
        spellings("DiscardPathAction", DiscardPathAction::ALL, |v| v.as_str()),
        spellings("DiscardUndoPathEffect", DiscardUndoPathEffect::ALL, |v| {
            v.as_str()
        }),
        spellings(
            "DiscardRecoveryDropStatus",
            DiscardRecoveryDropStatus::ALL,
            |v| v.as_str(),
        ),
        spellings("FileDiffStatus", FileDiffStatus::ALL, |v| v.as_str()),
    ];
    for s in table.iter().flatten() {
        assert_eq!(
            s.serialized,
            Value::String(s.wire.to_string()),
            "{}: serde and as_str() spell a variant differently",
            s.enum_name
        );
        assert_eq!(
            s.read_back, s.wire,
            "{}: {:?} reads back as a different variant",
            s.enum_name, s.wire
        );
    }
}
