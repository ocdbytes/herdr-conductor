//! Points in time.

use std::time::{SystemTime, UNIX_EPOCH};

/// A point in time, in milliseconds since the Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    /// Creates a timestamp from milliseconds since the Unix epoch.
    pub const fn from_unix_millis(millis: i64) -> Self {
        Self(millis)
    }

    /// Returns the milliseconds since the Unix epoch.
    pub const fn as_unix_millis(self) -> i64 {
        self.0
    }
}

impl From<SystemTime> for Timestamp {
    /// Converts a time of the system clock. A time before the Unix epoch
    /// becomes the epoch.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::{Duration, UNIX_EPOCH};
    ///
    /// use conductor_core::time::Timestamp;
    ///
    /// let later = UNIX_EPOCH + Duration::from_millis(1500);
    /// assert_eq!(Timestamp::from(later).as_unix_millis(), 1500);
    ///
    /// let earlier = UNIX_EPOCH - Duration::from_secs(1);
    /// assert_eq!(Timestamp::from(earlier).as_unix_millis(), 0);
    /// ```
    fn from(time: SystemTime) -> Self {
        let millis = time.duration_since(UNIX_EPOCH).map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        });
        Self(millis)
    }
}
