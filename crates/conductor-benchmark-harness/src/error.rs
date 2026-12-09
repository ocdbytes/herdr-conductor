//! The error type of the crate.

use std::io;
use std::path::{Path, PathBuf};

/// Error of the harness itself. A run of an agent that fails is no error:
/// it is a result.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A file or a folder cannot be read or written.
    #[error("cannot {action} {}", path.display())]
    File {
        /// What was tried, as a verb.
        action: &'static str,
        /// The file or the folder.
        path: PathBuf,
        /// The cause.
        #[source]
        source: io::Error,
    },
    /// A program cannot be started.
    #[error("cannot run `{program}`; it has to be on PATH")]
    Spawn {
        /// The name of the program.
        program: String,
        /// The cause.
        #[source]
        source: io::Error,
    },
    /// A `herdr` command failed.
    #[error("`herdr {arguments}` failed: {message}")]
    Herdr {
        /// The arguments of the command.
        arguments: String,
        /// What the command printed.
        message: String,
    },
    /// Something that the runs need is missing, or did not happen in time.
    #[error("{0}")]
    Setup(String),
    /// The database reported an error.
    #[error("the database reported an error")]
    Database(#[from] conductor_db::Error),
    /// Herdr cannot be asked over its socket.
    #[error("cannot ask Herdr")]
    Client(#[from] conductor_herdr::Error),
}

impl Error {
    /// Returns the conversion of an I/O error for the `action` on `path`.
    pub(crate) fn file(action: &'static str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::File {
            action,
            path,
            source,
        }
    }
}
