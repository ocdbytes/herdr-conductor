//! Rows of the table `workspace`.

use conductor_core::id::HerdrWorkspaceId;
use conductor_core::reconcile::Snapshot;
use conductor_core::time::Timestamp;
use conductor_core::workspace::{NewWorkspace, OpenWorkspace};
use rusqlite::{Connection, OptionalExtension};

use crate::Database;
use crate::error::Error;
use crate::member::{bad_text, stored_id};

impl Database {
    /// Returns the other open workspaces that have the folder of
    /// `workspace`, oldest first. Agents in them work on the same files
    /// with buckets of their own.
    ///
    /// Returns none if `workspace` is not stored: a workspace is stored
    /// with its first bucket.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    // ponytail: the folders are compared as text. Two names of one folder
    // (a link, a folder inside the other) are not found.
    pub fn same_folder_workspaces(
        &self,
        workspace: &HerdrWorkspaceId,
    ) -> Result<Vec<OpenWorkspace>, Error> {
        self.read(|connection| {
            let mut statement = connection.prepare(
                "SELECT other.herdr_id, other.label
                 FROM workspace this
                 JOIN workspace other ON other.folder = this.folder AND other.id <> this.id
                 WHERE this.herdr_id = ?1 AND other.herdr_id IS NOT NULL
                 ORDER BY other.id",
            )?;
            statement
                .query_map([workspace.as_str()], |row| {
                    let id = HerdrWorkspaceId::new(row.get::<_, String>(0)?);
                    Ok(OpenWorkspace::new(
                        id.map_err(bad_text(0))?,
                        row.get::<_, String>(1)?,
                    ))
                })?
                .collect()
        })
    }
}

/// Returns the row ID of the open workspace with the Herdr ID of `workspace`.
pub(crate) fn open_workspace(
    connection: &Connection,
    workspace: &NewWorkspace<'_>,
) -> rusqlite::Result<Option<i64>> {
    connection
        .query_row(
            "SELECT id FROM workspace WHERE herdr_id = ?1",
            [workspace.herdr_id().as_str()],
            |row| row.get(0),
        )
        .optional()
}

/// Stores `workspace`, opened at the time `now`. Returns its row ID.
pub(crate) fn insert_workspace(
    connection: &Connection,
    workspace: &NewWorkspace<'_>,
    now: Timestamp,
) -> rusqlite::Result<i64> {
    connection.execute(
        "INSERT INTO workspace (herdr_id, folder, label, opened_at) VALUES (?1, ?2, ?3, ?4)",
        (
            workspace.herdr_id().as_str(),
            workspace.folder(),
            workspace.label(),
            now.as_unix_millis(),
        ),
    )?;
    Ok(connection.last_insert_rowid())
}

/// Closes the open workspaces that `herdr` does not have and frees their IDs.
pub(crate) fn close_missing_workspaces(
    connection: &Connection,
    herdr: &Snapshot<'_>,
    now: Timestamp,
) -> rusqlite::Result<()> {
    let open = connection
        .prepare("SELECT id, herdr_id FROM workspace WHERE herdr_id IS NOT NULL")?
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                stored_id(row, 1, HerdrWorkspaceId::new)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    for (id, herdr_id) in open {
        if herdr_id.is_some_and(|herdr_id| herdr.has_workspace(&herdr_id)) {
            continue;
        }
        connection.execute(
            "UPDATE workspace SET herdr_id = NULL, closed_at = ?2 WHERE id = ?1",
            (id, now.as_unix_millis()),
        )?;
    }
    Ok(())
}
