//! Storing and reading entries.

use conductor_core::bucket::BucketId;
use conductor_core::entry::{Entry, EntryId, EntryKind, NewEntry, Scope, sort_for_list};
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row};

use crate::Database;
use crate::bucket::bucket_exists;
use crate::error::Error;
use crate::member::{MEMBER_COLUMNS, Reader, bad_text, member_of, parsed, read_member};

impl Database {
    /// Stores `entry` in the bucket of the member that `caller` is, with that
    /// member as its author.
    ///
    /// `replaces` is an entry that the new one corrects. It must be an open
    /// entry of the same bucket, and it is closed at the time `now`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn write_entry(
        &mut self,
        caller: &Caller<'_>,
        entry: &NewEntry,
        replaces: Option<EntryId>,
        now: Timestamp,
    ) -> Result<Writing, Error> {
        self.write(|transaction| match member_of(transaction, caller)? {
            Some(Reader {
                member_id,
                bucket_id,
                ..
            }) => store(
                transaction,
                bucket_id,
                Some(member_id),
                entry,
                replaces,
                now,
            ),
            None => Ok(Writing::NoBucket),
        })
    }

    /// Stores `entry` in the bucket `bucket` as an entry of the user: it has
    /// no author.
    ///
    /// `replaces` is as for [`Database::write_entry`].
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn write_user_entry(
        &mut self,
        bucket: BucketId,
        entry: &NewEntry,
        replaces: Option<EntryId>,
        now: Timestamp,
    ) -> Result<Writing, Error> {
        self.write(|transaction| {
            let bucket_id = bucket.as_row_id();
            if !bucket_exists(transaction, bucket_id)? {
                return Ok(Writing::NoBucket);
            }
            store(transaction, bucket_id, None, entry, replaces, now)
        })
    }

    /// Returns the open entries of the bucket `bucket`, in list order
    /// ([`sort_for_list`]). A bucket that does not exist has none.
    ///
    /// Records no delivery: this is for the pane of the user.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn entries(&self, bucket: BucketId) -> Result<Vec<Entry>, Error> {
        self.read(|connection| read_live_entries(connection, bucket.as_row_id()))
    }
}

/// What [`Database::write_entry`] and [`Database::write_user_entry`] did.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writing {
    /// The entry is stored, with this ID.
    Stored(EntryId),
    /// There is no bucket to store the entry in: the caller is not a member
    /// of a bucket, or the bucket does not exist.
    NoBucket,
    /// This entry, which was to be replaced, is not in the bucket.
    NoSuchEntry(EntryId),
    /// This entry, which was to be replaced, is closed already.
    AlreadyClosed(EntryId),
}

/// Tells whether the entry `entry` of the bucket `bucket_id` is closed.
/// Returns `None` if the bucket has no such entry.
fn is_closed(
    connection: &Connection,
    bucket_id: i64,
    entry: EntryId,
) -> rusqlite::Result<Option<bool>> {
    connection
        .query_row(
            "SELECT closed_at IS NOT NULL FROM entry WHERE id = ?1 AND bucket_id = ?2",
            (entry.as_row_id(), bucket_id),
            |row| row.get(0),
        )
        .optional()
}

/// Stores `entry` in the bucket `bucket_id` unless `replaces` is not an open
/// entry of that bucket. `author` is the member that wrote it, or `None` for
/// the user.
fn store(
    connection: &Connection,
    bucket_id: i64,
    author: Option<i64>,
    entry: &NewEntry,
    replaces: Option<EntryId>,
    now: Timestamp,
) -> rusqlite::Result<Writing> {
    if let Some(replaced) = replaces {
        match is_closed(connection, bucket_id, replaced)? {
            None => return Ok(Writing::NoSuchEntry(replaced)),
            Some(true) => return Ok(Writing::AlreadyClosed(replaced)),
            Some(false) => {}
        }
    }
    // A schema trigger closes the replaced entry.
    connection.execute(
        "INSERT INTO entry (bucket_id, member_id, kind, title, statement, reason, scope,
                            root, doc_path, replaces, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        (
            bucket_id,
            author,
            entry.kind().as_str(),
            entry.title(),
            entry.statement(),
            entry.reason(),
            entry.scope().to_json(),
            entry.scope().root(),
            entry.doc_path(),
            replaces.map(EntryId::as_row_id),
            now.as_unix_millis(),
            entry.lifetime().map(|time| time.end(now).as_unix_millis()),
        ),
    )?;
    Ok(Writing::Stored(EntryId::from_row_id(
        connection.last_insert_rowid(),
    )))
}

/// Returns the start of a [`read_entry`] query on `source`, up to `WHERE`.
// ponytail: the `replaces` subquery scans `entry` once per closed entry; add
// an index on `entry.replaces` if a database gets many entries.
pub(crate) fn select_entries(source: &str) -> String {
    format!(
        "SELECT e.id, e.kind, e.title, e.statement, e.reason, e.scope, e.root,
                e.doc_path, e.created_at,
                NOT EXISTS (SELECT 1 FROM live_entry live WHERE live.id = e.id),
                CASE WHEN e.closed_at IS NOT NULL
                     THEN (SELECT min(r.id) FROM entry r WHERE r.replaces = e.id) END,
                {MEMBER_COLUMNS}
         FROM {source} e LEFT JOIN member m ON m.id = e.member_id
         WHERE"
    )
}

/// Returns the open entries of the bucket `bucket_id`, in list order.
pub(crate) fn read_live_entries(
    connection: &Connection,
    bucket_id: i64,
) -> rusqlite::Result<Vec<Entry>> {
    let mut entries = connection
        .prepare(&format!(
            "{} e.bucket_id = ?1",
            select_entries("live_entry")
        ))?
        .query_map([bucket_id], read_entry)?
        .collect::<rusqlite::Result<Vec<Entry>>>()?;
    sort_for_list(&mut entries);
    Ok(entries)
}

/// Reads an entry from a row of a [`select_entries`] query.
pub(crate) fn read_entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    let kind: EntryKind = parsed(row, 1)?;
    let scope = Scope::patterns_from_json(&row.get::<_, String>(5)?).map_err(bad_text(5))?;
    let mut entry = Entry::new(
        EntryId::from_row_id(row.get(0)?),
        kind,
        row.get::<_, String>(2)?,
        row.get::<_, String>(3)?,
        scope,
        Timestamp::from_unix_millis(row.get(8)?),
    )
    .with_root(row.get::<_, String>(6)?);
    if let Some(reason) = row.get::<_, Option<String>>(4)? {
        entry = entry.with_reason(reason);
    }
    if let Some(path) = row.get::<_, Option<String>>(7)? {
        entry = entry.with_doc_path(path);
    }
    if row.get::<_, bool>(9)? {
        let replaced_by = row.get::<_, Option<i64>>(10)?.map(EntryId::from_row_id);
        entry = entry.closed(replaced_by);
    }
    // The columns of the author come last, so their number moves no other.
    if let Some(author) = read_member(row, 11)? {
        entry = entry.with_author(author);
    }
    Ok(entry)
}
