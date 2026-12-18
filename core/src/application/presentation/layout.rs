//! The listing table's geometry: how many columns each field gets, and how text is fitted.
//!
//! Separate from `console`, which owns glyphs and colour, and from `support::term`, which only
//! reports the terminal's width. This is the GitDash decision about what to do with it.

use crate::support::term;
use crate::support::text::{char_width, display_width};

/// The BRANCH column.
pub const BRANCH_W: usize = 11;
/// The SYNC column.
pub const SYNC_W: usize = 8;

/// Everything to the left of REMOTE costs this many columns on top of the repository name:
/// the number and its gap (4 + 2), BRANCH and its gap (2 + BRANCH_W), the dirty marker and
/// its gaps (2 + 1 + 1), SYNC (SYNC_W) and the two spaces before REMOTE.
///
/// Written as the sum rather than as `33` so it cannot fall out of step with the two column
/// widths it is derived from.
const FIXED_W: usize = 4 + 2 + 2 + BRANCH_W + 2 + 1 + 1 + SYNC_W + 2;
/// Below this a remote is not worth printing at all, so the repository name yields first
const REMOTE_MIN: usize = 14;

pub struct Widths {
    pub repo: usize,
    pub remote: usize,
}

/// Resolved once per process: the ioctl is cheap but a listing calls this per row, and the
/// window cannot usefully change width halfway through printing one table anyway.
pub fn widths() -> &'static Widths {
    static WIDTHS: std::sync::OnceLock<Widths> = std::sync::OnceLock::new();
    WIDTHS.get_or_init(|| {
        let cols = term::columns();
        // The repository name keeps its old 40 when there is room, and never shrinks past
        // the point where the tail of a path stops being recognisable.
        let repo = cols.saturating_sub(FIXED_W + REMOTE_MIN).clamp(18, 40);
        Widths {
            repo,
            remote: cols.saturating_sub(FIXED_W + repo).max(REMOTE_MIN),
        }
    })
}

/// Left-align and pad with spaces by display width. Anything too wide is truncated from the
/// **left** with an ellipsis, because the tail of a path (the repository name) needs to be
/// seen more than its head (the categorising directories).
pub fn pad(s: &str, width: usize) -> String {
    let w = display_width(s);
    if w <= width {
        return format!("{s}{}", " ".repeat(width - w));
    }
    let mut kept = String::new();
    let mut acc = 0;
    for c in s.chars().rev() {
        let cw = char_width(c);
        if acc + cw > width.saturating_sub(1) {
            break;
        }
        acc += cw;
        kept.insert(0, c);
    }
    format!("…{kept}{}", " ".repeat(width.saturating_sub(acc + 1)))
}
