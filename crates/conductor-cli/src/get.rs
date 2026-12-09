//! The command with which an agent reads the entries of its bucket.

use conductor_core::entry::{EntryId, title_lines};
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_db::{Database, Fetching, Listing};

/// Returns what `herdr-conductor get` prints for `caller`.
///
/// With `entry` it is that entry in full. Without, it is the list of the
/// open entries of the bucket ([`title_lines`]). The database records what
/// the caller has seen. Herdr is not asked, as in
/// [`write::run`](crate::write::run).
///
/// # Errors
///
/// Returns an [`Error`] if the caller is not in a bucket, if the entry is
/// not in its bucket, or if the database reports an error.
pub fn run(
    entry: Option<EntryId>,
    caller: &Caller<'_>,
    database: &mut Database,
    now: Timestamp,
) -> Result<String, Error> {
    let Some(id) = entry else {
        return match database.list_entries(caller, now)? {
            Listing::Entries(entries) if entries.is_empty() => {
                Ok("no entries in this bucket\n".to_owned())
            }
            Listing::Entries(entries) => Ok(title_lines(&entries)
                .iter()
                .map(|line| format!("{line}\n"))
                .collect()),
            Listing::NotMember => Err(Error::NotMember),
        };
    };
    match database.fetch_entry(caller, id, now)? {
        Fetching::Found(entry) => Ok(entry.full_text()),
        Fetching::NoSuchEntry => Err(Error::NoSuchEntry(id)),
        Fetching::NotMember => Err(Error::NotMember),
    }
}

/// Error of `herdr-conductor get`. Its message is one line.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The agent that runs the command is not a member of a bucket.
    #[error("this agent is not in a bucket")]
    NotMember,
    /// The entry is not in the bucket of the agent.
    #[error("entry {0} is not in the bucket of this agent")]
    NoSuchEntry(EntryId),
    /// The database reported an error.
    #[error("cannot use the database")]
    Database(#[from] conductor_db::Error),
}
