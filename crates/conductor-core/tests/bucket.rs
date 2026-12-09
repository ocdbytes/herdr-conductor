//! Checks the rules for the name of a bucket.

use conductor_core::bucket::{BucketName, BucketNameError};

#[test]
fn name_is_kept_without_the_spaces_around_it() {
    assert_eq!(BucketName::new("backend").unwrap().as_str(), "backend");
    assert_eq!(BucketName::new("  api team ").unwrap().as_str(), "api team");
    assert_eq!(BucketName::new("main").unwrap().to_string(), "main");
}

#[test]
fn name_without_text_is_rejected() {
    assert_eq!(BucketName::new(""), Err(BucketNameError::Empty));
    assert_eq!(BucketName::new("  \t "), Err(BucketNameError::Empty));
}

#[test]
fn name_is_limited_by_characters_and_not_by_bytes() {
    // Forty characters of two bytes each.
    let longest = "é".repeat(BucketName::MAX_CHARS);
    assert_eq!(BucketName::new(&longest).unwrap().as_str(), longest);

    let too_long = "a".repeat(BucketName::MAX_CHARS + 1);
    assert_eq!(BucketName::new(&too_long), Err(BucketNameError::TooLong));
}

#[test]
fn name_with_a_control_character_is_rejected() {
    assert_eq!(
        BucketName::new("two\nlines"),
        Err(BucketNameError::ControlChar)
    );
}

#[test]
fn each_rejection_says_what_is_wrong() {
    assert_eq!(BucketNameError::Empty.to_string(), "the name is empty");
    assert_eq!(
        BucketNameError::TooLong.to_string(),
        "the name is longer than 40 characters"
    );
    assert_eq!(
        BucketNameError::ControlChar.to_string(),
        "the name has a control character"
    );
}
