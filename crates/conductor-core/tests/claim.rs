//! Checks which texts are the time of a claim, and when that time is over.

use conductor_core::claim::{ClaimTime, ClaimTimeError};
use conductor_core::time::Timestamp;

fn read(text: &str) -> Result<ClaimTime, ClaimTimeError> {
    text.parse()
}

#[test]
fn minutes_and_hours_are_read() {
    let times = [
        ("45m", 45),
        ("2h", 120),
        ("10m", 10),
        ("12h", 720),
        ("720m", 720),
        (" 90m ", 90),
    ];
    for (text, minutes) in times {
        assert_eq!(read(text), ClaimTime::from_minutes(minutes), "{text}");
    }
}

#[test]
fn time_outside_the_limits_is_refused() {
    for text in ["9m", "0m", "0h"] {
        assert_eq!(read(text), Err(ClaimTimeError::TooShort), "{text}");
    }
    // The last two do not fit a number of minutes.
    for text in ["13h", "721m", "4294967295h", "99999999999m"] {
        assert_eq!(read(text), Err(ClaimTimeError::TooLong), "{text}");
    }
    assert_eq!(ClaimTime::from_minutes(9), Err(ClaimTimeError::TooShort));
    assert_eq!(ClaimTime::from_minutes(721), Err(ClaimTimeError::TooLong));
}

#[test]
fn text_that_is_no_number_of_minutes_or_hours_is_refused() {
    let texts = [
        "",
        "m",
        "h",
        "45",
        "2d",
        "1.5h",
        "-30m",
        "+30m",
        "2 h",
        "2H",
        "two hours",
    ];
    for text in texts {
        assert_eq!(read(text), Err(ClaimTimeError::Syntax), "{text}");
    }
}

#[test]
fn time_is_written_in_words() {
    let written = |text: &str| text.parse::<ClaimTime>().unwrap().to_string();

    assert_eq!(ClaimTime::MIN.to_string(), "10 minutes");
    assert_eq!(ClaimTime::DEFAULT.to_string(), "4 hours");
    assert_eq!(ClaimTime::MAX.to_string(), "12 hours");
    assert_eq!(written("60m"), "1 hour");
    assert_eq!(written("90m"), "90 minutes");
}

#[test]
fn errors_name_the_limits() {
    assert_eq!(
        ClaimTimeError::Syntax.to_string(),
        "the time of a claim is a number of minutes or hours, such as 45m or 2h, from 10 minutes \
         to 12 hours"
    );
    assert_eq!(
        ClaimTimeError::TooShort.to_string(),
        "a claim lasts at least 10 minutes"
    );
    assert_eq!(
        ClaimTimeError::TooLong.to_string(),
        "a claim lasts at most 12 hours"
    );
}

#[test]
fn time_of_a_claim_is_over_that_long_after_it_was_written() {
    let written = Timestamp::from_unix_millis(1_000);
    let time: ClaimTime = "45m".parse().unwrap();

    assert_eq!(
        time.end(written),
        Timestamp::from_unix_millis(1_000 + 45 * 60_000)
    );
}
