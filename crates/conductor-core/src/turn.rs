//! The turns of the members of a bucket.

use crate::entry::Entry;
use crate::member::Member;
use crate::time::Timestamp;

/// The ID of a stored turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TurnId(i64);

impl TurnId {
    /// Wraps the row ID that the database gave a turn.
    pub const fn from_row_id(id: i64) -> Self {
        Self(id)
    }

    /// Returns the row ID.
    pub const fn as_row_id(self) -> i64 {
        self.0
    }
}

/// One turn of a member: the final message of its agent, and the entries
/// that the member wrote in the turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    id: TurnId,
    member: Member,
    message: Option<String>,
    ended_at: Timestamp,
    entries: Vec<Entry>,
}

impl Turn {
    /// Number of days for which the final message of a turn is kept.
    pub const MESSAGE_DAYS: i64 = 30;

    /// Describes the turn `id` of `member`, which ended at `ended_at` with
    /// the final message `message`. The message is `None` once it was
    /// removed. `entries` are the entries of the turn.
    pub fn new(
        id: TurnId,
        member: Member,
        message: Option<String>,
        ended_at: Timestamp,
        entries: Vec<Entry>,
    ) -> Self {
        Self {
            id,
            member,
            message,
            ended_at,
            entries,
        }
    }

    /// Returns the time before which a turn must have ended for its message
    /// to be removed at `now`: [`Turn::MESSAGE_DAYS`] days earlier.
    pub fn oldest_message(now: Timestamp) -> Timestamp {
        let kept = Self::MESSAGE_DAYS * 24 * 60 * 60 * 1000;
        Timestamp::from_unix_millis(now.as_unix_millis().saturating_sub(kept))
    }

    /// Returns the ID of the turn.
    pub fn id(&self) -> TurnId {
        self.id
    }

    /// Returns the member whose turn it is.
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// Returns the final message of the turn, as the agent wrote it. It is
    /// empty if the agent gave none, and `None` once it was removed: by the
    /// user, or because the turn is older than [`Turn::MESSAGE_DAYS`] days.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Returns the time at which the turn ended.
    pub fn ended_at(&self) -> Timestamp {
        self.ended_at
    }

    /// Returns the entries that the member wrote in the turn, oldest first.
    /// An entry that was closed since then is among them.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
}
