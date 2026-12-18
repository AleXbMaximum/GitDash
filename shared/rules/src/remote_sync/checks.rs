//! Asking the remotes in the background what is new.
//!
//! A check downloads nothing and writes nothing. What it finds is fetched only once somebody is
//! looking.

use serde::Serialize;
use specta::Type;

pub const DEFAULT_INTERVAL: u32 = 900;

const INTERVALS: [(u32, &str); 7] = [
    (0, "Off"),
    (60, "Every minute"),
    (300, "Every 5 minutes"),
    (900, "Every 15 minutes"),
    (1_800, "Every 30 minutes"),
    (3_600, "Every hour"),
    (14_400, "Every 4 hours"),
];

/// Never sooner after starting than this, so that opening GitDash is not also a round of checks.
const FIRST_AFTER: u32 = 30;

/// The settings menu's part about checks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CheckSettings {
    pub on: bool,
    /// What the checks do, for hover text.
    pub help: String,
    pub interval_label: String,
    pub intervals: Vec<IntervalChoice>,
    pub pulls: bool,
    pub find_label: String,
    pub finds: Vec<FindChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct IntervalChoice {
    pub seconds: u32,
    pub title: String,
    pub chosen: bool,
}

/// What to do with something new. The moment is part of the label, because it is the surprising
/// part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FindChoice {
    pub pull: bool,
    pub title: String,
    pub chosen: bool,
}

impl CheckSettings {
    pub fn of(interval: u32, pulls: bool) -> Self {
        let on = interval != 0;
        let title = INTERVALS.iter().find(|(seconds, _)| *seconds == interval);
        // A file written by hand can hold any number.
        let title = title.map_or_else(
            || format!("Every {interval} seconds"),
            |(_, title)| title.to_string(),
        );
        let help = if on {
            format!("{title}: ask each remote what's new — no download, and nothing written.")
        } else {
            "Background checks are off; GitDash only talks to your remotes when you ask it to."
                .to_string()
        };
        let intervals = INTERVALS.iter().map(|(seconds, title)| IntervalChoice {
            seconds: *seconds,
            title: title.to_string(),
            chosen: *seconds == interval,
        });
        let finds = [
            (false, "Fetch it, the moment you look"),
            (true, "Fetch and pull it, the moment you look"),
        ];
        let finds = finds.iter().map(|(pull, title)| FindChoice {
            pull: *pull,
            title: title.to_string(),
            chosen: *pull == pulls,
        });
        let verb = if pulls { "pull" } else { "fetch" };
        Self {
            on,
            help,
            interval_label: format!("Check remotes — {title}"),
            intervals: intervals.collect(),
            pulls,
            find_label: format!("When there's something new — {verb}"),
            finds: finds.collect(),
        }
    }
}

/// How many seconds to wait before the first check. Times are in seconds since 1970, and 0 is never.
pub fn first_check_in(interval: u32, last_check: i64, now: i64) -> u32 {
    let due = if last_check > 0 {
        let left = i64::from(interval) - (now - last_check);
        // A clock that was set back must not put the next check off for longer than one interval.
        u32::try_from(left.clamp(0, interval.into())).unwrap_or(interval)
    } else {
        0
    };
    due.max(FIRST_AFTER)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub title: String,
    pub body: String,
}

/// What to tell the user about repositories that have just turned out to have something new.
pub fn announcement(names: &[&str]) -> Option<Announcement> {
    const NAMED: usize = 4;
    let title = match names.len() {
        0 => return None,
        1 => "1 repository has new commits".to_string(),
        count => format!("{count} repositories have new commits"),
    };
    let shown = names[..names.len().min(NAMED)].join(", ");
    let body = match names.len().saturating_sub(NAMED) {
        0 => shown,
        more => format!("{shown}, and {more} more"),
    };
    Some(Announcement { title, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_check_waits_for_what_is_left_of_the_interval() {
        let now = 1_000_000;
        for (what, interval, last, expected) in [
            ("never checked", 900, 0, 30),
            ("just checked", 900, now, 900),
            ("checked ten minutes ago", 900, now - 600, 300),
            ("overdue", 900, now - 5_000, 30),
            ("nearly due", 900, now - 890, 30),
            ("the clock was set back", 900, now + 5_000, 900),
            ("a short interval", 60, now - 10, 50),
        ] {
            assert_eq!(first_check_in(interval, last, now), expected, "{what}");
        }
    }

    #[test]
    fn an_announcement_names_four_repositories() {
        let said = |names: &[&str]| announcement(names).map(|said| (said.title, said.body));
        let expected = |title: &str, body: &str| Some((title.to_string(), body.to_string()));
        assert_eq!(said(&[]), None);
        assert_eq!(said(&["a"]), expected("1 repository has new commits", "a"));
        assert_eq!(
            said(&["a", "b", "c", "d"]),
            expected("4 repositories have new commits", "a, b, c, d")
        );
        assert_eq!(
            said(&["a", "b", "c", "d", "e", "f"]),
            expected("6 repositories have new commits", "a, b, c, d, and 2 more")
        );
    }
}
