//! Ending claims.
//!
//! A claim that is past its time needs no write: the view `live_entry`
//! leaves it out.

use conductor_core::member::{Caller, Context};
use conductor_core::time::Timestamp;
use rusqlite::Connection;

use crate::Database;
use crate::error::Error;
use crate::member::member_of;

impl Database {
    /// Closes the open claims of the member that `caller` is, at `now`: its
    /// turn has ended. Returns how many were closed.
    ///
    /// As for [`Database::record_turn`], only the end of a turn of the
    /// conversation of a member counts ([`Caller::context`]).
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn release_claims(&mut self, caller: &Caller<'_>, now: Timestamp) -> Result<usize, Error> {
        self.write(|transaction| {
            let Some(reader) =
                member_of(transaction, caller)?.filter(|reader| reader.context == Context::Main)
            else {
                return Ok(0);
            };
            transaction.execute(
                "UPDATE entry SET closed_at = ?2
                 WHERE member_id = ?1 AND kind = 'claim' AND closed_at IS NULL",
                (reader.member_id, now.as_unix_millis()),
            )
        })
    }
}

/// Closes the open claims of the members that have no pane, at `now`.
/// Returns how many were closed.
pub(crate) fn close_claims_without_pane(
    connection: &Connection,
    now: Timestamp,
) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE entry SET closed_at = ?1
         WHERE kind = 'claim' AND closed_at IS NULL
           AND member_id IN (SELECT id FROM member WHERE pane_id IS NULL)",
        [now.as_unix_millis()],
    )
}
