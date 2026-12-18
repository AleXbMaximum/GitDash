//! The operating system's clocks.

use chrono::{DateTime, Datelike, Local, Timelike};
use gitdash_client::ports::clock::Clock;
use gitdash_rules::time::LocalTime;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct SystemClock {
    start: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    fn wall_millis(&self) -> i64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(since) => since.as_millis() as i64,
            // A clock set before 1970.
            Err(before) => -(before.duration().as_millis() as i64),
        }
    }

    fn local_time(&self, unix: i64) -> LocalTime {
        // A commit can carry any number as its date. One too far away to have a calendar date
        // reads as the start of 1970.
        let moment = DateTime::from_timestamp(unix, 0).unwrap_or_default();
        let moment = moment.with_timezone(&Local);
        LocalTime {
            year: moment.year(),
            month: moment.month() as u8,
            day: moment.day() as u8,
            hour: moment.hour() as u8,
            minute: moment.minute() as u8,
        }
    }
}
