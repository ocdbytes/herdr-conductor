//! Identifiers that herdr-conductor receives from Herdr and from agents.
//!
//! Each kind of ID has its own type. The types do not interpret the text: a
//! value is checked only against the rules of [`IdError`].
//!
//! # Examples
//!
//! ```
//! use conductor_core::id::{IdError, PaneId};
//!
//! let pane = PaneId::new("w1:p2")?;
//! assert_eq!(pane.as_str(), "w1:p2");
//!
//! // An empty value, such as an empty `HERDR_PANE_ID`, is not an ID.
//! assert_eq!(PaneId::new(""), Err(IdError::Empty));
//! # Ok::<(), IdError>(())
//! ```

use std::fmt;

/// Longest accepted ID, in bytes. It is this high because Herdr refers to the
/// session of some agents by a file path.
pub const MAX_LEN: usize = 1024;

/// The reason a string was rejected as an ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    /// The string is empty.
    #[error("ID is empty")]
    Empty,
    /// The string is longer than [`MAX_LEN`] bytes.
    #[error("ID is longer than {} bytes", MAX_LEN)]
    TooLong,
    /// The string contains a control character, such as a line break.
    #[error("ID contains a control character")]
    ControlChar,
}

fn validate(id: &str) -> Result<(), IdError> {
    if id.is_empty() {
        return Err(IdError::Empty);
    }
    if id.len() > MAX_LEN {
        return Err(IdError::TooLong);
    }
    if id.chars().any(char::is_control) {
        return Err(IdError::ControlChar);
    }
    Ok(())
}

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize)]
        #[serde(try_from = "String")]
        pub struct $name(String);

        impl TryFrom<String> for $name {
            type Error = IdError;

            fn try_from(id: String) -> Result<Self, IdError> {
                Self::new(id)
            }
        }

        impl $name {
            /// Creates the ID from `id`, which is kept exactly as given.
            ///
            /// # Errors
            ///
            /// Returns an [`IdError`] if `id` is empty, is longer than
            /// [`MAX_LEN`] bytes, or contains a control character.
            pub fn new(id: impl Into<String>) -> Result<Self, IdError> {
                let id = id.into();
                validate(&id)?;
                Ok(Self(id))
            }

            /// Returns the ID as text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_type! {
    /// ID of a Herdr pane, for example `w1:p2`.
    ///
    /// The processes of a pane see it as `HERDR_PANE_ID`. It is unique only
    /// inside one Herdr session.
    PaneId
}

id_type! {
    /// ID of the terminal that runs inside a Herdr pane, for example
    /// `term_abc123`.
    ///
    /// A restart of the Herdr server gives a pane a new terminal ID and
    /// keeps its pane ID.
    TerminalId
}

id_type! {
    /// ID that an agent gives to its own session, as the agent reports it to
    /// its hooks.
    SessionId
}

id_type! {
    /// ID that Herdr gives a workspace, for example `w1`. It is unique only
    /// inside one Herdr session, and is not the database key of the workspace.
    HerdrWorkspaceId
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ids_as_herdr_and_agents_write_them() {
        assert!(HerdrWorkspaceId::new("w1").is_ok());
        assert!(PaneId::new("wZ0:pA").is_ok());
        assert!(TerminalId::new("term_abc123").is_ok());
        assert!(SessionId::new("0b9d6f3e-7c1a-4f52-9a44-2f8f3c1d5e60").is_ok());
        // Herdr refers to the session of some agents by a file path.
        assert!(SessionId::new("/Users/a b/sessions/é.jsonl").is_ok());
    }

    #[test]
    fn keeps_the_text_unchanged() {
        let id = PaneId::new(String::from("w1:p2")).unwrap();
        assert_eq!(id.as_str(), "w1:p2");
        assert_eq!(id.to_string(), "w1:p2");
    }

    #[test]
    fn rejects_an_empty_string() {
        assert_eq!(PaneId::new(""), Err(IdError::Empty));
    }

    #[test]
    fn rejects_only_above_the_length_limit() {
        assert!(PaneId::new("a".repeat(MAX_LEN)).is_ok());
        assert_eq!(PaneId::new("a".repeat(MAX_LEN + 1)), Err(IdError::TooLong));
    }

    #[test]
    fn rejects_control_characters() {
        for id in ["w1:p2\n", "w1\0", "w1\tp2", "\u{1b}[0m", "w1\u{85}"] {
            assert_eq!(PaneId::new(id), Err(IdError::ControlChar), "{id:?}");
        }
    }
}
