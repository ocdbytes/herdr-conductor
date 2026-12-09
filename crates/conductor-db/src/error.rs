//! The error type of the crate.

use std::error::Error as StdError;
use std::io;
use std::path::PathBuf;

use crate::open::SCHEMA_VERSION;

/// Error returned by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The folder for the database file could not be created.
    #[error("cannot create the folder {}", .path.display())]
    CreateDir {
        /// The folder that was to be created.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The database file could not be created.
    #[error("cannot create the database file {}", .path.display())]
    CreateFile {
        /// The file that was to be created.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// SQLite reported an error.
    #[error("the database reported an error")]
    Sqlite(#[source] Box<dyn StdError + Send + Sync>),
    /// The file has a schema version that this program does not know: a newer
    /// version wrote it, or it is not a herdr-conductor database.
    #[error("the database has schema version {found}, this program knows {SCHEMA_VERSION}")]
    UnknownSchemaVersion {
        /// The `user_version` of the file.
        found: i64,
    },
}

pub(crate) fn sqlite(error: rusqlite::Error) -> Error {
    Error::Sqlite(Box::new(error))
}
