//! Time, as the store needs it.

use gitdash_rules::time::LocalTime;
use std::time::Duration;

pub trait Clock: Send + Sync {
    /// Time since an arbitrary fixed start. Never goes backwards, so deadlines use it.
    fn elapsed(&self) -> Duration;

    /// Milliseconds since the Unix epoch, for times a person reads. The user can change it.
    fn wall_millis(&self) -> i64;

    /// How a moment, in seconds since the Unix epoch, reads on the user's clock.
    fn local_time(&self, unix: i64) -> LocalTime;
}
