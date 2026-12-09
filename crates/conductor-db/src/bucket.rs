//! Buckets and their members, as the pane shows and changes them.

use conductor_core::bucket::{ArchivedBucket, Bucket, BucketId, BucketName};
use conductor_core::id::{HerdrWorkspaceId, SessionId};
use conductor_core::member::NewMember;
use conductor_core::reconcile::Snapshot;
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use rusqlite::{Connection, OptionalExtension};

use crate::Database;
use crate::error::Error;
use crate::member::{MEMBER_COLUMNS, insert_member, read_member, stored_id};
use crate::session::reconcile;
use crate::workspace::{insert_workspace, open_workspace};

impl Database {
    /// Returns every bucket of the Herdr session with its members. The
    /// buckets are in the order in which they were created.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn buckets(&self) -> Result<Vec<Bucket>, Error> {
        self.read(read_buckets)
    }

    /// Creates the bucket `name` in `workspace`, for the user in the pane.
    ///
    /// `herdr` is what Herdr has now: the call first does what
    /// [`Database::reconcile`] does. An unknown workspace is stored too, and
    /// then [`Database::start_session`] gives it no bucket `main`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn create_bucket(
        &mut self,
        workspace: &NewWorkspace<'_>,
        name: &BucketName,
        herdr: &Snapshot<'_>,
        now: Timestamp,
    ) -> Result<Creation, Error> {
        self.write(|transaction| {
            reconcile(transaction, herdr, now)?;

            let workspace_id = workspace_id_for(transaction, workspace, now)?;
            if name_taken(transaction, workspace_id, name.as_str(), None)? {
                return Ok(Creation::NameTaken);
            }
            transaction.execute(
                "INSERT INTO bucket (workspace_id, name, created_at) VALUES (?1, ?2, ?3)",
                (workspace_id, name.as_str(), now.as_unix_millis()),
            )?;
            Ok(Creation::Created)
        })
    }

    /// Returns the buckets of closed workspaces that were in `folder`, that
    /// have an open entry and that the user did not dismiss: the buckets that
    /// [`Database::reattach_bucket`] can bring back. The one whose
    /// workspace was closed last is first.
    ///
    /// While there is one, [`Database::start_session`] gives the first agent
    /// of a workspace in `folder` no bucket `main`: the user decides.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn archived_buckets(&self, folder: &str) -> Result<Vec<ArchivedBucket>, Error> {
        self.read(|connection| read_archived(connection, folder))
    }

    /// Moves the archived bucket `bucket` to `workspace`, with its entries
    /// and its members. The members keep no pane; an agent joins as for
    /// every bucket.
    ///
    /// `herdr` is what Herdr has now: the call first does what
    /// [`Database::reconcile`] does. An unknown workspace is stored too.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn reattach_bucket(
        &mut self,
        bucket: BucketId,
        workspace: &NewWorkspace<'_>,
        herdr: &Snapshot<'_>,
        now: Timestamp,
    ) -> Result<Reattachment, Error> {
        self.write(|transaction| {
            reconcile(transaction, herdr, now)?;

            let name: Option<String> = transaction
                .query_row(
                    "SELECT b.name FROM bucket b JOIN workspace w ON w.id = b.workspace_id
                     WHERE b.id = ?1 AND w.herdr_id IS NULL AND b.dismissed_at IS NULL",
                    [bucket.as_row_id()],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(name) = name else {
                return Ok(Reattachment::NotArchived);
            };
            let workspace_id = workspace_id_for(transaction, workspace, now)?;
            if name_taken(transaction, workspace_id, &name, None)? {
                return Ok(Reattachment::NameTaken);
            }
            transaction.execute(
                "UPDATE bucket SET workspace_id = ?2 WHERE id = ?1",
                (bucket.as_row_id(), workspace_id),
            )?;
            Ok(Reattachment::Reattached)
        })
    }

    /// Dismisses the archived bucket `bucket` at `now`: it is not offered
    /// again, and holds no agent back. Its rows stay. Returns whether it was
    /// dismissed: it is not if there is no such bucket, if its workspace is
    /// open, or if it was dismissed before.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn dismiss_bucket(&mut self, bucket: BucketId, now: Timestamp) -> Result<bool, Error> {
        self.write(|transaction| {
            let dismissed = transaction.execute(
                "UPDATE bucket SET dismissed_at = ?2
                 WHERE id = ?1 AND dismissed_at IS NULL
                   AND workspace_id IN (SELECT id FROM workspace WHERE herdr_id IS NULL)",
                (bucket.as_row_id(), now.as_unix_millis()),
            )?;
            Ok(dismissed == 1)
        })
    }

    /// Renames the bucket `bucket` to `name`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn rename_bucket(
        &mut self,
        bucket: BucketId,
        name: &BucketName,
    ) -> Result<Renaming, Error> {
        self.write(|transaction| {
            let workspace_id: Option<i64> = transaction
                .query_row(
                    "SELECT workspace_id FROM bucket WHERE id = ?1",
                    [bucket.as_row_id()],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(workspace_id) = workspace_id else {
                return Ok(Renaming::NoBucket);
            };
            if name_taken(transaction, workspace_id, name.as_str(), Some(bucket))? {
                return Ok(Renaming::NameTaken);
            }
            transaction.execute(
                "UPDATE bucket SET name = ?2 WHERE id = ?1",
                (bucket.as_row_id(), name.as_str()),
            )?;
            Ok(Renaming::Renamed)
        })
    }

    /// Removes the bucket `bucket` if it has no member and no entry.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn delete_bucket(&mut self, bucket: BucketId) -> Result<Deletion, Error> {
        self.write(|transaction| {
            let id = bucket.as_row_id();
            if !bucket_exists(transaction, id)? {
                return Ok(Deletion::NoBucket);
            }
            let is_in_use: bool = transaction.query_row(
                "SELECT EXISTS (SELECT 1 FROM member WHERE bucket_id = ?1)
                     OR EXISTS (SELECT 1 FROM entry WHERE bucket_id = ?1)",
                [id],
                |row| row.get(0),
            )?;
            if is_in_use {
                return Ok(Deletion::InUse);
            }
            transaction.execute("DELETE FROM bucket WHERE id = ?1", [id])?;
            Ok(Deletion::Deleted)
        })
    }

    /// Makes `agent` a member of the bucket `bucket`, for the user in the pane.
    ///
    /// `herdr` is what Herdr has now: the call first does what
    /// [`Database::reconcile`] does. Nothing is added if a member already has
    /// the session ID, the terminal ID or the pane ID of the agent. The
    /// context of the new member has not started yet
    /// ([`Database::start_context`]).
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn add_member(
        &mut self,
        bucket: BucketId,
        agent: &NewMember<'_>,
        herdr: &Snapshot<'_>,
        now: Timestamp,
    ) -> Result<Addition, Error> {
        self.write(|transaction| {
            reconcile(transaction, herdr, now)?;

            if !bucket_exists(transaction, bucket.as_row_id())? {
                Ok(Addition::NoBucket)
            } else if is_member(transaction, agent)? {
                Ok(Addition::AlreadyMember)
            } else {
                insert_member(transaction, bucket.as_row_id(), agent, now, None)?;
                Ok(Addition::Added)
            }
        })
    }
}

/// What [`Database::create_bucket`] did.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Creation {
    /// The bucket was created.
    Created,
    /// The workspace already has a bucket with this name.
    NameTaken,
}

/// What [`Database::rename_bucket`] did.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renaming {
    /// The bucket has the new name.
    Renamed,
    /// Another bucket of the workspace has this name.
    NameTaken,
    /// There is no such bucket.
    NoBucket,
}

/// What [`Database::delete_bucket`] did.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deletion {
    /// The bucket was removed.
    Deleted,
    /// The bucket has a member or an entry.
    InUse,
    /// There is no such bucket.
    NoBucket,
}

/// What [`Database::reattach_bucket`] did.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reattachment {
    /// The bucket is a bucket of the workspace now.
    Reattached,
    /// The workspace has a bucket with the name of the archived one.
    NameTaken,
    /// There is no such bucket, its workspace is open, or the user dismissed
    /// it.
    NotArchived,
}

/// What [`Database::add_member`] did.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addition {
    /// The agent is a member of the bucket now.
    Added,
    /// The agent is already a member of a bucket.
    AlreadyMember,
    /// There is no such bucket.
    NoBucket,
}

/// Does the work of [`Database::buckets`].
fn read_buckets(connection: &Connection) -> rusqlite::Result<Vec<Bucket>> {
    // One statement: buckets and members are from the same moment.
    let mut statement = connection.prepare(&format!(
        "SELECT b.id, b.name, w.herdr_id, {MEMBER_COLUMNS}
         FROM bucket b
         JOIN workspace w ON w.id = b.workspace_id
         LEFT JOIN member m ON m.bucket_id = b.id
         ORDER BY b.id, m.id"
    ))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                stored_id(row, 2, HerdrWorkspaceId::new)?,
                read_member(row, 3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(rows
        .chunk_by(|left, right| left.0 == right.0)
        .map(|bucket| {
            // invariant: `chunk_by` gives no empty chunk.
            let (id, name, workspace, _) = &bucket[0];
            let members = bucket.iter().filter_map(|row| row.3.clone()).collect();
            Bucket::new(
                BucketId::from_row_id(*id),
                name.clone(),
                workspace.clone(),
                members,
            )
        })
        .collect())
}

/// Does the work of [`Database::archived_buckets`].
pub(crate) fn read_archived(
    connection: &Connection,
    folder: &str,
) -> rusqlite::Result<Vec<ArchivedBucket>> {
    let mut statement = connection.prepare(
        "SELECT id, name, entries, closed_at
         FROM (SELECT b.id, b.name, w.closed_at,
                      (SELECT count(*) FROM live_entry e WHERE e.bucket_id = b.id) AS entries
               FROM bucket b JOIN workspace w ON w.id = b.workspace_id
               WHERE w.herdr_id IS NULL AND w.folder = ?1 AND b.dismissed_at IS NULL)
         WHERE entries > 0
         ORDER BY closed_at DESC, id DESC",
    )?;
    statement
        .query_map([folder], |row| {
            Ok(ArchivedBucket::new(
                BucketId::from_row_id(row.get(0)?),
                row.get::<_, String>(1)?,
                row.get::<_, usize>(2)?,
                Timestamp::from_unix_millis(row.get(3)?),
            ))
        })?
        .collect()
}

/// Returns the row ID of the open workspace `workspace`. Stores it first,
/// opened at `now`, if it is missing.
fn workspace_id_for(
    connection: &Connection,
    workspace: &NewWorkspace<'_>,
    now: Timestamp,
) -> rusqlite::Result<i64> {
    match open_workspace(connection, workspace)? {
        Some(id) => Ok(id),
        None => insert_workspace(connection, workspace, now),
    }
}

/// Tells whether a bucket of the workspace `workspace_id`, other than
/// `except`, has the name `name`.
fn name_taken(
    connection: &Connection,
    workspace_id: i64,
    name: &str,
    except: Option<BucketId>,
) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM bucket
                        WHERE workspace_id = ?1 AND name = ?2 AND id IS NOT ?3)",
        (workspace_id, name, except.map(BucketId::as_row_id)),
        |row| row.get(0),
    )
}

pub(crate) fn bucket_exists(connection: &Connection, id: i64) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM bucket WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )
}

/// Tells whether a member has the session, terminal or pane ID of `agent`.
fn is_member(connection: &Connection, agent: &NewMember<'_>) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM member
                        WHERE session_id = ?1 OR terminal_id = ?2 OR pane_id = ?3)",
        (
            agent.session_id().map(SessionId::as_str),
            agent.terminal_id().as_str(),
            agent.pane_id().as_str(),
        ),
        |row| row.get(0),
    )
}
