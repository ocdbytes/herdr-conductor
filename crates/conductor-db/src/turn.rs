//! The final messages of the turns of members.

use conductor_core::bucket::BucketId;
use conductor_core::member::{Caller, Context};
use conductor_core::time::Timestamp;
use conductor_core::turn::{Turn, TurnId};
use rusqlite::Connection;

use crate::Database;
use crate::entry::{read_entry, select_entries};
use crate::error::Error;
use crate::member::{MEMBER_COLUMNS, member_of, read_member};

impl Database {
    /// Stores `message` as the final message of the turn that `caller` ended
    /// at `now`. Returns whether it was stored.
    ///
    /// Only a turn of the conversation of a member is stored: nothing is
    /// stored for a caller that is no member, or that is another context of
    /// one ([`Caller::context`]).
    ///
    /// No entry is changed. The entries of the turn are those that the
    /// member wrote after its turn before. The messages of turns that are
    /// too old at `now` are removed ([`Turn::oldest_message`]).
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn record_turn(
        &mut self,
        caller: &Caller<'_>,
        message: &str,
        now: Timestamp,
    ) -> Result<bool, Error> {
        self.write(|transaction| {
            let Some(reader) =
                member_of(transaction, caller)?.filter(|reader| reader.context == Context::Main)
            else {
                return Ok(false);
            };
            transaction.execute(
                "INSERT INTO turn (member_id, message, ended_at) VALUES (?1, ?2, ?3)",
                (reader.member_id, message, now.as_unix_millis()),
            )?;
            remove_old_messages(transaction, now)?;
            Ok(true)
        })
    }

    /// Removes the final message of the turn `turn`. The turn stays, with
    /// its time and its entries. Returns whether a message was removed.
    ///
    /// The text is also removed from the file: SQLite overwrites it with
    /// zeros, and the write-ahead log, which can have older copies, is
    /// emptied. The log is not emptied while another connection reads.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn remove_message(&mut self, turn: TurnId) -> Result<bool, Error> {
        let is_removed = self.write(|transaction| {
            let removed = transaction.execute(
                "UPDATE turn SET message = NULL WHERE id = ?1 AND message IS NOT NULL",
                [turn.as_row_id()],
            )?;
            Ok(removed == 1)
        })?;
        if is_removed {
            // Result unused: the message is removed either way, and a later
            // checkpoint empties the log.
            let _ = self
                .connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        Ok(is_removed)
    }

    /// Returns the newest turns of the members of `bucket`, newest first, at
    /// most `limit` of them. Each turn has the entries that its member wrote
    /// after its turn before, up to the end of the turn.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn turns(&self, bucket: BucketId, limit: usize) -> Result<Vec<Turn>, Error> {
        self.read(|connection| read_turns(connection, bucket.as_row_id(), limit))
    }
}

/// Removes the messages of the turns that are too old at `now`. Returns how
/// many were removed.
pub(crate) fn remove_old_messages(
    connection: &Connection,
    now: Timestamp,
) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE turn SET message = NULL WHERE message IS NOT NULL AND ended_at < ?1",
        [Turn::oldest_message(now).as_unix_millis()],
    )
}

/// Reads the turns that [`Database::turns`] returns.
fn read_turns(
    connection: &Connection,
    bucket_id: i64,
    limit: usize,
) -> rusqlite::Result<Vec<Turn>> {
    // `after` is the end of the turn before, of the same member.
    let mut turns = connection.prepare(&format!(
        "SELECT t.member_id, t.message, t.ended_at, t.after, t.id, {MEMBER_COLUMNS}
         FROM (SELECT turn.id, turn.member_id, turn.message, turn.ended_at,
                      coalesce(lag(turn.ended_at) OVER (PARTITION BY turn.member_id
                                                        ORDER BY turn.ended_at, turn.id),
                               0) AS after
               FROM turn JOIN member ON member.id = turn.member_id
               WHERE member.bucket_id = ?1) t
         JOIN member m ON m.id = t.member_id
         ORDER BY t.ended_at DESC, t.id DESC
         LIMIT ?2"
    ))?;
    // ponytail: one query for the entries of each turn. Join them in the
    // first query if a pass of the pane gets slow.
    let mut entries = connection.prepare(&format!(
        "{} e.member_id = ?1 AND e.created_at > ?2 AND e.created_at <= ?3 ORDER BY e.id",
        select_entries("entry")
    ))?;
    // A limit that SQLite cannot hold is no limit.
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut rows = turns.query((bucket_id, limit))?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let (member_id, ended_at, after): (i64, i64, i64) = (row.get(0)?, row.get(2)?, row.get(3)?);
        // Always `Some`: the row is joined to its member.
        let Some(member) = read_member(row, 5)? else {
            continue;
        };
        let written = entries
            .query_map((member_id, after, ended_at), read_entry)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        found.push(Turn::new(
            TurnId::from_row_id(row.get(4)?),
            member,
            row.get(1)?,
            Timestamp::from_unix_millis(ended_at),
            written,
        ));
    }
    Ok(found)
}
