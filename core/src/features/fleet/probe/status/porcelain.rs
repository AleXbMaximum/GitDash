//! Interpret Git's NUL-delimited porcelain-v2 status format.

use crate::domain::repository::{
    WorkingTreeChange, WorkingTreeChangeCategory as ChangeCategory, WorkingTreeConflictKind,
    WorkingTreeSideStatus, WorkingTreeStatusEntry,
};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// Row hover data is a preview, not a second full status payload. Count fields are untruncated.
pub(super) const WORKING_TREE_CHANGE_CAP_PER_CATEGORY: usize = 50;

/// Everything `status --porcelain=v2 -z --branch` has to say, gathered in one pass.
///
/// Split out of `probe` because it is the only part of it that is a pure function of its
/// input: given the bytes, the answer is fixed. Paths deliberately remain bytes through
/// classification, de-duplication and sorting. Git paths need not be UTF-8, and collapsing
/// distinct paths through lossy conversion would corrupt both the unique-file counts and the
/// later untracked-line calculation. Only the final string DTO crosses that lossy boundary.
#[derive(Debug, Default)]
pub(super) struct StatusFacts {
    pub(super) oid: String,
    pub(super) head: String,
    pub(super) initial: bool,
    pub(super) upstream: String,
    pub(super) ahead: i64,
    pub(super) behind: i64,
    pub(super) staged: i64,
    pub(super) unstaged: i64,
    pub(super) untracked: i64,
    pub(super) changed_files: i64,
    pub(super) new_files: i64,
    pub(super) added_files: i64,
    pub(super) modified_files: i64,
    pub(super) renamed_files: i64,
    pub(super) deleted_files: i64,
    pub(super) working_tree_changes: Vec<WorkingTreeChange>,
    pub(super) status_entries: Vec<WorkingTreeStatusEntry>,
    pub(super) untracked_paths: Vec<Vec<u8>>,
    /// Paths git reports unmerged (`u` records) — the conflicted files of a stopped merge,
    /// rebase, cherry-pick or revert. Collected here because this pass already reads them;
    /// asking `diff --diff-filter=U` separately would be a seventh baseline process for an
    /// answer the status output already carries.
    pub(super) conflicts: Vec<Vec<u8>>,
}

/// A malformed machine-format response must invalidate the whole snapshot. Returning the
/// facts accumulated before a truncated record would present partial counts as authoritative.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ParseError {
    /// One-based logical record number. A type-2 source path belongs to its preceding record.
    pub(super) record: usize,
    pub(super) reason: &'static str,
}

impl ParseError {
    fn at(record: usize, reason: &'static str) -> Self {
        Self { record, reason }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "malformed porcelain-v2 status at record {}: {}",
            self.record, self.reason
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
struct PendingChange {
    category: ChangeCategory,
    from: Vec<u8>,
    staged: bool,
    unstaged: bool,
    untracked: bool,
    conflicted: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct PendingStatusEntry {
    from: Vec<u8>,
    index_status: WorkingTreeSideStatus,
    worktree_status: WorkingTreeSideStatus,
    conflict_kind: WorkingTreeConflictKind,
}

impl PendingStatusEntry {
    fn merge(&mut self, other: Self, at: usize) -> Result<(), ParseError> {
        merge_side(&mut self.index_status, other.index_status, at)?;
        merge_side(&mut self.worktree_status, other.worktree_status, at)?;
        merge_conflict_kind(&mut self.conflict_kind, other.conflict_kind, at)?;
        if self.from.is_empty() {
            self.from = other.from;
        } else if !other.from.is_empty() && self.from != other.from {
            return Err(ParseError::at(
                at,
                "one path has incompatible rename sources",
            ));
        }
        Ok(())
    }
}

fn merge_conflict_kind(
    current: &mut WorkingTreeConflictKind,
    incoming: WorkingTreeConflictKind,
    at: usize,
) -> Result<(), ParseError> {
    if incoming == WorkingTreeConflictKind::None || *current == incoming {
        return Ok(());
    }
    if *current == WorkingTreeConflictKind::None {
        *current = incoming;
        return Ok(());
    }
    Err(ParseError::at(
        at,
        "one path has incompatible conflict kinds",
    ))
}

fn merge_side(
    current: &mut WorkingTreeSideStatus,
    incoming: WorkingTreeSideStatus,
    at: usize,
) -> Result<(), ParseError> {
    if incoming == WorkingTreeSideStatus::None || *current == incoming {
        return Ok(());
    }
    if *current == WorkingTreeSideStatus::None {
        *current = incoming;
        return Ok(());
    }
    Err(ParseError::at(
        at,
        "one path has incompatible side statuses",
    ))
}

fn side_status(code: u8) -> WorkingTreeSideStatus {
    match code {
        b'.' => WorkingTreeSideStatus::None,
        b'A' => WorkingTreeSideStatus::Added,
        b'M' => WorkingTreeSideStatus::Modified,
        b'D' => WorkingTreeSideStatus::Deleted,
        b'R' => WorkingTreeSideStatus::Renamed,
        b'C' => WorkingTreeSideStatus::Copied,
        b'T' => WorkingTreeSideStatus::TypeChanged,
        b'U' => WorkingTreeSideStatus::Unmerged,
        _ => unreachable!("validated XY status"),
    }
}

fn conflict_kind(status: [u8; 2], at: usize) -> Result<WorkingTreeConflictKind, ParseError> {
    match status {
        [b'D', b'D'] => Ok(WorkingTreeConflictKind::BothDeleted),
        [b'A', b'U'] => Ok(WorkingTreeConflictKind::AddedByUs),
        [b'U', b'D'] => Ok(WorkingTreeConflictKind::DeletedByThem),
        [b'U', b'A'] => Ok(WorkingTreeConflictKind::AddedByThem),
        [b'D', b'U'] => Ok(WorkingTreeConflictKind::DeletedByUs),
        [b'A', b'A'] => Ok(WorkingTreeConflictKind::BothAdded),
        [b'U', b'U'] => Ok(WorkingTreeConflictKind::BothModified),
        _ => Err(ParseError::at(
            at,
            "unmerged record has an invalid XY status",
        )),
    }
}

fn note_status(
    entries: &mut Option<HashMap<Vec<u8>, PendingStatusEntry>>,
    path: &[u8],
    entry: PendingStatusEntry,
    at: usize,
) -> Result<(), ParseError> {
    let Some(entries) = entries.as_mut() else {
        return Ok(());
    };
    if let Some(existing) = entries.get_mut(path) {
        existing.merge(entry, at)
    } else {
        entries.insert(path.to_vec(), entry);
        Ok(())
    }
}

impl PendingChange {
    fn new(
        category: ChangeCategory,
        staged: bool,
        unstaged: bool,
        untracked: bool,
        conflicted: bool,
    ) -> Self {
        Self {
            category,
            from: Vec::new(),
            staged,
            unstaged,
            untracked,
            conflicted,
        }
    }

    fn merge(&mut self, other: PendingChange) {
        let incompatible_rename = self.category == ChangeCategory::Renamed
            && other.category == ChangeCategory::Renamed
            && self.from != other.from;
        if self.category != other.category || incompatible_rename {
            // Two records for one target path describe a cross-side state, not either record
            // in isolation. The ordinary case is a staged deletion recreated as untracked.
            self.category = ChangeCategory::Modified;
            self.from.clear();
        }
        self.staged |= other.staged;
        self.unstaged |= other.unstaged;
        self.untracked |= other.untracked;
        self.conflicted |= other.conflicted;
    }
}

impl StatusFacts {
    fn count_file(&mut self, change: ChangeCategory) {
        self.changed_files += 1;
        match change {
            ChangeCategory::New => self.new_files += 1,
            ChangeCategory::Added => self.added_files += 1,
            ChangeCategory::Modified => self.modified_files += 1,
            ChangeCategory::Renamed => self.renamed_files += 1,
            ChangeCategory::Deleted => self.deleted_files += 1,
        }
    }
}

fn category_slot(change: ChangeCategory) -> usize {
    match change {
        ChangeCategory::New => 0,
        ChangeCategory::Added => 1,
        ChangeCategory::Modified => 2,
        ChangeCategory::Renamed => 3,
        ChangeCategory::Deleted => 4,
    }
}

/// Collapse the index and working-tree sides into one unique-file category. An ordinary add
/// or copy wins even when the destination was edited or removed again after staging;
/// otherwise a deletion wins over an earlier edit. A rename gets its own category, while type
/// changes fall through to modified; the caller treats every unmerged record as modified
/// regardless of its conflict code.
fn file_change(x: u8, y: u8) -> ChangeCategory {
    if matches!(x, b'A' | b'C') || matches!(y, b'A' | b'C') {
        ChangeCategory::Added
    } else if x == b'D' || y == b'D' {
        ChangeCategory::Deleted
    } else if x == b'R' || y == b'R' {
        ChangeCategory::Renamed
    } else {
        ChangeCategory::Modified
    }
}

fn note_file(files: &mut HashMap<Vec<u8>, PendingChange>, path: &[u8], change: PendingChange) {
    if let Some(existing) = files.get_mut(path) {
        existing.merge(change);
    } else {
        files.insert(path.to_vec(), change);
    }
}

fn fields<'a>(record: &'a [u8], count: usize, at: usize) -> Result<Vec<&'a [u8]>, ParseError> {
    let fields: Vec<_> = record.splitn(count, |byte| *byte == b' ').collect();
    if fields.len() != count || fields[..count - 1].iter().any(|field| field.is_empty()) {
        return Err(ParseError::at(at, "record has missing fixed fields"));
    }
    if fields[count - 1].is_empty() {
        return Err(ParseError::at(at, "record has an empty path"));
    }
    Ok(fields)
}

fn xy<'a>(
    record: &'a [u8],
    expected_kind: u8,
    count: usize,
    at: usize,
) -> Result<([u8; 2], &'a [u8], Vec<&'a [u8]>), ParseError> {
    let fields = fields(record, count, at)?;
    if fields[0] != [expected_kind] {
        return Err(ParseError::at(at, "record kind does not match its layout"));
    }
    let status = fields[1];
    if status.len() != 2 || status.iter().any(|byte| !b".MTADRCU".contains(byte)) || status == b".."
    {
        return Err(ParseError::at(at, "record has an invalid XY status"));
    }
    let path = fields[count - 1];
    Ok(([status[0], status[1]], path, fields))
}

fn parse_type_2(record: &[u8], at: usize) -> Result<([u8; 2], &[u8], u8), ParseError> {
    let (status, path, fields) = xy(record, b'2', 10, at)?;
    let score = fields[8];
    if score.len() < 2
        || !matches!(score[0], b'R' | b'C')
        || !score[1..].iter().all(u8::is_ascii_digit)
    {
        return Err(ParseError::at(
            at,
            "type-2 record has an invalid rename score",
        ));
    }
    Ok((status, path, score[0]))
}

fn header_text(value: &[u8]) -> String {
    String::from_utf8_lossy(value).into_owned()
}

fn parse_ab(rest: &[u8], at: usize) -> Result<(i64, i64), ParseError> {
    let mut ahead = None;
    let mut behind = None;
    for token in rest.split(|byte| *byte == b' ') {
        let (slot, value) = match token.first() {
            Some(b'+') => (&mut ahead, &token[1..]),
            Some(b'-') => (&mut behind, &token[1..]),
            _ => return Err(ParseError::at(at, "branch.ab has an invalid token")),
        };
        if slot.is_some() || value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
            return Err(ParseError::at(at, "branch.ab has an invalid count"));
        }
        let value = std::str::from_utf8(value)
            .ok()
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or_else(|| ParseError::at(at, "branch.ab count is out of range"))?;
        *slot = Some(value);
    }
    match (ahead, behind) {
        (Some(ahead), Some(behind)) => Ok((ahead, behind)),
        _ => Err(ParseError::at(at, "branch.ab is missing a count")),
    }
}

fn parse_header(record: &[u8], at: usize, facts: &mut StatusFacts) -> Result<(), ParseError> {
    if let Some(value) = record.strip_prefix(b"# branch.oid ") {
        if value.is_empty() {
            return Err(ParseError::at(at, "branch.oid has no value"));
        }
        if value == b"(initial)" {
            facts.initial = true;
        } else {
            facts.oid = header_text(value);
        }
    } else if record.starts_with(b"# branch.oid") {
        return Err(ParseError::at(at, "branch.oid has no value"));
    } else if let Some(value) = record.strip_prefix(b"# branch.head ") {
        if value.is_empty() {
            return Err(ParseError::at(at, "branch.head has no value"));
        }
        facts.head = header_text(value);
    } else if record.starts_with(b"# branch.head") {
        return Err(ParseError::at(at, "branch.head has no value"));
    } else if let Some(value) = record.strip_prefix(b"# branch.upstream ") {
        if value.is_empty() {
            return Err(ParseError::at(at, "branch.upstream has no value"));
        }
        facts.upstream = header_text(value);
    } else if record.starts_with(b"# branch.upstream") {
        return Err(ParseError::at(at, "branch.upstream has no value"));
    } else if let Some(value) = record.strip_prefix(b"# branch.ab ") {
        let (ahead, behind) = parse_ab(value, at)?;
        facts.ahead = ahead;
        facts.behind = behind;
    } else if record.starts_with(b"# branch.ab") {
        return Err(ParseError::at(at, "branch.ab has no value"));
    }
    // Unknown `#` headers are extensions (for example `# stash`) and are intentionally
    // ignored so a newer Git can add branch metadata without breaking the whole probe.
    Ok(())
}

/// Parse `git status --porcelain=v2 -z --branch --untracked-files=all` output.
///
/// Every record, including headers, is NUL-terminated under `-z`. A type-2 rename/copy has
/// one additional NUL-delimited source path which must be consumed before the next record.
pub(super) fn parse_status(input: &[u8]) -> Result<StatusFacts, ParseError> {
    parse_status_with_cap(input, Some(WORKING_TREE_CHANGE_CAP_PER_CATEGORY), false)
}

pub(super) fn parse_status_entries(
    input: &[u8],
) -> Result<Vec<WorkingTreeStatusEntry>, ParseError> {
    parse_status_with_cap(input, Some(0), true).map(|facts| facts.status_entries)
}

fn parse_status_with_cap(
    input: &[u8],
    cap_per_category: Option<usize>,
    include_status_entries: bool,
) -> Result<StatusFacts, ParseError> {
    let mut facts = StatusFacts::default();
    if input.is_empty() {
        return Ok(facts);
    }
    if input.last() != Some(&0) {
        let record = input.iter().filter(|byte| **byte == 0).count() + 1;
        return Err(ParseError::at(record, "output is missing its final NUL"));
    }

    let mut records = input[..input.len() - 1].split(|byte| *byte == 0);
    let mut files = HashMap::new();
    let mut status_entries = include_status_entries.then(HashMap::new);
    let mut seen_untracked = HashSet::new();
    let mut at = 0;

    while let Some(record) = records.next() {
        at += 1;
        let Some(kind) = record.first().copied() else {
            return Err(ParseError::at(at, "empty record"));
        };
        match kind {
            b'#' => parse_header(record, at, &mut facts)?,
            b'?' => {
                let Some(path) = record.strip_prefix(b"? ") else {
                    return Err(ParseError::at(
                        at,
                        "New-file status record has an invalid prefix",
                    ));
                };
                if path.is_empty() {
                    return Err(ParseError::at(
                        at,
                        "New-file status record has an empty path",
                    ));
                }
                if seen_untracked.insert(path.to_vec()) {
                    facts.untracked += 1;
                    facts.untracked_paths.push(path.to_vec());
                }
                note_status(
                    &mut status_entries,
                    path,
                    PendingStatusEntry {
                        worktree_status: WorkingTreeSideStatus::New,
                        ..PendingStatusEntry::default()
                    },
                    at,
                )?;
                note_file(
                    &mut files,
                    path,
                    PendingChange::new(ChangeCategory::New, false, false, true, false),
                );
            }
            b'!' => {
                let Some(path) = record.strip_prefix(b"! ") else {
                    return Err(ParseError::at(at, "ignored record has an invalid prefix"));
                };
                if path.is_empty() {
                    return Err(ParseError::at(at, "ignored record has an empty path"));
                }
            }
            b'1' => {
                let (status, path, _) = xy(record, b'1', 9, at)?;
                let staged = status[0] != b'.';
                let unstaged = status[1] != b'.';
                note_status(
                    &mut status_entries,
                    path,
                    PendingStatusEntry {
                        index_status: side_status(status[0]),
                        worktree_status: side_status(status[1]),
                        ..PendingStatusEntry::default()
                    },
                    at,
                )?;
                if staged {
                    facts.staged += 1;
                }
                if unstaged {
                    facts.unstaged += 1;
                }
                note_file(
                    &mut files,
                    path,
                    PendingChange::new(
                        file_change(status[0], status[1]),
                        staged,
                        unstaged,
                        false,
                        false,
                    ),
                );
            }
            b'2' => {
                let (status, path, kind) = parse_type_2(record, at)?;
                let source = records.next().ok_or_else(|| {
                    ParseError::at(at, "type-2 record is missing its source path")
                })?;
                if source.is_empty() {
                    return Err(ParseError::at(at, "type-2 record has an empty source path"));
                }
                let staged = status[0] != b'.';
                let unstaged = status[1] != b'.';
                note_status(
                    &mut status_entries,
                    path,
                    PendingStatusEntry {
                        from: source.to_vec(),
                        index_status: side_status(status[0]),
                        worktree_status: side_status(status[1]),
                        ..PendingStatusEntry::default()
                    },
                    at,
                )?;
                if staged {
                    facts.staged += 1;
                }
                if unstaged {
                    facts.unstaged += 1;
                }
                // The type-2 score is the authoritative identity. In particular `RD` is a
                // staged rename whose destination was then deleted, not an ordinary delete.
                let category = if kind == b'R' {
                    ChangeCategory::Renamed
                } else {
                    ChangeCategory::Added
                };
                let mut change = PendingChange::new(category, staged, unstaged, false, false);
                if category == ChangeCategory::Renamed {
                    change.from = source.to_vec();
                }
                note_file(&mut files, path, change);
            }
            b'u' => {
                let (status, path, _) = xy(record, b'u', 11, at)?;
                let conflict_kind = conflict_kind(status, at)?;
                facts.staged += 1;
                facts.unstaged += 1;
                facts.conflicts.push(path.to_vec());
                note_status(
                    &mut status_entries,
                    path,
                    PendingStatusEntry {
                        index_status: WorkingTreeSideStatus::Unmerged,
                        worktree_status: WorkingTreeSideStatus::Unmerged,
                        conflict_kind,
                        ..PendingStatusEntry::default()
                    },
                    at,
                )?;
                note_file(
                    &mut files,
                    path,
                    PendingChange::new(ChangeCategory::Modified, true, true, false, true),
                );
            }
            _ => return Err(ParseError::at(at, "unknown record kind")),
        }
    }

    let mut files: Vec<_> = files.into_iter().collect();
    files.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    let mut listed = [0usize; 5];
    for (file, change) in files {
        facts.count_file(change.category);
        let slot = category_slot(change.category);
        if cap_per_category.is_some_and(|cap| listed[slot] == cap) {
            continue;
        }
        listed[slot] += 1;
        facts.working_tree_changes.push(WorkingTreeChange {
            category: change.category,
            file: String::from_utf8_lossy(&file).into_owned(),
            from: String::from_utf8_lossy(&change.from).into_owned(),
            staged: change.staged,
            unstaged: change.unstaged,
            untracked: change.untracked,
            conflicted: change.conflicted,
        });
    }
    if let Some(entries) = status_entries {
        let mut entries: Vec<_> = entries.into_iter().collect();
        entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        facts.status_entries = entries
            .into_iter()
            .map(|(file, entry)| WorkingTreeStatusEntry {
                file: String::from_utf8_lossy(&file).into_owned(),
                from: String::from_utf8_lossy(&entry.from).into_owned(),
                index_status: entry.index_status,
                worktree_status: entry.worktree_status,
                conflict_kind: entry.conflict_kind,
            })
            .collect();
    }
    debug_assert_eq!(
        facts.changed_files,
        facts.new_files
            + facts.added_files
            + facts.modified_files
            + facts.renamed_files
            + facts.deleted_files
    );
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::{parse_ab, parse_status, parse_status_entries, ParseError};
    use crate::domain::repository::{
        WorkingTreeChange, WorkingTreeChangeCategory as Category,
        WorkingTreeConflictKind as ConflictKind, WorkingTreeSideStatus, WorkingTreeStatusEntry,
    };

    fn change(
        category: Category,
        file: &str,
        from: &str,
        staged: bool,
        unstaged: bool,
        untracked: bool,
        conflicted: bool,
    ) -> WorkingTreeChange {
        WorkingTreeChange {
            category,
            file: file.into(),
            from: from.into(),
            staged,
            unstaged,
            untracked,
            conflicted,
        }
    }

    fn parse(input: &[u8]) -> super::StatusFacts {
        parse_status(input).unwrap()
    }

    /// A `1`-type entry. The metadata is the real shape Git writes; only XY varies here.
    fn entry(xy: &str) -> Vec<u8> {
        format!("1 {xy} N... 100644 100644 100644 aaaaaaa bbbbbbb file.txt\0").into_bytes()
    }

    fn assert_partition(facts: &super::StatusFacts) {
        assert_eq!(
            facts.changed_files,
            facts.new_files
                + facts.added_files
                + facts.modified_files
                + facts.renamed_files
                + facts.deleted_files
        );
    }

    #[test]
    fn branch_counts_are_sign_keyed_and_malformed_values_fail_closed() {
        for (input, expected) in [(b"+3 -1".as_slice(), (3, 1)), (b"-1 +3", (3, 1))] {
            assert_eq!(parse_ab(input, 4).unwrap(), expected, "{input:?}");
        }
        for input in [
            b"+x -1".as_slice(),
            b"+3".as_slice(),
            b"+3 -1 extra".as_slice(),
            b"+3 +4 -1".as_slice(),
            b"".as_slice(),
        ] {
            assert!(parse_ab(input, 4).is_err(), "{input:?}");
        }
    }

    #[test]
    fn a_file_modified_on_both_sides_counts_once_on_each() {
        let f = parse(&entry("MM"));
        assert_eq!(
            (
                f.staged,
                f.unstaged,
                f.changed_files,
                f.added_files,
                f.modified_files,
                f.deleted_files,
            ),
            (1, 1, 1, 0, 1, 0)
        );
        assert_eq!(
            f.working_tree_changes,
            [change(
                Category::Modified,
                "file.txt",
                "",
                true,
                true,
                false,
                false,
            )]
        );
        assert_partition(&f);
    }

    #[test]
    fn added_modified_and_deleted_partition_ordinary_entries() {
        for (status, expected) in [
            ("A.", (1, 1, 0, 0)),
            ("AM", (1, 1, 0, 0)),
            (".M", (1, 0, 1, 0)),
            ("M.", (1, 0, 1, 0)),
            ("MD", (1, 0, 0, 1)),
            (".D", (1, 0, 0, 1)),
        ] {
            let f = parse(&entry(status));
            assert_eq!(
                (
                    f.changed_files,
                    f.added_files,
                    f.modified_files,
                    f.deleted_files,
                ),
                expected,
                "{status} must occupy exactly one unique-file category"
            );
            assert_partition(&f);
        }
    }

    #[test]
    fn an_unmerged_entry_counts_like_an_ordinary_change() {
        for (status, conflict_kind) in [
            ("DD", ConflictKind::BothDeleted),
            ("AU", ConflictKind::AddedByUs),
            ("UD", ConflictKind::DeletedByThem),
            ("UA", ConflictKind::AddedByThem),
            ("DU", ConflictKind::DeletedByUs),
            ("AA", ConflictKind::BothAdded),
            ("UU", ConflictKind::BothModified),
        ] {
            let input =
                format!("u {status} N... 100644 100644 100644 100644 aaa bbb ccc file.txt\0");
            let f = parse(input.as_bytes());
            assert_eq!(
                (
                    f.staged,
                    f.unstaged,
                    f.changed_files,
                    f.added_files,
                    f.modified_files,
                    f.deleted_files,
                ),
                (1, 1, 1, 0, 1, 0)
            );
            assert_eq!(
                f.working_tree_changes,
                [change(
                    Category::Modified,
                    "file.txt",
                    "",
                    true,
                    true,
                    false,
                    true,
                )]
            );
            assert_eq!(
                parse_status_entries(input.as_bytes()).unwrap(),
                [WorkingTreeStatusEntry {
                    file: "file.txt".into(),
                    from: String::new(),
                    index_status: WorkingTreeSideStatus::Unmerged,
                    worktree_status: WorkingTreeSideStatus::Unmerged,
                    conflict_kind,
                }],
                "{status} must retain its exact conflict identity"
            );
            assert_partition(&f);
        }
    }

    #[test]
    fn a_type_2_record_consumes_its_source_path_without_counting_it() {
        let input = b"2 R. N... 100644 100644 100644 aaa bbb R100 new\tname\n.txt\0? old\tname\n.txt\0? genuinely-untracked.txt\0";
        let f = parse(input);
        assert_eq!(
            (
                f.staged,
                f.unstaged,
                f.untracked,
                f.changed_files,
                f.new_files,
                f.added_files,
                f.modified_files,
                f.renamed_files,
                f.deleted_files,
            ),
            (1, 0, 1, 2, 1, 0, 0, 1, 0),
            "the source path begins like an untracked record but belongs to the rename"
        );
        assert_eq!(f.untracked_paths, [b"genuinely-untracked.txt".to_vec()]);
        assert_eq!(
            parse_status_entries(input).unwrap(),
            [
                WorkingTreeStatusEntry {
                    file: "genuinely-untracked.txt".into(),
                    from: String::new(),
                    index_status: WorkingTreeSideStatus::None,
                    worktree_status: WorkingTreeSideStatus::New,
                    conflict_kind: ConflictKind::None,
                },
                WorkingTreeStatusEntry {
                    file: "new\tname\n.txt".into(),
                    from: "? old\tname\n.txt".into(),
                    index_status: WorkingTreeSideStatus::Renamed,
                    worktree_status: WorkingTreeSideStatus::None,
                    conflict_kind: ConflictKind::None,
                },
            ]
        );
        assert_eq!(
            f.working_tree_changes,
            [
                change(
                    Category::New,
                    "genuinely-untracked.txt",
                    "",
                    false,
                    false,
                    true,
                    false,
                ),
                change(
                    Category::Renamed,
                    "new\tname\n.txt",
                    "? old\tname\n.txt",
                    true,
                    false,
                    false,
                    false,
                ),
            ],
            "entries are sorted by target path and a rename source is metadata, not a row"
        );
        assert_partition(&f);
    }

    #[test]
    fn an_edited_rename_stays_in_the_rename_category() {
        let f = parse(b"2 RM N... 100644 100644 100644 aaa bbb R80 new.txt\0old.txt\0");
        assert_eq!(
            (
                f.staged,
                f.unstaged,
                f.changed_files,
                f.added_files,
                f.modified_files,
                f.renamed_files,
                f.deleted_files,
            ),
            (1, 1, 1, 0, 0, 1, 0),
            "editing a rename's destination changes its line churn, not its file category"
        );
        assert_eq!(
            f.working_tree_changes,
            [change(
                Category::Renamed,
                "new.txt",
                "old.txt",
                true,
                true,
                false,
                false,
            )]
        );
        assert_partition(&f);
    }

    #[test]
    fn a_rename_deleted_again_still_retains_its_type_2_identity() {
        let f = parse(b"2 RD N... 100644 100644 000000 aaa bbb R100 new.txt\0old.txt\0");
        assert_eq!(
            (
                f.staged,
                f.unstaged,
                f.changed_files,
                f.added_files,
                f.modified_files,
                f.renamed_files,
                f.deleted_files,
            ),
            (1, 1, 1, 0, 0, 1, 0)
        );
        assert_eq!(
            f.working_tree_changes,
            [change(
                Category::Renamed,
                "new.txt",
                "old.txt",
                true,
                true,
                false,
                false,
            )]
        );
        assert_partition(&f);
    }

    #[test]
    fn a_copy_is_an_added_destination() {
        let f = parse(b"2 C. N... 100644 100644 100644 aaa bbb C100 copy.txt\0source.txt\0");
        assert_eq!(
            (
                f.changed_files,
                f.added_files,
                f.modified_files,
                f.deleted_files,
            ),
            (1, 1, 0, 0)
        );
        assert_eq!(
            f.working_tree_changes,
            [change(
                Category::Added,
                "copy.txt",
                "",
                true,
                false,
                false,
                false,
            )],
            "a copy destination is added and deliberately does not expose its source"
        );
        assert_partition(&f);
    }

    #[test]
    fn paths_preserve_tabs_newlines_and_non_utf8_bytes() {
        let input = b"? tab\tand\nnewline\xff.txt\0? ordinary.txt\0";
        let f = parse(input);
        assert_eq!(f.untracked, 2);
        assert_eq!(
            f.untracked_paths,
            [
                b"tab\tand\nnewline\xff.txt".to_vec(),
                b"ordinary.txt".to_vec()
            ]
        );
        assert_eq!((f.changed_files, f.new_files, f.added_files), (2, 2, 0));
        assert_partition(&f);
    }

    #[test]
    fn duplicate_paths_still_obey_unique_file_semantics() {
        let input = b"1 D. N... 100644 000000 000000 aaa 000 same.txt\0? same.txt\0? same.txt\0";
        let f = parse(input);
        assert_eq!(f.untracked, 1);
        assert_eq!(f.untracked_paths, [b"same.txt".to_vec()]);
        assert_eq!(
            (
                f.changed_files,
                f.added_files,
                f.modified_files,
                f.deleted_files,
            ),
            (1, 0, 1, 0)
        );
        assert_eq!(
            f.working_tree_changes,
            [change(
                Category::Modified,
                "same.txt",
                "",
                true,
                false,
                true,
                false,
            )],
            "the staged delete and same-path untracked file merge into one modified target"
        );
        assert_partition(&f);
    }

    #[test]
    fn detail_status_keeps_both_sides_of_a_deleted_then_recreated_path() {
        let entries =
            parse_status_entries(b"1 D. N... 100644 000000 000000 aaa 000 same.txt\0? same.txt\0")
                .unwrap();

        assert_eq!(
            entries,
            [WorkingTreeStatusEntry {
                file: "same.txt".into(),
                from: String::new(),
                index_status: WorkingTreeSideStatus::Deleted,
                worktree_status: WorkingTreeSideStatus::New,
                conflict_kind: ConflictKind::None,
            }]
        );
    }

    #[test]
    fn ignored_records_do_not_inflate_counts() {
        let f = parse(b"! target/\0! node_modules/\0");
        assert_eq!(
            (f.staged, f.unstaged, f.untracked, f.changed_files),
            (0, 0, 0, 0)
        );
        assert!(f.untracked_paths.is_empty());
        assert_partition(&f);
    }

    #[test]
    fn truncated_or_malformed_records_fail_without_partial_facts() {
        let cases: &[(&[u8], &str)] = &[
            (b"? complete.txt\0? truncated.txt", "final NUL"),
            (
                b"2 R. N... 100644 100644 100644 aaa bbb R100 new.txt\0",
                "missing its source",
            ),
            (
                b"2 R. N... 100644 100644 100644 aaa bbb R100 new.txt\0\0",
                "empty source",
            ),
            (b"1 M. N... 100644\0", "missing fixed fields"),
            (
                b"1 X. N... 100644 100644 100644 aaa bbb file.txt\0",
                "invalid XY",
            ),
            (b"? \0", "empty path"),
            (b"\0", "empty record"),
            (b"future record\0", "unknown record"),
        ];
        for (input, reason) in cases {
            let error = parse_status(input).unwrap_err();
            assert!(error.reason.contains(reason), "{input:?}: {error}");
        }
    }

    #[test]
    fn branch_headers_preserve_initial_state_and_names_with_spaces() {
        assert!(parse(b"# branch.oid (initial)\0").initial);
        assert!(!parse(b"# branch.oid 1234abcd\0").initial);
        assert_eq!(parse(b"# branch.head my branch\0").head, "my branch");
    }

    #[test]
    fn a_whole_porcelain_block_reads_as_one_set_of_facts() {
        let input = b"# branch.oid 1234abcd\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\01 .M N... 100644 100644 100644 aaa bbb a.txt\01 M. N... 100644 100644 100644 aaa bbb b.txt\0? new.txt\0! ignored.txt\0";
        let f = parse(input);
        assert_eq!(f.oid, "1234abcd");
        assert_eq!(f.head, "main");
        assert_eq!(f.upstream, "origin/main");
        assert_eq!((f.ahead, f.behind), (2, 3));
        assert_eq!(
            (
                f.staged,
                f.unstaged,
                f.untracked,
                f.changed_files,
                f.new_files,
                f.added_files,
                f.modified_files,
                f.deleted_files,
            ),
            (1, 1, 1, 3, 1, 0, 2, 0)
        );
        assert_eq!(f.untracked_paths, [b"new.txt".to_vec()]);
        assert!(!f.initial);
        assert_partition(&f);
    }

    #[test]
    fn parse_error_identifies_the_logical_record() {
        let error = parse_status(b"# branch.head main\0? ok.txt\0? \0").unwrap_err();
        assert_eq!(
            error,
            ParseError {
                record: 3,
                reason: "New-file status record has an empty path",
            }
        );
    }
}
