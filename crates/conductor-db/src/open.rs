//! Opening a database file and creating its schema.

use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io, thread};

use rusqlite::{Connection, ErrorCode, TransactionBehavior};

use crate::Database;
use crate::error::{Error, sqlite};

/// Statements that create the schema in an empty database.
const SCHEMA: &str = include_str!("../schema.sql");

/// Version of [`SCHEMA`], stored in `user_version`. Version 0 is no schema.
///
/// The schema of version 1 is frozen: a change of `schema.sql` needs a new
/// version here, and code in [`Database::open`] that upgrades a file of an
/// older version. A test of the crate fails if the file changes.
// ponytail: no upgrade code yet, because there is one version. A file with
// another version is refused.
pub(crate) const SCHEMA_VERSION: i64 = 1;

/// Mode of a new database file: only its user can read and write it. A
/// stored message of an agent can have a secret.
const PRIVATE: u32 = 0o600;

/// Time a statement waits for a lock that another connection holds.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// Pause between two attempts to create the schema.
const RETRY_PAUSE: Duration = Duration::from_millis(10);

impl Database {
    /// Opens the database file at `path`.
    ///
    /// Creates a missing file and its folder, and the schema in an empty
    /// file. Only the user can read and write a file that is created here.
    /// Several processes can open one file at the same time.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the folder or the file cannot be created, if
    /// SQLite cannot open or prepare the file, or if the schema version is
    /// unknown.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|source| Error::CreateDir {
                path: folder.to_path_buf(),
                source,
            })?;
        }
        create_private(path).map_err(|source| Error::CreateFile {
            path: path.to_path_buf(),
            source,
        })?;
        let mut connection = Connection::open(path).map_err(sqlite)?;
        // First, so that every later statement waits for a lock.
        connection.busy_timeout(BUSY_TIMEOUT).map_err(sqlite)?;
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(sqlite)?;
        // A removed message is overwritten with zeros, not only set free
        // (https://www.sqlite.org/pragma.html#pragma_secure_delete).
        connection
            .pragma_update(None, "secure_delete", true)
            .map_err(sqlite)?;

        if user_version(&connection).map_err(sqlite)? == 0 {
            create_schema(&mut connection)?;
        }
        match user_version(&connection).map_err(sqlite)? {
            SCHEMA_VERSION => Ok(Self { connection }),
            found => Err(Error::UnknownSchemaVersion { found }),
        }
    }
}

/// Creates the file at `path` with the mode [`PRIVATE`], if it is missing.
/// SQLite gives the files that it creates next to it the mode of this file.
fn create_private(path: &Path) -> io::Result<()> {
    let created = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PRIVATE)
        .open(path);
    match created {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

fn user_version(connection: &Connection) -> rusqlite::Result<i64> {
    connection.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// Creates the schema in a new file, and tries again while SQLite is busy.
///
/// SQLite reports "busy" at once, without waiting, when waiting would be a
/// deadlock ([`sqlite3_busy_handler`][busy]).
///
/// [busy]: https://www.sqlite.org/c3ref/busy_handler.html
fn create_schema(connection: &mut Connection) -> Result<(), Error> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    loop {
        match try_create_schema(connection) {
            Err(error)
                if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
                    && Instant::now() < deadline =>
            {
                thread::sleep(RETRY_PAUSE);
            }
            result => return result.map_err(sqlite),
        }
    }
}

/// Makes one attempt of [`create_schema`]. A failed attempt changes nothing.
fn try_create_schema(connection: &mut Connection) -> rusqlite::Result<()> {
    // WAL: readers go on during a write. It cannot be set inside a transaction.
    connection.pragma_update(None, "journal_mode", "WAL")?;

    // `Immediate`: a concurrent open waits here until the schema is committed.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // The other process may have created the schema while this one waited.
    if user_version(&transaction)? == 0 {
        transaction.execute_batch(SCHEMA)?;
        transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    transaction.commit()
}
