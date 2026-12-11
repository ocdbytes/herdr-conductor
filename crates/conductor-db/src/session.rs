//! Sessions of agents: which member an agent is, and when its context starts.

use conductor_core::id::SessionId;
use conductor_core::member::{Allocation, Arrival, Caller, Context, Identity, NewMember};
use conductor_core::reconcile::{MemberPaneStatus, Snapshot, locate};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use rusqlite::Connection;

use crate::Database;
use crate::bucket::read_archived;
use crate::claim::close_claims_without_pane;
use crate::error::Error;
use crate::member::{MemberRows, NOT_STARTED, insert_member, member_of, read_members};
use crate::turn::remove_old_messages;
use crate::workspace::{close_missing_workspaces, insert_workspace, open_workspace};

/// Name of the bucket that the first agent of a workspace creates.
const FIRST_BUCKET: &str = "main";

impl Database {
    /// Brings the stored workspaces and members in line with `herdr`, which
    /// is what Herdr has now.
    ///
    /// - A workspace that Herdr no longer has is closed. Its buckets and
    ///   their members stay.
    /// - A member gets the pane ID and the terminal ID that its pane has now
    ///   ([`locate`]).
    /// - A member whose pane is gone loses both IDs and stays a member.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn reconcile(&mut self, herdr: &Snapshot<'_>, now: Timestamp) -> Result<(), Error> {
        self.write(|transaction| reconcile(transaction, herdr, now))
    }

    /// Records the start of the agent session `arrival`, in a pane of
    /// `workspace`.
    ///
    /// `herdr` is what Herdr has now: the call first does what
    /// [`Database::reconcile`] does. [`Arrival::allocate`] decides which
    /// member the agent is, and [`Membership`] tells what was written. A
    /// known member gets `now` as the start of its context.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn start_session(
        &mut self,
        workspace: &NewWorkspace<'_>,
        arrival: &Arrival<'_>,
        herdr: &Snapshot<'_>,
        now: Timestamp,
    ) -> Result<Membership, Error> {
        // The write lock comes before the checks, so two agents that start
        // at the same time cannot both find the workspace unknown.
        self.write(|transaction| {
            let agent = arrival.member();

            reconcile(transaction, herdr, now)?;
            // Read after `reconcile`, which gave the members the pane and
            // terminal IDs that they have now: `allocate` compares those
            // with the IDs of the agent.
            let related = related_members(transaction, agent)?;
            let membership = match arrival.allocate(&related.members) {
                Allocation::Side => Membership::SideSession,
                Allocation::Known { index, identity } => {
                    update_member(transaction, related.ids[index], agent, now)?;
                    Membership::Known(identity)
                }
                Allocation::Unknown => {
                    if join_first(transaction, workspace, agent, now)? {
                        Membership::Joined
                    } else {
                        Membership::NotMember
                    }
                }
            };
            Ok(membership)
        })
    }

    /// Starts the context of the member that `caller` is, if it has not
    /// started. Returns `true` once, for a member added in the pane; the
    /// caller then gives it the session-start text.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn start_context(&mut self, caller: &Caller<'_>, now: Timestamp) -> Result<bool, Error> {
        let waiting = |connection: &Connection| -> rusqlite::Result<Option<i64>> {
            Ok(member_of(connection, caller)?
                .filter(|reader| {
                    reader.context == Context::Main && reader.context_at == NOT_STARTED
                })
                .map(|reader| reader.member_id))
        };
        // Runs at every tool call: the read avoids the write lock.
        if self.read(waiting)?.is_none() {
            return Ok(false);
        }
        self.write(|transaction| {
            // Another hook can have started the context while this one waited.
            let Some(member_id) = waiting(transaction)? else {
                return Ok(false);
            };
            transaction.execute(
                "UPDATE member SET context_at = ?1 WHERE id = ?2",
                (now.as_unix_millis(), member_id),
            )?;
            Ok(true)
        })
    }

    /// Undoes the start of the context of the member that `caller` is, made
    /// by [`Database::start_context`] at `started`. A hook calls it when it
    /// could not give the session-start text, so that its next call does.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if SQLite reports one.
    pub fn undo_start_context(
        &mut self,
        caller: &Caller<'_>,
        started: Timestamp,
    ) -> Result<(), Error> {
        self.write(|transaction| {
            if let Some(reader) = member_of(transaction, caller)? {
                // Not after a later start: that one has given the text.
                transaction.execute(
                    "UPDATE member SET context_at = ?1 WHERE id = ?2 AND context_at = ?3",
                    (NOT_STARTED, reader.member_id, started.as_unix_millis()),
                )?;
            }
            Ok(())
        })
    }
}

/// What [`Database::start_session`] found and did.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    /// The agent is the first of its workspace: it joined a new bucket `main`.
    Joined,
    /// The agent is a member. [`Identity`] tells what had changed.
    Known(Identity),
    /// The agent is not a member: its workspace already has a bucket, or an
    /// archived bucket of its folder can be re-attached.
    NotMember,
    /// A side session, such as an agent that a member runs in its shell tool.
    SideSession,
}

/// Does the work of [`Database::reconcile`] in the caller's transaction.
pub(crate) fn reconcile(
    connection: &Connection,
    herdr: &Snapshot<'_>,
    now: Timestamp,
) -> rusqlite::Result<()> {
    close_missing_workspaces(connection, herdr, now)?;

    let mut statement = connection
        .prepare("SELECT id, pane_id, terminal_id, session_id FROM member ORDER BY id")?;
    let stored = read_members(&mut statement, [])?;
    let statuses = locate(&stored.members, herdr.panes());

    // Two passes: every member that changes first gives up its pane, so no
    // member holds a pane ID that the second pass gives to another one.
    for (id, status) in stored.ids.iter().zip(&statuses) {
        if *status != MemberPaneStatus::Unchanged {
            connection.execute(
                "UPDATE member SET pane_id = NULL, terminal_id = NULL WHERE id = ?1",
                [id],
            )?;
        }
    }
    for (id, status) in stored.ids.iter().zip(&statuses) {
        if let MemberPaneStatus::Changed(index) = status {
            let pane = herdr.panes()[*index];
            connection.execute(
                "UPDATE member SET pane_id = ?2, terminal_id = ?3 WHERE id = ?1",
                (id, pane.pane_id().as_str(), pane.terminal_id().as_str()),
            )?;
        }
    }
    // An agent without a pane changes no file.
    close_claims_without_pane(connection, now)?;
    remove_old_messages(connection, now)?;
    Ok(())
}

/// Reads the members with the session ID or the terminal ID of `agent`.
fn related_members(connection: &Connection, agent: &NewMember<'_>) -> rusqlite::Result<MemberRows> {
    let mut statement = connection.prepare(
        "SELECT id, pane_id, terminal_id, session_id FROM member
         WHERE session_id = ?1 OR terminal_id = ?2
         ORDER BY id",
    )?;
    read_members(
        &mut statement,
        (
            agent.session_id().map(SessionId::as_str),
            agent.terminal_id().as_str(),
        ),
    )
}

/// Gives the member `id` the IDs of `agent`. Other members lose that pane.
fn update_member(
    connection: &Connection,
    id: i64,
    agent: &NewMember<'_>,
    now: Timestamp,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE member SET pane_id = NULL, terminal_id = NULL
         WHERE id <> ?1 AND (pane_id = ?2 OR terminal_id = ?3)",
        (id, agent.pane_id().as_str(), agent.terminal_id().as_str()),
    )?;
    connection.execute(
        "UPDATE member
         SET pane_id = ?2, terminal_id = ?3, session_id = ?4, agent = ?5, context_at = ?6
         WHERE id = ?1",
        (
            id,
            agent.pane_id().as_str(),
            agent.terminal_id().as_str(),
            agent.session_id().map(SessionId::as_str),
            agent.kind().as_str(),
            now.as_unix_millis(),
        ),
    )?;
    Ok(())
}

/// Makes `agent` the first member of `workspace` if the workspace is unknown,
/// and if no archived bucket of its folder waits for the user.
fn join_first(
    connection: &Connection,
    workspace: &NewWorkspace<'_>,
    agent: &NewMember<'_>,
    now: Timestamp,
) -> rusqlite::Result<bool> {
    if open_workspace(connection, workspace)?.is_some() {
        return Ok(false);
    }
    // The user decides in the pane whether an archived bucket comes back. A
    // member cannot change its bucket, so the agent joins none before that.
    if !read_archived(connection, workspace.folder())?.is_empty() {
        return Ok(false);
    }

    let workspace_id = insert_workspace(connection, workspace, now)?;
    connection.execute(
        "INSERT INTO bucket (workspace_id, name, created_at) VALUES (?1, ?2, ?3)",
        (workspace_id, FIRST_BUCKET, now.as_unix_millis()),
    )?;
    insert_member(
        connection,
        connection.last_insert_rowid(),
        agent,
        now,
        Some(now),
    )?;
    Ok(true)
}
