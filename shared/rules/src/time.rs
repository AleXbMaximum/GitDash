//! Saying when something happened, in English whatever the system language is.

/// A moment on the user's own clock. Only the operating system knows their time zone, so the
/// caller asks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    /// 1 is January.
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// The time, and how to read a moment on the user's clock.
pub struct Now<'a> {
    pub millis: i64,
    /// From seconds since 1970.
    pub local: &'a dyn Fn(i64) -> LocalTime,
}

struct Unit {
    seconds: i64,
    narrow: &'static str,
    /// What one of these ago, and one from now, are called.
    last: &'static str,
    next: &'static str,
}

const DAY: i64 = 86_400;
const UNITS: [Unit; 6] = [
    unit(365 * DAY, "y", "last yr.", "next yr."),
    unit(30 * DAY, "mo", "last mo.", "next mo."),
    unit(7 * DAY, "w", "last wk.", "next wk."),
    unit(DAY, "d", "yesterday", "tomorrow"),
    unit(3_600, "h", "1h ago", "in 1h"),
    unit(60, "m", "1m ago", "in 1m"),
];

const fn unit(seconds: i64, narrow: &'static str, last: &'static str, next: &'static str) -> Unit {
    Unit {
        seconds,
        narrow,
        last,
        next,
    }
}

/// `3d ago`, `yesterday`, `in 5m`. Zero means there is no such moment.
pub fn relative(unix: i64, now_millis: i64) -> String {
    if unix <= 0 {
        return "—".to_string();
    }
    let seconds = seconds_from_now(unix, now_millis);
    match largest_unit(seconds) {
        Some((unit, -1)) => unit.last.to_string(),
        Some((unit, 1)) => unit.next.to_string(),
        Some((unit, count)) => beside_now(count, unit.narrow),
        None if seconds == 0 => "now".to_string(),
        None => beside_now(seconds, "s"),
    }
}

/// The same age in the same unit, without the words, for a place a few characters wide.
pub fn compact_age(unix: i64, now_millis: i64) -> String {
    if unix <= 0 {
        return "—".to_string();
    }
    match largest_unit(seconds_from_now(unix, now_millis)) {
        Some((unit, count)) => format!("{}{}", count.abs(), unit.narrow),
        None => "now".to_string(),
    }
}

/// `Jan 15, 2026, 6:00 AM`.
pub fn absolute(at: LocalTime) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS[usize::from(at.month.clamp(1, 12)) - 1];
    let hour = match at.hour % 12 {
        0 => 12,
        hour => hour,
    };
    let half = if at.hour < 12 { "AM" } else { "PM" };
    format!(
        "{month} {}, {}, {hour}:{:02} {half}",
        at.day, at.year, at.minute
    )
}

fn beside_now(count: i64, unit: &str) -> String {
    if count < 0 {
        format!("{}{unit} ago", -count)
    } else {
        format!("in {count}{unit}")
    }
}

fn largest_unit(seconds: i64) -> Option<(&'static Unit, i64)> {
    UNITS
        .iter()
        .find(|unit| seconds.abs() >= unit.seconds)
        .map(|unit| (unit, round_divide(seconds, unit.seconds)))
}

fn seconds_from_now(unix: i64, now_millis: i64) -> i64 {
    round_divide(unix * 1_000 - now_millis, 1_000)
}

/// To the nearest whole number, and a half upwards, so 90 seconds ago is `1m ago`.
fn round_divide(value: i64, by: i64) -> i64 {
    (2 * value + by).div_euclid(2 * by)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_of_a_second_rounds_to_the_nearest_one() {
        const NOW: i64 = 1_768_478_400;
        for (now_millis, expected) in [
            (NOW * 1_000 + 400, "now"),
            (NOW * 1_000 + 500, "now"),
            (NOW * 1_000 + 501, "1s ago"),
            (NOW * 1_000 - 500, "in 1s"),
        ] {
            assert_eq!(relative(NOW, now_millis), expected, "{now_millis}");
        }
    }
}
