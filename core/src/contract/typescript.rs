//! The seam between this engine and the TypeScript that reads it.
//!
//! ts-rs writes the *types* out of the struct declarations; this module covers the two
//! things it cannot:
//!
//! 1. **Checks that what `to_json()` writes is what the frontend was told to expect.** The
//!    struct definitions are the single source of the field list, but there are still two
//!    readers of them: the hand-written `Obj::new().s(...)` chains, and ts-rs. Nothing in
//!    the type system ties those together — a field added to the struct and to the TS export
//!    can still be forgotten in the writer, and the symptom would be a column that silently
//!    reads `undefined` in the UI. So this compares them directly: the keys of an actual
//!    `to_json()` against the field names of the actual exported type.
//! 2. **Writes the status → tone table out as TypeScript.** That is a value, not a type, so
//!    ts-rs has nothing to say about it, and it used to be a second table maintained by hand
//!    in the retired flat `app/src/models.ts`.
//!
//! All of it runs as part of `npm run bindings`, in the same `cargo test --features ts` that
//! regenerates `app/src/client/generated/engine/`.

use crate::domain::operation::{OpResult, Reason, Status};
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
use ts_rs::{Config, TS};

/// Where the exported TypeScript lands. Anchored to the manifest, which is also what ts-rs
/// resolves its `export_to` against, so everything generated here ends up in one directory
/// however cargo was invoked.
const GENERATED_ENGINE_CONTRACTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../app/src/client/generated/engine"
);

#[test]
fn wire_shapes_match_the_exported_bindings() {
    // There are two deliberate exceptions to the fixed-field contract. `dirty` is derived
    // from staged/unstaged/untracked, so it is a method here (`Repo::dirty()`) and a helper
    // over there (`isDirty()`) — neither side declares it as a field. It stays on the wire
    // because the CLI contract has carried it since the bash version, and agents read it.
    // `OpResult::extra` may splice one operation-specific key into its envelope; the caller
    // that requested that operation owns the payload, so it has no single TypeScript shape
    // for this fixed-field comparison to check.
    check::<Repo>("Repo", &Repo::default().to_json(), &["dirty"]);
    check::<WorkingTreeChange>(
        "WorkingTreeChange",
        &WorkingTreeChange::default().to_json(),
        &[],
    );
    check::<RemoteBranchTip>(
        "RemoteBranchTip",
        &RemoteBranchTip::default().to_json(),
        &[],
    );
    check::<UnpushedBranch>("UnpushedBranch", &UnpushedBranch::default().to_json(), &[]);
    check::<WorkingTreeStatusEntry>(
        "WorkingTreeStatusEntry",
        &WorkingTreeStatusEntry::default().to_json(),
        &[],
    );
    check::<DiscardPathPlan>(
        "DiscardPathPlan",
        &DiscardPathPlan::default().to_json(),
        &[],
    );
    check::<DiscardOperationResult>(
        "DiscardOperationResult",
        &DiscardOperationResult::default().to_json(),
        &[],
    );
    check::<DiscardRecoverySummary>(
        "DiscardRecoverySummary",
        &DiscardRecoverySummary::default().to_json(),
        &[],
    );
    check::<DiscardRecoveryInventory>(
        "DiscardRecoveryInventory",
        &DiscardRecoveryInventory::default().to_json(),
        &[],
    );
    check::<DiscardRecoveryDropResult>(
        "DiscardRecoveryDropResult",
        &DiscardRecoveryDropResult::default().to_json(),
        &[],
    );

    // Populated rather than default: gitSays, reason and advice are emitted only when
    // present, so an empty result would declare three fields it never writes and the
    // comparison would pass for the wrong reason.
    check::<OpResult>(
        "OpResult",
        &OpResult::new("", "", Status::Failed, "")
            .git_says("fatal: something")
            .because(Reason::Overwrite)
            .to_json(),
        &[],
    );
    check::<RepoDetail>("RepoDetail", &RepoDetail::default().to_json(), &[]);
    check::<GraphCommit>("GraphCommit", &GraphCommit::default().to_json(), &[]);
    check::<CommitDetail>("CommitDetail", &CommitDetail::default().to_json(), &[]);
    check::<CommitFile>("CommitFile", &CommitFile::default().to_json(), &[]);
    check::<RepoDiff>("RepoDiff", &RepoDiff::default().to_json(), &[]);
    check::<FileDiff>("FileDiff", &FileDiff::default().to_json(), &[]);
    check::<StashList>("StashList", &StashList::default().to_json(), &[]);
    check::<StashEntry>("StashEntry", &StashEntry::default().to_json(), &[]);
    check::<RemoteCheck>("RemoteCheck", &RemoteCheck::default().to_json(), &[]);
    check::<IgnoreList>("IgnoreList", &IgnoreList::default().to_json(), &[]);
    check::<WorktreeList>("WorktreeList", &WorktreeList::default().to_json(), &[]);
    check::<Worktree>("Worktree", &Worktree::default().to_json(), &[]);
}

fn check<T: TS>(name: &str, json: &str, computed: &[&str]) {
    let mut written = json_keys(json);
    let mut declared = ts_fields::<T>();
    declared.extend(computed.iter().map(|s| s.to_string()));

    written.sort();
    declared.sort();
    assert_eq!(
        written, declared,
        "{name}: to_json() and the exported TypeScript type disagree about the fields. \
         Left is what goes out on the wire, right is what app/src/client/generated/engine/{name}.ts promises."
    );
}

/// The top-level keys of a JSON object, in the order they were written.
fn json_keys(json: &str) -> Vec<String> {
    let bytes = json.as_bytes();
    let mut keys = Vec::new();
    let mut depth = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'"' => {
                // Walk to the closing quote, stepping over \" and \\
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end] != b'"' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                // A string is a key when it sits directly inside the outermost object
                // and a colon follows it. Anything else is a value.
                let end = end.min(bytes.len());
                let after = &bytes[(end + 1).min(bytes.len())..];
                let colon = after
                    .iter()
                    .find(|b| !b.is_ascii_whitespace())
                    .is_some_and(|b| *b == b':');
                if depth == 1 && colon {
                    keys.push(String::from_utf8_lossy(&bytes[start..end]).into_owned());
                }
                i = end + 1;
            }
            _ => i += 1,
        }
    }
    keys
}

/// The field names of the TypeScript type ts-rs generates for `T`.
fn ts_fields<T: TS>() -> Vec<String> {
    // Only the field names are read below, and no Config setting touches those.
    let inlined = strip_doc_comments(&T::inline(&Config::default()));
    let body = inlined.trim().trim_start_matches('{').trim_end_matches('}');

    let mut fields = Vec::new();
    let mut depth = 0i32;
    let mut segment = String::new();
    for c in body.chars() {
        match c {
            '{' | '[' | '(' | '<' => depth += 1,
            '}' | ']' | ')' | '>' => depth -= 1,
            // Only a comma at the top level ends a field; the ones inside Array<...>
            // or a nested object belong to the type, not to this list.
            ',' if depth == 0 => {
                push_field(&mut fields, &segment);
                segment.clear();
                continue;
            }
            _ => {}
        }
        segment.push(c);
    }
    push_field(&mut fields, &segment);
    fields
}

fn push_field(out: &mut Vec<String>, segment: &str) {
    let segment = segment.trim();
    if segment.is_empty() {
        return;
    }
    if let Some((name, _)) = segment.split_once(':') {
        // `foo?: string` — the question mark is optionality, not part of the name
        out.push(name.trim().trim_end_matches('?').to_string());
    }
}

/// ts-rs carries the Rust doc comments into the type as `/** ... */`, and those contain
/// commas and colons of their own.
fn strip_doc_comments(ts: &str) -> String {
    let mut out = String::with_capacity(ts.len());
    let mut rest = ts;
    while let Some(open) = rest.find("/*") {
        out.push_str(&rest[..open]);
        match rest[open..].find("*/") {
            Some(close) => rest = &rest[open + close + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// The string a status travels as, against the union the frontend is given.
///
/// These are two independent lowercasings of the same variant names: `Status::as_str()` is
/// written out by hand, and ts-rs derives the union from the variant identifiers via
/// `rename_all = "lowercase"`. Nothing in either language ties them together.
///
/// The failure they would produce is silent and total. Multi-word identifiers are where
/// ts-rs's lowercase rule and a hand-written wire spelling can part company, leaving the
/// engine to write a string that is not in the union at all. `TONES[result.status]`
/// in `app/src/entities/operation/model/operation.ts` looks up a key that does not exist, yields undefined,
/// and the row loses its label. `tsc` is satisfied throughout, because the *type* still says
/// `Status`; only the value is wrong.
#[test]
fn the_wire_spelling_of_every_status_matches_the_exported_union() {
    let mut written: Vec<String> = Status::ALL.iter().map(|s| s.as_str().to_string()).collect();

    let inlined = strip_doc_comments(&Status::inline(&Config::default()));
    let mut exported: Vec<String> = inlined
        .split('|')
        .map(|part| part.trim().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    assert!(
        !exported.is_empty(),
        "the exported union for Status parsed as empty, from {inlined:?}. A check that finds \
         nothing must fail rather than compare two empty lists and pass."
    );

    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "`Status::as_str()` and the TypeScript union ts-rs exports disagree about what goes \
         on the wire. Left is what the engine writes, right is what app/src/client/generated/engine/Status.ts \
         promises.\n\n\
         The two lists come from the same set of variants, so a difference means one of them \
         is spelled differently on each side — check `rename_all` against the wire strings in \
         the `statuses!` block in domain/operation.rs."
    );
}

#[test]
fn working_tree_change_categories_match_the_exported_union() {
    let mut written: Vec<String> = WorkingTreeChangeCategory::ALL
        .iter()
        .map(|category| category.as_str().to_string())
        .collect();
    let inlined = strip_doc_comments(&WorkingTreeChangeCategory::inline(&Config::default()));
    let mut exported: Vec<String> = inlined
        .split('|')
        .map(|part| part.trim().trim_matches('"').trim().to_string())
        .filter(|category| !category.is_empty())
        .collect();

    assert!(!exported.is_empty(), "the exported category union is empty");
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "WorkingTreeChangeCategory::as_str() and its TypeScript union disagree"
    );
}

#[test]
fn file_diff_statuses_match_the_exported_union() {
    let mut written: Vec<String> = FileDiffStatus::ALL
        .iter()
        .map(|status| status.as_str().to_string())
        .collect();
    let mut exported = exported_union::<FileDiffStatus>();
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "FileDiffStatus::as_str() and its TypeScript union disagree"
    );
}

#[test]
fn working_tree_side_statuses_match_the_exported_union() {
    let mut written: Vec<String> = WorkingTreeSideStatus::ALL
        .iter()
        .map(|status| status.as_str().to_string())
        .collect();
    let mut exported = exported_union::<WorkingTreeSideStatus>();
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "WorkingTreeSideStatus::as_str() and its TypeScript union disagree"
    );
}

#[test]
fn working_tree_conflict_kinds_match_the_exported_union() {
    let mut written: Vec<String> = WorkingTreeConflictKind::ALL
        .iter()
        .map(|kind| kind.as_str().to_string())
        .collect();
    let mut exported = exported_union::<WorkingTreeConflictKind>();
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "WorkingTreeConflictKind::as_str() and its TypeScript union disagree"
    );
}

#[test]
fn repository_classification_enums_match_the_exported_unions() {
    let mut written: Vec<String> = RepoSkipKind::ALL
        .iter()
        .map(|kind| kind.as_str().to_string())
        .collect();
    let mut exported = exported_union::<RepoSkipKind>();
    written.sort();
    exported.sort();
    assert_eq!(written, exported, "RepoSkipKind wire spelling drifted");

    let mut written: Vec<String> = PublishEligibility::ALL
        .iter()
        .map(|eligibility| eligibility.as_str().to_string())
        .collect();
    let mut exported = exported_union::<PublishEligibility>();
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "PublishEligibility wire spelling drifted"
    );
}

#[test]
fn discard_wire_enums_match_the_exported_unions() {
    let mut written: Vec<String> = DiscardOperation::ALL
        .iter()
        .map(|operation| operation.as_str().to_string())
        .collect();
    let mut exported = exported_union::<DiscardOperation>();
    written.sort();
    exported.sort();
    assert_eq!(written, exported, "DiscardOperation wire spelling drifted");

    let mut written: Vec<String> = DiscardRecoveryMode::ALL
        .iter()
        .map(|mode| mode.as_str().to_string())
        .collect();
    let mut exported = exported_union::<DiscardRecoveryMode>();
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "DiscardRecoveryMode wire spelling drifted"
    );

    let mut written: Vec<String> = DiscardStatus::ALL
        .iter()
        .map(|status| status.as_str().to_string())
        .collect();
    let mut exported = exported_union::<DiscardStatus>();
    written.sort();
    exported.sort();
    assert_eq!(written, exported, "DiscardStatus wire spelling drifted");

    let mut written: Vec<String> = DiscardPathKind::ALL
        .iter()
        .map(|kind| kind.as_str().to_string())
        .collect();
    let mut exported = exported_union::<DiscardPathKind>();
    written.sort();
    exported.sort();
    assert_eq!(written, exported, "DiscardPathKind wire spelling drifted");

    let mut written: Vec<String> = DiscardPathAction::ALL
        .iter()
        .map(|action| action.as_str().to_string())
        .collect();
    let mut exported = exported_union::<DiscardPathAction>();
    written.sort();
    exported.sort();
    assert_eq!(written, exported, "DiscardPathAction wire spelling drifted");

    let mut written: Vec<String> = DiscardUndoPathEffect::ALL
        .iter()
        .map(|effect| effect.as_str().to_string())
        .collect();
    let mut exported = exported_union::<DiscardUndoPathEffect>();
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "DiscardUndoPathEffect wire spelling drifted"
    );

    let mut written: Vec<String> = DiscardRecoveryDropStatus::ALL
        .iter()
        .map(|status| status.as_str().to_string())
        .collect();
    let mut exported = exported_union::<DiscardRecoveryDropStatus>();
    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "DiscardRecoveryDropStatus wire spelling drifted"
    );
}

fn exported_union<T: TS>() -> Vec<String> {
    strip_doc_comments(&T::inline(&Config::default()))
        .split('|')
        .map(|part| part.trim().trim_matches('"').trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

/// The same check for `Reason`.
///
/// `Reason` carries the only multi-word variants in the engine's exported unions
/// (`remoteRejected`, `upstreamGone`), which is precisely the shape the Status check's own
/// note names as where two independent spellings part company. The app maps this value to
/// a suggested act; a spelling that is not in the union simply never matches, and the
/// guidance silently disappears while tsc stays happy.
#[test]
fn the_wire_spelling_of_every_reason_matches_the_exported_union() {
    let mut written: Vec<String> = Reason::ALL.iter().map(|r| r.as_str().to_string()).collect();

    let inlined = strip_doc_comments(&Reason::inline(&Config::default()));
    let mut exported: Vec<String> = inlined
        .split('|')
        .map(|part| part.trim().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    assert!(
        !exported.is_empty(),
        "the exported union for Reason parsed as empty, from {inlined:?}"
    );

    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "`Reason::as_str()` and the TypeScript union disagree about what goes on the wire."
    );
}

/// The same check for `PushAccess`, and for the same reason.
///
/// It is the value the interface compares against a literal (`pushAccess === "readonly"`)
/// to decide whether to leave a repository out of a batch push. Part company on the
/// spelling and that comparison is simply never true: the read-only clone rejoins every
/// batch, tsc sees nothing wrong because the *type* still says `PushAccess`, and the only
/// symptom is the bug this whole field exists to prevent.
#[test]
fn the_wire_spelling_of_every_push_access_matches_the_exported_union() {
    let mut written: Vec<String> = PushAccess::ALL
        .iter()
        .map(|a| a.as_str().to_string())
        .collect();

    let inlined = strip_doc_comments(&PushAccess::inline(&Config::default()));
    let mut exported: Vec<String> = inlined
        .split('|')
        .map(|part| part.trim().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    assert!(
        !exported.is_empty(),
        "the exported union for PushAccess parsed as empty, from {inlined:?}."
    );

    written.sort();
    exported.sort();
    assert_eq!(
        written, exported,
        "`PushAccess::as_str()` and the TypeScript union disagree about what goes on the \
         wire. Left is what the engine writes, right is what \
         app/src/client/generated/engine/PushAccess.ts promises."
    );
}

/// Every string `PushAccess::parse` has to accept, checked against what `as_str` writes.
///
/// The two are read by different callers — `probe` parses what is in `.git/config`, which
/// nothing but `as_str` ever wrote there — so a variant renamed on one side alone would
/// make every already-marked repository read back as Unknown, silently rejoining batch
/// pushes. The aliases are extra and tested separately below.
#[test]
fn every_push_access_reads_back_from_the_string_it_was_written_as() {
    for access in PushAccess::ALL {
        assert_eq!(
            PushAccess::parse(access.as_str()),
            Some(*access),
            "{} is written into .git/config but does not parse back",
            access.as_str()
        );
    }
    assert_eq!(
        PushAccess::parse("auto"),
        Some(PushAccess::Unknown),
        "the --push-access alias"
    );
    assert_eq!(
        PushAccess::parse("read-only"),
        Some(PushAccess::Readonly),
        "the --push-access alias"
    );
    assert_eq!(
        PushAccess::parse("READONLY"),
        Some(PushAccess::Readonly),
        "case is not significant"
    );
    assert_eq!(
        PushAccess::parse("read0nly"),
        None,
        "a typo is not quietly rounded to a variant"
    );
}

/// Writes `app/src/client/generated/engine/tones.ts` — which of the four tiers each status is shown in.
///
/// A value rather than a type, so ts-rs cannot carry it and this writes it by hand. It is
/// worth generating all the same: the terminal picks its glyph and its ANSI colour from
/// `Status::tone()`, the interface colours every row by the same tiering, and the interface
/// used to hold its own copy of all fourteen rows with nothing but a comment claiming the
/// two agreed.
///
/// Two spellings are checked by tsc rather than here — the keys against the `Status` union
/// and the values against the `Tone` union — because the file this writes is compiled as
/// `Record<Status, Tone>`.
#[test]
fn the_tone_of_every_status_is_written_out_for_the_frontend() {
    let mut ts = String::from(
        "// This file was generated by core/src/contract/typescript.rs. Do not edit this file manually.\n\
         import type { Status } from \"./Status\";\n\
         import type { Tone } from \"./Tone\";\n\n\
         /** Which of the four tiers each status is shown in — the engine's `Status::tone()`. */\n\
         export const TONES: Record<Status, Tone> = {\n",
    );
    for status in Status::ALL {
        ts.push_str(&format!(
            "  {}: \"{}\",\n",
            status.as_str(),
            status.tone().as_str()
        ));
    }
    ts.push_str("};\n");

    let path = std::path::Path::new(GENERATED_ENGINE_CONTRACTS).join("tones.ts");
    std::fs::write(&path, ts).unwrap_or_else(|e| panic!("couldn't write {}: {e}", path.display()));
}
