//! How long a claim lasts.
//!
//! A claim ends when the turn of its author ends, or when the pane of its
//! author is gone. A [`ClaimTime`] ends it if neither happens.

use std::fmt;
use std::str::FromStr;

use crate::time::Timestamp;

/// The time after which a claim is not live any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClaimTime {
    minutes: u32,
}

impl ClaimTime {
    /// The shortest time.
    pub const MIN: Self = Self { minutes: 10 };

    /// The longest time.
    pub const MAX: Self = Self { minutes: 12 * 60 };

    /// The time of a claim that names none.
    pub const DEFAULT: Self = Self { minutes: 4 * 60 };

    /// Creates a time of `minutes` minutes.
    ///
    /// # Errors
    ///
    /// Returns a [`ClaimTimeError`] if the time is shorter than
    /// [`ClaimTime::MIN`] or longer than [`ClaimTime::MAX`].
    pub fn from_minutes(minutes: u32) -> Result<Self, ClaimTimeError> {
        let time = Self { minutes };
        if time < Self::MIN {
            Err(ClaimTimeError::TooShort)
        } else if time > Self::MAX {
            Err(ClaimTimeError::TooLong)
        } else {
            Ok(time)
        }
    }

    /// Returns the time from which a claim that was written at `written` is
    /// not live any more.
    pub fn end(self, written: Timestamp) -> Timestamp {
        let millis = i64::from(self.minutes) * 60_000;
        Timestamp::from_unix_millis(written.as_unix_millis().saturating_add(millis))
    }
}

/// Reads a number of minutes, such as `45m`, or of hours, such as `2h`.
impl FromStr for ClaimTime {
    type Err = ClaimTimeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let (number, minutes_each) = if let Some(number) = text.strip_suffix('m') {
            (number, 1)
        } else if let Some(number) = text.strip_suffix('h') {
            (number, 60)
        } else {
            return Err(ClaimTimeError::Syntax);
        };
        // `u32::from_str` would also take a sign.
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ClaimTimeError::Syntax);
        }
        // Only digits, so a number that does not fit is too large.
        let minutes = number
            .parse::<u32>()
            .ok()
            .and_then(|number| number.checked_mul(minutes_each))
            .ok_or(ClaimTimeError::TooLong)?;
        Self::from_minutes(minutes)
    }
}

/// Writes the time in words, such as `45 minutes` or `2 hours`.
impl fmt::Display for ClaimTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (number, unit) = if self.minutes.is_multiple_of(60) {
            (self.minutes / 60, "hour")
        } else {
            (self.minutes, "minute")
        };
        let plural = if number == 1 { "" } else { "s" };
        write!(f, "{number} {unit}{plural}")
    }
}

/// The reason a text was rejected as a [`ClaimTime`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ClaimTimeError {
    /// The text is no number with `m` or `h` after it.
    #[error(
        "the time of a claim is a number of minutes or hours, such as 45m or 2h, from {} to {}",
        ClaimTime::MIN,
        ClaimTime::MAX
    )]
    Syntax,
    /// The time is shorter than [`ClaimTime::MIN`].
    #[error("a claim lasts at least {}", ClaimTime::MIN)]
    TooShort,
    /// The time is longer than [`ClaimTime::MAX`].
    #[error("a claim lasts at most {}", ClaimTime::MAX)]
    TooLong,
}
