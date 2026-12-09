//! Giving entries to agents, and the log of what each context was given.

use conductor_core::briefing::Briefing;
use conductor_core::delivery::{Form, Recipient};
use conductor_core::entry::{Entry, EntryId, sort_for_list};
use conductor_core::member::Caller;
use conductor_core::repository::RepoFile;
use conductor_core::time::Timestamp;
use rusqlite::{Connection, OptionalExtension};

use crate::Database;
use crate::entry::{read_entry, read_live_entries, select_entries};
use crate::error::Error;
use crate::member::{MEMBER_COLUMNS, Reader, member_of, parsed, read_member};

impl Database {
    /// Returns what the member that `caller` is gets told at the start of a
    /// session, or `None` if the caller is not a member of a bucket.
    ///
    /// Records no delivery: [`Database::record`] does that.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn briefing(&self, caller: &Caller<'_>) -> Result<Option<Briefing>, Error> {
        self.read(|connection| {
            let Some(Reader {
                member_id,
                bucket_id,
                ..
            }) = member_of(connection, caller)?
            else {
                return Ok(None);
            };
            let found = connection
                .query_row(
                    &format!(
                        "SELECT b.name,
                                (SELECT count(*) FROM member o
                                 WHERE o.bucket_id = b.id AND o.id <> m.id
                                   AND o.pane_id IS NOT NULL),
                                {MEMBER_COLUMNS}
                         FROM member m JOIN bucket b ON b.id = m.bucket_id
                         WHERE m.id = ?1"
                    ),
                    [member_id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, usize>(1)?,
                            read_member(row, 2)?,
                        ))
                    },
                )
                .optional()?;
            // Always `Some`: a member row is never deleted.
            let Some((bucket, others, Some(reader))) = found else {
                return Ok(None);
            };
            let entries = read_live_entries(connection, bucket_id)?;
            Ok(Some(Briefing::new(reader, bucket, others, entries)))
        })
    }

    /// Returns the open entries of the caller's bucket, in list order
    /// ([`sort_for_list`]), and records that the caller has seen their
    /// titles.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn list_entries(&mut self, caller: &Caller<'_>, now: Timestamp) -> Result<Listing, Error> {
        self.write(|transaction| {
            let Some(reader) = member_of(transaction, caller)? else {
                return Ok(Listing::NotMember);
            };
            let entries = read_live_entries(transaction, reader.bucket_id)?;
            for entry in &entries {
                record_delivery(transaction, &reader, entry.id(), Form::Title, now)?;
            }
            Ok(Listing::Entries(entries))
        })
    }

    /// Returns the entry `entry` of the caller's bucket in full, and records
    /// that the caller has fetched it. The entry can be closed: the result
    /// then names the entry that replaced it.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn fetch_entry(
        &mut self,
        caller: &Caller<'_>,
        entry: EntryId,
        now: Timestamp,
    ) -> Result<Fetching, Error> {
        self.write(|transaction| {
            let Some(reader) = member_of(transaction, caller)? else {
                return Ok(Fetching::NotMember);
            };
            let found = transaction
                .query_row(
                    &format!("{} e.id = ?1 AND e.bucket_id = ?2", select_entries("entry")),
                    (entry.as_row_id(), reader.bucket_id),
                    read_entry,
                )
                .optional()?;
            let Some(found) = found else {
                return Ok(Fetching::NoSuchEntry);
            };
            record_delivery(transaction, &reader, entry, Form::Fetched, now)?;
            Ok(Fetching::Found(Box::new(found)))
        })
    }

    /// Returns the open entries of the caller's bucket that cover `file` and
    /// are new to the caller, in list order. A caller that is not a member
    /// gets none.
    ///
    /// An entry is new to a context until the context
    /// was given it in full. The conversation of a member is a new context
    /// at every session start, and what the member wrote since is not new
    /// to it. A subagent or a side session is a context of its own.
    ///
    /// Records no delivery: [`Database::record`] does that.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn unread_entries(
        &self,
        caller: &Caller<'_>,
        file: &RepoFile,
    ) -> Result<Vec<Entry>, Error> {
        self.read(|connection| {
            let Some(reader) = member_of(connection, caller)? else {
                return Ok(Vec::new());
            };
            let mut entries = entries_new_to(connection, &reader, false)?;
            entries.retain(|entry| entry.covers(file));
            Ok(entries)
        })
    }

    /// Returns the open entries for the whole bucket that the caller has not
    /// been shown, as a title line or in full, in list order. A caller that
    /// is not a member gets none.
    ///
    /// The contexts are those of [`Database::unread_entries`]. Records no
    /// delivery: [`Database::record`] does that.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn unannounced_entries(&self, caller: &Caller<'_>) -> Result<Vec<Entry>, Error> {
        self.read(|connection| {
            let Some(reader) = member_of(connection, caller)? else {
                return Ok(Vec::new());
            };
            let mut entries = entries_new_to(connection, &reader, true)?;
            entries.retain(Entry::is_for_whole_bucket);
            Ok(entries)
        })
    }

    /// Returns the members that the entry `entry` reached, each with the
    /// largest [`Form`] in which it did, in the order in which they joined.
    /// The author of the entry is not among them.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn recipients(&self, entry: EntryId) -> Result<Vec<Recipient>, Error> {
        self.read(|connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT DISTINCT d.form, {MEMBER_COLUMNS}
                 FROM delivery d JOIN member m ON m.id = d.member_id
                 WHERE d.entry_id = ?1
                   AND d.member_id IS NOT (SELECT e.member_id FROM entry e WHERE e.id = ?1)
                 ORDER BY m.id"
            ))?;
            let rows = statement
                .query_map([entry.as_row_id()], |row| {
                    let id: i64 = row.get(1)?;
                    Ok((id, parsed::<Form>(row, 0)?, read_member(row, 1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            // The rows of one member follow each other, one for each form.
            Ok(rows
                .chunk_by(|left, right| left.0 == right.0)
                .filter_map(|forms| {
                    let member = forms.first()?.2.clone()?;
                    let form = forms.iter().map(|row| row.1).max()?;
                    Some(Recipient::new(member, form))
                })
                .collect())
        })
    }

    /// Records that the caller was given `entries` as `form`, in its context.
    /// Skips an entry that is not in the bucket of the caller, and records
    /// nothing for a caller that is not a member.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn record(
        &mut self,
        caller: &Caller<'_>,
        entries: &[EntryId],
        form: Form,
        now: Timestamp,
    ) -> Result<(), Error> {
        // No write lock for nothing.
        if entries.is_empty() {
            return Ok(());
        }
        self.write(|transaction| {
            let Some(reader) = member_of(transaction, caller)? else {
                return Ok(());
            };
            for entry in entries {
                record_delivery(transaction, &reader, *entry, form, now)?;
            }
            Ok(())
        })
    }
}

/// What [`Database::list_entries`] found.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing {
    /// The open entries of the caller's bucket, in the order of a list.
    Entries(Vec<Entry>),
    /// The caller is not a member of a bucket.
    NotMember,
}

/// What [`Database::fetch_entry`] found.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetching {
    /// The entry. Boxed: it is much larger than the other variants.
    Found(Box<Entry>),
    /// The caller is not a member of a bucket.
    NotMember,
    /// The entry is not in the bucket of the caller.
    NoSuchEntry,
}

/// Returns the open entries new to the context of `reader`, in list order.
/// With `title_counts`, an entry whose title line was shown is not new.
// ponytail: reads every new open entry of the bucket at every tool call, and
// callers match scopes in Rust. Put the scope patterns in a table if slow.
fn entries_new_to(
    connection: &Connection,
    reader: &Reader,
    title_counts: bool,
) -> rusqlite::Result<Vec<Entry>> {
    let forms = if title_counts {
        ""
    } else {
        "AND d.form <> 'title'"
    };
    // `?3` names a side context. NULL is the conversation of the member,
    // which started at `?4`.
    let mut entries = connection
        .prepare(&format!(
            "{} e.bucket_id = ?1
             AND NOT EXISTS (
                 SELECT 1 FROM delivery d
                 WHERE d.member_id = ?2 AND d.entry_id = e.id {forms}
                   AND CASE WHEN ?3 IS NULL THEN d.context IS NULL AND d.at >= ?4
                            ELSE d.context = ?3 END)
             AND NOT (?3 IS NULL AND e.member_id IS ?2 AND e.created_at >= ?4)",
            select_entries("live_entry")
        ))?
        .query_map(
            (
                reader.bucket_id,
                reader.member_id,
                reader.context.name(),
                reader.context_at,
            ),
            read_entry,
        )?
        .collect::<rusqlite::Result<Vec<Entry>>>()?;
    sort_for_list(&mut entries);
    Ok(entries)
}

/// Logs that `entry` reached `reader` as `form`, if they share a bucket.
fn record_delivery(
    connection: &Connection,
    reader: &Reader,
    entry: EntryId,
    form: Form,
    now: Timestamp,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO delivery (member_id, entry_id, form, at, context)
         SELECT ?1, id, ?3, ?4, ?5 FROM entry WHERE id = ?2 AND bucket_id = ?6",
        (
            reader.member_id,
            entry.as_row_id(),
            form.as_str(),
            now.as_unix_millis(),
            reader.context.name(),
            reader.bucket_id,
        ),
    )?;
    Ok(())
}
