//! Helpers for showing errors.

use std::error::Error;
use std::iter;

/// Returns the message of `error`, followed by the messages of its causes,
/// separated by `: `.
pub fn describe(error: &(dyn Error + 'static)) -> String {
    iter::successors(Some(error), |&error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}
