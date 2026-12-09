//! SQLite storage for herdr-conductor. All SQL lives in this crate.
//!
//! There is one database file per Herdr session: [`database_path`] names it
//! and [`Database::open`] opens it. [`session_database_path`] names it from
//! the environment of the process.
//!
//! # Examples
//!
//! ```no_run
//! use std::path::Path;
//!
//! use conductor_db::{Database, database_path, state_dir};
//!
//! let folder = state_dir(None, Path::new("/home/me"));
//! // The processes of a Herdr pane find the socket in `HERDR_SOCKET_PATH`.
//! let file = database_path(&folder, Path::new("/path/to/herdr.sock"));
//! let database = Database::open(file)?;
//! # Ok::<(), conductor_db::Error>(())
//! ```

mod bucket;
mod claim;
mod delivery;
mod entry;
mod error;
mod member;
mod open;
mod path;
mod report;
mod session;
mod turn;
mod workspace;

use rusqlite::{Connection, TransactionBehavior};

pub use crate::bucket::{Addition, Creation, Deletion, Reattachment, Renaming};
pub use conductor_core::delivery::Form;

pub use crate::delivery::{Fetching, Listing};
pub use crate::entry::Writing;
pub use crate::error::Error;
use crate::error::sqlite;
pub use crate::path::{database_path, session_database_path, state_dir};
pub use crate::session::Membership;

/// An open database of one Herdr session.
#[derive(Debug)]
pub struct Database {
    connection: Connection,
}

impl Database {
    /// Runs `work` in one write transaction and commits it. If `work` fails,
    /// nothing is written.
    ///
    /// The transaction is `Immediate`: it takes the write lock before `work`
    /// reads, so what `work` reads is still true when it writes.
    fn write<T>(
        &mut self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, Error> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sqlite)?;
        let value = work(&transaction).map_err(sqlite)?;
        transaction.commit().map_err(sqlite)?;
        Ok(value)
    }

    /// Runs `work`, which only reads.
    fn read<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, Error> {
        work(&self.connection).map_err(sqlite)
    }
}
