//! What a key of the pane changes outside the pane: in the database, with
//! what Herdr reports.
//!
//! Each action returns the text that the pane shows about it.

use std::fmt;
use std::path::Path;

use conductor_core::bucket::{ArchivedBucket, Bucket, BucketId, BucketName};
use conductor_core::entry::{EntryId, EntryKind, NewEntry};
use conductor_core::error::describe;
use conductor_core::id::HerdrWorkspaceId;
use conductor_core::reconcile::Snapshot;
use conductor_core::repository::{Repository, normalize};
use conductor_core::time::Timestamp;
use conductor_core::turn::TurnId;
use conductor_core::workspace::NewWorkspace;
use conductor_db::{Addition, Creation, Database, Deletion, Reattachment, Renaming, Writing};
use conductor_herdr::{Client, FolderError, with_snapshot};

use crate::app::Candidate;
use crate::contents::first_cwd;

/// What an action needs besides its own arguments.
pub(crate) struct Io<'a, C> {
    pub(crate) herdr: &'a C,
    pub(crate) database: &'a mut Database,
    /// The workspace that the pane shows.
    pub(crate) workspace: &'a HerdrWorkspaceId,
    /// The time that is stored with a change.
    pub(crate) now: Timestamp,
}

/// Creates a bucket with the name `name` in the workspace of the pane.
///
/// # Errors
///
/// Returns the text to show if the name is not valid or is taken, or if
/// Herdr or the database fails.
pub(crate) fn create_bucket(name: &str, io: &mut Io<'_, impl Client>) -> Result<String, String> {
    let name = BucketName::new(name).map_err(|error| format!("Not created: {error}."))?;
    let creation = with_workspace(io, "Not created", |database, workspace, herdr, now| {
        database.create_bucket(workspace, &name, herdr, now)
    })?;
    match creation {
        Creation::Created => Ok(format!("Created the bucket {name}.")),
        Creation::NameTaken => Err(format!(
            "Not created: this workspace already has a bucket named {name}."
        )),
    }
}

/// Brings the archived bucket `bucket` back, as a bucket of the workspace of
/// the pane.
///
/// # Errors
///
/// Returns the text to show if the workspace has a bucket with that name,
/// if the bucket is not archived any more, or if Herdr or the database
/// fails.
pub(crate) fn reattach_bucket(
    bucket: &ArchivedBucket,
    io: &mut Io<'_, impl Client>,
) -> Result<String, String> {
    let reattachment = with_workspace(io, "Not re-attached", |database, workspace, herdr, now| {
        database.reattach_bucket(bucket.id, workspace, herdr, now)
    })?;
    let name = &bucket.name;
    match reattachment {
        Reattachment::Reattached => Ok(format!(
            "Re-attached the bucket {name}. Press a on an agent to add it."
        )),
        Reattachment::NameTaken => Err(format!(
            "Not re-attached: this workspace already has a bucket named {name}. Rename that one first."
        )),
        Reattachment::NotArchived => {
            Err("Not re-attached: the bucket is not archived any more.".to_owned())
        }
    }
}

/// Calls `change` with the workspace of the pane as the database stores it,
/// and with what Herdr has now.
///
/// # Errors
///
/// Returns the text to show: it starts with `refusal` if Herdr reports no
/// folder for the workspace, and else tells how Herdr or the database
/// failed.
fn with_workspace<T>(
    io: &mut Io<'_, impl Client>,
    refusal: &str,
    change: impl FnOnce(
        &mut Database,
        &NewWorkspace<'_>,
        &Snapshot<'_>,
        Timestamp,
    ) -> Result<T, conductor_db::Error>,
) -> Result<T, String> {
    let herdr_error = |error: conductor_herdr::Error| describe(&error);
    let info = io.herdr.workspace_get(io.workspace).map_err(herdr_error)?;
    // Asked only for a workspace without a worktree.
    let panes = match info.worktree_path.as_deref() {
        Some(_) => Vec::new(),
        None => io
            .herdr
            .pane_list(Some(io.workspace))
            .map_err(herdr_error)?,
    };
    let workspace = info
        .to_new_workspace(first_cwd(&panes))
        .map_err(|error| format!("{refusal}: {error}."))?;

    let (database, now) = (&mut *io.database, io.now);
    with_snapshot(io.herdr, |herdr| change(database, &workspace, herdr, now))
        .map_err(herdr_error)?
        .map_err(|error| describe(&error))
}

/// Gives the bucket `bucket` the name `name`.
///
/// # Errors
///
/// Returns the text to show if the name is not valid or is taken, or if the
/// database fails.
pub(crate) fn rename_bucket(
    bucket: BucketId,
    name: &str,
    io: &mut Io<'_, impl Client>,
) -> Result<String, String> {
    let name = BucketName::new(name).map_err(|error| format!("Not renamed: {error}."))?;
    let renaming = io
        .database
        .rename_bucket(bucket, &name)
        .map_err(|error| describe(&error))?;
    match renaming {
        Renaming::Renamed => Ok(format!("Renamed the bucket to {name}.")),
        Renaming::NameTaken => Err(format!(
            "Not renamed: this workspace already has a bucket named {name}."
        )),
        Renaming::NoBucket => Err("Not renamed: the bucket is gone.".to_owned()),
    }
}

/// Deletes `bucket`, which has the name `name`.
///
/// # Errors
///
/// Returns the text to show if the bucket has members or entries, if it is
/// gone, or if the database fails.
pub(crate) fn delete_bucket(
    bucket: BucketId,
    name: &str,
    io: &mut Io<'_, impl Client>,
) -> Result<String, String> {
    match io.database.delete_bucket(bucket) {
        Ok(Deletion::Deleted) => Ok(format!("Deleted the bucket {name}.")),
        Ok(Deletion::InUse) => Err(format!(
            "Not deleted: the bucket {name} has members or entries."
        )),
        Ok(Deletion::NoBucket) => Err("Not deleted: the bucket is gone.".to_owned()),
        Err(error) => Err(describe(&error)),
    }
}

/// Dismisses the archived bucket `bucket`, which has the name `name`: it is
/// not offered again.
///
/// # Errors
///
/// Returns the text to show if the bucket is not archived any more, or if
/// the database fails.
pub(crate) fn dismiss_bucket(
    bucket: BucketId,
    name: &str,
    io: &mut Io<'_, impl Client>,
) -> Result<String, String> {
    match io.database.dismiss_bucket(bucket, io.now) {
        Ok(true) => Ok(format!("Dismissed the archived bucket {name}.")),
        Ok(false) => Err("Not dismissed: the bucket is not archived any more.".to_owned()),
        Err(error) => Err(describe(&error)),
    }
}

/// Removes the final message of the turn `turn`.
///
/// # Errors
///
/// Returns the text to show if the turn has no message any more, or if the
/// database fails.
pub(crate) fn remove_message(turn: TurnId, io: &mut Io<'_, impl Client>) -> Result<String, String> {
    match io.database.remove_message(turn) {
        Ok(true) => Ok("Removed the message of the turn.".to_owned()),
        Ok(false) => Err("Not removed: the turn has no message any more.".to_owned()),
        Err(error) => Err(describe(&error)),
    }
}

/// Makes `agent` a member of `bucket`.
///
/// # Errors
///
/// Returns the text to show if the agent is already a member of a bucket, or
/// if Herdr or the database fails.
pub(crate) fn add_agent(
    agent: &Candidate,
    bucket: &Bucket,
    io: &mut Io<'_, impl Client>,
) -> Result<String, String> {
    let member = agent.member();
    let (database, now) = (&mut *io.database, io.now);
    let addition = with_snapshot(io.herdr, |herdr| {
        database.add_member(bucket.id, &member, herdr, now)
    })
    .map_err(|error| describe(&error))?
    .map_err(|error| describe(&error))?;
    match addition {
        Addition::Added => Ok(format!(
            "Added {} to the bucket {}.",
            agent.label, bucket.name
        )),
        Addition::AlreadyMember => Err("Not added: the agent is already in a bucket.".to_owned()),
        Addition::NoBucket => Err("Not added: the bucket is gone.".to_owned()),
    }
}

/// Makes `agent` a member of the bucket with the name `name` in the
/// workspace of the pane.
///
/// # Errors
///
/// Returns the text to show if the workspace has no bucket with that name,
/// or as [`add_agent`] does.
pub(crate) fn add_agent_to_named(
    agent: &Candidate,
    name: &str,
    io: &mut Io<'_, impl Client>,
) -> Result<String, String> {
    let gone = || "Not added: the bucket is gone.".to_owned();
    // The name as it is stored.
    let name = BucketName::new(name).map_err(|_| gone())?;
    let buckets = io.database.buckets().map_err(|error| describe(&error))?;
    let bucket = buckets
        .iter()
        .find(|bucket| {
            bucket.workspace.as_ref() == Some(io.workspace) && bucket.name == name.as_str()
        })
        .ok_or_else(gone)?;
    add_agent(agent, bucket, io)
}

/// Stores a `doc` entry of the user in `bucket`. With `replaces`, that entry
/// is closed.
///
/// `values` are the texts of the form, in the order of
/// [`DocField::ALL`](crate::app::DocField::ALL). The document is named from
/// `folder`, the folder of the workspace, or by its full path. The scope is
/// `*` or paths from the root of the repository, separated by commas.
///
/// # Errors
///
/// Returns the text to show if a value breaks a rule, if the document is no
/// file, if the bucket or the replaced entry is gone, or if the database
/// fails.
pub(crate) fn write_doc(
    bucket: BucketId,
    replaces: Option<EntryId>,
    values: &[String; 4],
    folder: Option<&Path>,
    io: &mut Io<'_, impl Client>,
) -> Result<String, String> {
    fn refusal(reason: &dyn fmt::Display) -> String {
        format!("Not stored: {reason}.")
    }
    let [document, title, statement, scope] = values;
    let folder = folder.ok_or_else(|| refusal(&FolderError::Missing))?;

    let repository =
        Repository::containing(folder, |folder| folder.join(Repository::GIT_ENTRY).exists());
    let scope = repository
        .scope(scope.split(','), repository.root())
        .map_err(|error| refusal(&error))?;
    let document = document.trim();
    let document = (!document.is_empty()).then(|| normalize(&folder.join(document)));
    if let Some(path) = &document
        && !path.is_file()
    {
        return Err(format!(
            "Not stored: there is no file at {}.",
            path.display()
        ));
    }
    let entry = NewEntry::new(
        EntryKind::Doc,
        title,
        statement,
        scope,
        None,
        document.as_deref(),
    )
    .map_err(|error| refusal(&error))?;

    let writing = io
        .database
        .write_user_entry(bucket, &entry, replaces, io.now)
        .map_err(|error| describe(&error))?;
    match (writing, replaces) {
        (Writing::Stored(id), Some(replaced)) => Ok(format!(
            "Stored the doc entry {id}. It replaces the entry {replaced}."
        )),
        (Writing::Stored(id), None) => Ok(format!("Stored the doc entry {id}.")),
        (Writing::NoBucket, _) => Err("Not stored: the bucket is gone.".to_owned()),
        (Writing::NoSuchEntry(replaced), _) => Err(format!(
            "Not stored: the entry {replaced} is not in this bucket."
        )),
        (Writing::AlreadyClosed(replaced), _) => Err(format!(
            "Not stored: the entry {replaced} is closed already."
        )),
    }
}
