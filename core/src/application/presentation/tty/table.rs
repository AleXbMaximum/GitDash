//! Layout of the listing table.
//!
//! Alignment uses display width rather than character count: wide (CJK) paths count as two
//! cells each, or columns mixing wide and narrow text would drift.

use super::super::layout::{self, BRANCH_W, SYNC_W};
use crate::domain::push_access::PushAccess;
use crate::domain::repository::Repo;

pub fn header() -> String {
    let w = layout::widths();
    format!(
        "{:>4}  {}  {}  {} {}  {}",
        "#",
        layout::pad("REPOSITORY", w.repo),
        layout::pad("BRANCH", BRANCH_W),
        "*",
        layout::pad("SYNC", SYNC_W),
        "REMOTE"
    )
}

/// One repository row. `n` is the number; pass "-" for skipped repositories.
pub fn row(n: &str, r: &Repo) -> String {
    let branch = if r.branch.is_empty() {
        "-"
    } else {
        r.branch.as_str()
    };
    let remote = if r.can_update() {
        let base = if r.remote.is_empty() { "-" } else { &r.remote };
        // The SYNC column says "+1" for a read-only clone exactly as it does for your own,
        // and on its own that reads as one commit waiting to go out. It is not going out.
        if r.push_access == PushAccess::Readonly {
            format!("{base}  (read-only)")
        } else {
            base.to_string()
        }
    } else {
        format!(
            "{}  ({}, skipped)",
            if r.remote.is_empty() { "-" } else { &r.remote },
            r.skip
        )
    };
    let w = layout::widths();
    format!(
        "{:>4}  {}  {}  {} {}  {}",
        n,
        layout::pad(&r.rel, w.repo),
        layout::pad(branch, BRANCH_W),
        if r.dirty() { "*" } else { " " },
        layout::pad(&sync_col(r), SYNC_W),
        // Truncated, not wrapped: a row that runs onto a second line costs more than the
        // head of a remote does. trim_end because this is the last column and padding it
        // would only leave trailing whitespace.
        layout::pad(&remote, w.remote).trim_end()
    )
}

/// "+2 -1" — how many are waiting to be pushed, how many to be pulled
fn sync_col(r: &Repo) -> String {
    match (r.ahead, r.behind) {
        (0, 0) => String::new(),
        (a, 0) => format!("+{a}"),
        (0, b) => format!("-{b}"),
        (a, b) => format!("+{a} -{b}"),
    }
}
