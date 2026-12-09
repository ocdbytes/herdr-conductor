//! Reading what the delivery report counts.

use conductor_core::delivery::Form;
use conductor_core::entry::{EntryId, EntryKind};
use conductor_core::report::{BucketReport, Delivered, MemberKey, TurnEnd, Written};
use conductor_core::time::Timestamp;
use rusqlite::Connection;

use crate::Database;
use crate::error::Error;
use crate::member::parsed;

impl Database {
    /// Returns the delivery report of every bucket. The buckets of open
    /// workspaces come first.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn report(&self) -> Result<Vec<BucketReport>, Error> {
        self.read(|connection| {
            let buckets = connection
                .prepare(
                    "SELECT b.id, b.name, w.label, w.herdr_id IS NOT NULL,
                            (SELECT count(*) FROM member m WHERE m.bucket_id = b.id)
                     FROM bucket b JOIN workspace w ON w.id = b.workspace_id
                     ORDER BY w.herdr_id IS NULL, b.id",
                )?
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, bool>(3)?,
                        row.get::<_, usize>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            buckets
                .into_iter()
                .map(|(id, name, workspace, is_open, members)| {
                    let report = BucketReport::new(
                        name,
                        members,
                        &entries_of(connection, id)?,
                        &deliveries_of(connection, id)?,
                        &turns_of(connection, id)?,
                    );
                    Ok(report.in_workspace(workspace, is_open))
                })
                .collect()
        })
    }
}

/// Reads every entry of the bucket `bucket_id`, open or closed.
fn entries_of(connection: &Connection, bucket_id: i64) -> rusqlite::Result<Vec<Written>> {
    connection
        .prepare(
            "SELECT id, kind, member_id, created_at FROM entry WHERE bucket_id = ?1 ORDER BY id",
        )?
        .query_map([bucket_id], |row| {
            Ok(Written::new(
                EntryId::from_row_id(row.get(0)?),
                parsed::<EntryKind>(row, 1)?,
                row.get::<_, Option<i64>>(2)?.map(MemberKey::from_row_id),
                Timestamp::from_unix_millis(row.get(3)?),
            ))
        })?
        .collect()
}

/// Reads the delivery log of the entries of the bucket `bucket_id`.
fn deliveries_of(connection: &Connection, bucket_id: i64) -> rusqlite::Result<Vec<Delivered>> {
    connection
        .prepare(
            "SELECT d.entry_id, d.member_id, d.form, d.at
             FROM delivery d JOIN entry e ON e.id = d.entry_id
             WHERE e.bucket_id = ?1",
        )?
        .query_map([bucket_id], |row| {
            Ok(Delivered::new(
                EntryId::from_row_id(row.get(0)?),
                MemberKey::from_row_id(row.get(1)?),
                parsed::<Form>(row, 2)?,
                Timestamp::from_unix_millis(row.get(3)?),
            ))
        })?
        .collect()
}

/// Reads the ends of the turns of the members of the bucket `bucket_id`.
fn turns_of(connection: &Connection, bucket_id: i64) -> rusqlite::Result<Vec<TurnEnd>> {
    connection
        .prepare(
            "SELECT t.member_id, t.ended_at
             FROM turn t JOIN member m ON m.id = t.member_id
             WHERE m.bucket_id = ?1",
        )?
        .query_map([bucket_id], |row| {
            Ok(TurnEnd::new(
                MemberKey::from_row_id(row.get(0)?),
                Timestamp::from_unix_millis(row.get(1)?),
            ))
        })?
        .collect()
}
