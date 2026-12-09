//! The command that brings the database in line with Herdr.

use conductor_core::time::Timestamp;
use conductor_db::Database;
use conductor_herdr::{Client, with_snapshot};

/// Asks Herdr for all its panes and workspaces and brings the stored
/// workspaces and members in line with them ([`Database::reconcile`]).
///
/// # Errors
///
/// Returns an [`Error`] if Herdr cannot be asked or if the database reports
/// an error.
pub fn run(client: &impl Client, database: &mut Database, now: Timestamp) -> Result<(), Error> {
    Ok(with_snapshot(client, |herdr| {
        database.reconcile(herdr, now)
    })??)
}

/// Error of the reconcile command.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Herdr could not be asked, or answered with an error.
    #[error("cannot ask Herdr")]
    Herdr(#[from] conductor_herdr::Error),
    /// The database reported an error.
    #[error("cannot use the database")]
    Database(#[from] conductor_db::Error),
}
