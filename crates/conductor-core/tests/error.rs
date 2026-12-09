//! Checks how an error and its causes are shown.

use std::error::Error;
use std::fmt;

use conductor_core::error::describe;

#[derive(Debug)]
struct Outer(Inner);

#[derive(Debug)]
struct Inner;

impl fmt::Display for Outer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("cannot save")
    }
}

impl fmt::Display for Inner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("disk full")
    }
}

impl Error for Outer {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.0)
    }
}

impl Error for Inner {}

#[test]
fn causes_follow_the_message() {
    assert_eq!(describe(&Outer(Inner)), "cannot save: disk full");
    assert_eq!(describe(&Inner), "disk full");
}
