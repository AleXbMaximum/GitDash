//! Time formatting.
//!
//! Everything is emitted in UTC and labelled UTC. Getting the local zone would mean
//! touching libc's localtime_r and struct tm, and pulling in C FFI for one line of
//! timestamp is not worth it; besides, the report is written for agents, and an
//! unambiguous absolute time plus a "how long ago" beats local time.

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// unix timestamp → "2026-07-27 14:03 UTC"
///
/// The civil-calendar conversion is Howard Hinnant's civil_from_days: treat March as
/// the start of the year and the leap day lands at the end, so the four-hundred-year
/// cycle needs no branching at all.
pub fn format(ts: i64) -> String {
    if ts <= 0 {
        return "—".into();
    }
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        y,
        m,
        d,
        secs / 3600,
        (secs % 3600) / 60
    )
}

/// "6d ago" — shows at a glance which repos have not been touched in a long time
pub fn relative_age(ts: i64) -> String {
    if ts <= 0 {
        return "—".into();
    }
    let diff = now() - ts;
    match diff {
        d if d < 60 => "just now".into(),
        d if d < 3600 => format!("{}m ago", d / 60),
        d if d < 86_400 => format!("{}h ago", d / 3600),
        d if d < 86_400 * 30 => format!("{}d ago", d / 86_400),
        d if d < 86_400 * 365 => format!("{}mo ago", d / (86_400 * 30)),
        d => format!("{}y ago", d / (86_400 * 365)),
    }
}
