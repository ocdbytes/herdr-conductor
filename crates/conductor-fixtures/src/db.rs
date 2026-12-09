//! A database for tests.

use std::io;
use std::path::{Path, PathBuf};

use conductor_core::agent::AgentKind;
use conductor_core::bucket::{BucketId, BucketName};
use conductor_core::entry::{EntryId, EntryKind, NewEntry, Scope};
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::{Caller, NewMember};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_db::{Database, Writing};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

use crate::herdr::with_snapshot;
use crate::temp::TempDir;

/// A database with the schema, in a temporary folder. The folder is removed
/// when the value is dropped.
#[derive(Debug)]
pub struct TempDatabase {
    database: Database,
    file: PathBuf,
    _dir: TempDir,
}

impl TempDatabase {
    /// Creates a database in a new folder, as [`Database::open`] creates it.
    ///
    /// # Errors
    ///
    /// Returns an error if the folder or the database cannot be created.
    pub fn new() -> io::Result<Self> {
        let dir = TempDir::new()?;
        let file = dir.path().join("conductor.db");
        let database = Database::open(&file).map_err(io::Error::other)?;
        Ok(Self {
            database,
            file,
            _dir: dir,
        })
    }

    /// Returns the path of the database file.
    pub fn path(&self) -> &Path {
        &self.file
    }

    /// Returns the database, for the calls of a test that only read.
    pub fn database(&self) -> &Database {
        &self.database
    }

    /// Returns the database, for the calls of a test.
    pub fn database_mut(&mut self) -> &mut Database {
        &mut self.database
    }

    /// Returns the rows of the query `sql`, as [`rows`] reads them.
    ///
    /// # Errors
    ///
    /// Returns an error if SQLite does not accept `sql`.
    pub fn rows(&self, sql: &str) -> io::Result<Vec<String>> {
        rows(&self.file, sql)
    }
}

/// Returns the rows of the query `sql` on the database `file`, each as its
/// columns joined with `|`. A column without a value is written `NULL`.
///
/// Reads with a connection of its own, as another process does.
///
/// # Errors
///
/// Returns an error if the file cannot be opened, or if SQLite does not
/// accept `sql`.
pub fn rows(file: &Path, sql: &str) -> io::Result<Vec<String>> {
    let connection = Connection::open(file).map_err(io::Error::other)?;
    let mut statement = connection.prepare(sql).map_err(io::Error::other)?;
    let columns = statement.column_count();
    let rows = statement
        .query_map([], |row| {
            let values = (0..columns)
                .map(|column| {
                    Ok(match row.get_ref(column)? {
                        ValueRef::Null => "NULL".to_owned(),
                        ValueRef::Integer(value) => value.to_string(),
                        ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
                        other => format!("{other:?}"),
                    })
                })
                .collect::<rusqlite::Result<Vec<String>>>()?;
            Ok(values.join("|"))
        })
        .map_err(io::Error::other)?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(io::Error::other)
}

/// The panes that Herdr is taken to have in [`add_member`], each with its
/// terminal.
const LIVE_PANES: [(&str, &str); 4] = [
    ("w1:p1", "term-of-w1:p1"),
    ("w1:p2", "term-of-w1:p2"),
    ("w2:p1", "term-of-w2:p1"),
    ("w2:p2", "term-of-w2:p2"),
];

/// Adds a Claude Code agent to the bucket `name` of `workspace`, at time 1,
/// and returns the ID of the bucket.
///
/// Creates the bucket if it is missing. Herdr is taken to have the
/// workspaces `w1` and `w2`, each with the panes `p1` and `p2`. The terminal
/// of a pane is `term-of-<pane>`.
///
/// # Errors
///
/// Returns an error if a name or an ID is not valid, or if the database
/// reports an error.
pub fn add_member(
    database: &mut Database,
    workspace: &str,
    name: &str,
    pane: &str,
    session: &str,
) -> io::Result<BucketId> {
    let workspace = HerdrWorkspaceId::new(workspace).map_err(io::Error::other)?;
    let pane = PaneId::new(pane).map_err(io::Error::other)?;
    let terminal = TerminalId::new(format!("term-of-{pane}")).map_err(io::Error::other)?;
    let session = SessionId::new(session).map_err(io::Error::other)?;
    let bucket_name = BucketName::new(name).map_err(io::Error::other)?;
    let now = Timestamp::from_unix_millis(1);

    with_snapshot(&LIVE_PANES, &["w1", "w2"], |herdr| {
        // Result unused: the bucket exists after the call either way.
        database
            .create_bucket(
                &NewWorkspace::new(&workspace, "/repo", "my project"),
                &bucket_name,
                herdr,
                now,
            )
            .map_err(io::Error::other)?;
        let bucket = database
            .buckets()
            .map_err(io::Error::other)?
            .iter()
            .find(|bucket| bucket.name() == name && bucket.workspace() == Some(&workspace))
            .map(conductor_core::bucket::Bucket::id)
            .ok_or_else(|| io::Error::other(format!("no bucket `{name}` in {workspace}")))?;
        database
            .add_member(
                bucket,
                &NewMember::new(&pane, &terminal, Some(&session), AgentKind::Claude),
                herdr,
                now,
            )
            .map_err(io::Error::other)?;
        Ok(bucket)
    })
}

/// Creates a database with two buckets, each made with [`add_member`]:
///
/// | Bucket | Workspace | Member | Pane | Session |
/// |---|---|---|---|---|
/// | `backend` | `w1` | 1 | `w1:p1` | `a` |
/// | `backend` | `w1` | 2 | `w1:p2` | `b` |
/// | `frontend` | `w2` | 3 | `w2:p1` | `c` |
///
/// # Errors
///
/// Returns an error if the database cannot be created or reports an error.
pub fn two_buckets() -> io::Result<TempDatabase> {
    let mut db = TempDatabase::new()?;
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a")?;
    add_member(db.database_mut(), "w1", "backend", "w1:p2", "b")?;
    add_member(db.database_mut(), "w2", "frontend", "w2:p1", "c")?;
    Ok(db)
}

/// Returns a finding for the whole bucket with the title `title` and the
/// statement `the statement`.
///
/// # Panics
///
/// Panics if `title` is not a valid title.
#[track_caller]
pub fn finding(title: &str) -> NewEntry {
    NewEntry::new(
        EntryKind::Finding,
        title,
        "the statement",
        Scope::whole_bucket(),
        None,
        None,
    )
    .expect("the test gives a valid title")
}

/// Writes `entry` at time `at`, as the member with the session `session`.
/// `replaces` is the ID of an entry that `entry` corrects.
///
/// # Errors
///
/// Returns an error if `session` is not valid, or if the database reports an
/// error.
pub fn write_entry(
    database: &mut Database,
    session: &str,
    entry: &NewEntry,
    replaces: Option<i64>,
    at: i64,
) -> io::Result<Writing> {
    let session = SessionId::new(session).map_err(io::Error::other)?;
    database
        .write_entry(
            &Caller::new(Some(&session), None),
            entry,
            replaces.map(EntryId::from_row_id),
            Timestamp::from_unix_millis(at),
        )
        .map_err(io::Error::other)
}

/// Writes a finding for `scope` at time 10, as the member with the session
/// `session`. `replaces` is the ID of an entry that the finding corrects.
///
/// # Errors
///
/// Returns an error if `session` or `scope` is not valid, or if the database
/// reports an error.
pub fn write_finding(
    database: &mut Database,
    session: &str,
    scope: &str,
    replaces: Option<i64>,
) -> io::Result<Writing> {
    let finding = NewEntry::new(
        EntryKind::Finding,
        "a title",
        "the statement",
        Scope::new([scope]).map_err(io::Error::other)?,
        None,
        None,
    )
    .map_err(io::Error::other)?;
    write_entry(database, session, &finding, replaces, 10)
}
