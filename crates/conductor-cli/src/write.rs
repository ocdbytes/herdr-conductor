//! The command with which an agent writes an entry into its bucket.

use std::path::{Path, PathBuf};

use conductor_core::claim::ClaimTime;
use conductor_core::entry::{EntryError, EntryId, EntryKind, NewEntry, ScopeError};
use conductor_core::member::Caller;
use conductor_core::repository::{Repository, normalize};
use conductor_core::time::Timestamp;
use conductor_db::{Database, Writing};

/// The arguments of `herdr-conductor write`.
#[derive(Debug, clap::Args)]
pub struct WriteArgs {
    /// What the entry is: decision, finding, claim, open or doc.
    kind: EntryKind,
    #[arg(long, help = format!(
        "One line that tells what the entry is about, up to {} characters",
        NewEntry::MAX_TITLE_CHARS
    ))]
    title: String,
    /// A path that the entry applies to, or `*` for the whole bucket. A path
    /// can have `*` in it. Give the option once for each path.
    #[arg(long, required = true)]
    scope: Vec<String>,
    #[arg(long, help = format!(
        "Why, in one line of up to {} characters. A decision needs it",
        NewEntry::MAX_REASON_CHARS
    ))]
    reason: Option<String>,
    /// The document that a doc entry is about.
    #[arg(long)]
    path: Option<PathBuf>,
    /// The ID of an entry that this one corrects. That entry is closed.
    #[arg(long)]
    replaces: Option<EntryId>,
    #[arg(long = "for", value_name = "TIME", help = format!(
        "For a claim: the time after which it ends if the turn does not end before, such as \
         45m or 2h. From {} to {}; {} without the option",
        ClaimTime::MIN,
        ClaimTime::MAX,
        ClaimTime::DEFAULT
    ))]
    lasts: Option<ClaimTime>,
    #[arg(help = format!(
        "The content of the entry: up to {} characters, or {} for a decision, which has the \
         exact contract here",
        NewEntry::MAX_STATEMENT_CHARS,
        NewEntry::MAX_DECISION_STATEMENT_CHARS
    ))]
    statement: String,
}

/// Checks the entry that `args` describe and stores it in the bucket of
/// `caller`. Returns the ID of the new entry.
///
/// `cwd` is the folder that the agent runs the command in. Scope paths are
/// read relative to it and stored relative to the root of the repository.
/// Herdr is not asked: the sandbox of an agent can keep its shell tool away
/// from the socket of Herdr.
///
/// # Errors
///
/// Returns an [`Error`] if the caller is not in a bucket, if the entry
/// breaks a rule, if the document or the entry to replace does not exist, or
/// if the database reports an error.
pub fn run(
    args: &WriteArgs,
    caller: &Caller<'_>,
    cwd: &Path,
    database: &mut Database,
    now: Timestamp,
) -> Result<EntryId, Error> {
    let repository =
        Repository::containing(cwd, |folder| folder.join(Repository::GIT_ENTRY).exists());
    let scope = repository
        .scope(&args.scope, cwd)
        .map_err(|source| Error::Scope {
            root: repository.root().to_path_buf(),
            source,
        })?;
    let doc_path = args.path.as_ref().map(|path| normalize(&cwd.join(path)));
    if let Some(path) = &doc_path
        && !path.is_file()
    {
        return Err(Error::NoDocument(path.clone()));
    }
    let entry = NewEntry::new(
        args.kind,
        &args.title,
        &args.statement,
        scope,
        args.reason.as_deref(),
        doc_path.as_deref(),
    )?;
    let entry = match args.lasts {
        Some(time) => entry.lasting(time)?,
        None => entry,
    };

    match database.write_entry(caller, &entry, args.replaces, now)? {
        Writing::Stored(id) => Ok(id),
        Writing::NoBucket => Err(Error::NotMember),
        Writing::NoSuchEntry(replaced) => Err(Error::NoSuchEntry(replaced)),
        Writing::AlreadyClosed(replaced) => Err(Error::AlreadyClosed(replaced)),
    }
}

/// Error of `herdr-conductor write`. Its message is one line for the agent.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The agent that runs the command is not a member of a bucket.
    #[error("this agent is not in a bucket")]
    NotMember,
    /// The scope is not valid for the repository with this root.
    #[error("the scope is not valid for the repository at {}", .root.display())]
    Scope {
        /// The root of the repository.
        root: PathBuf,
        /// What is wrong with the scope.
        source: ScopeError,
    },
    /// The entry breaks a rule.
    #[error("the entry is not valid")]
    Entry(#[from] EntryError),
    /// There is no file at the path of the document.
    #[error("there is no file at {}", .0.display())]
    NoDocument(PathBuf),
    /// The entry to replace is not in the bucket of the agent.
    #[error("entry {0} is not in the bucket of this agent")]
    NoSuchEntry(EntryId),
    /// The entry to replace is closed already.
    #[error("entry {0} is closed already")]
    AlreadyClosed(EntryId),
    /// The database reported an error.
    #[error("cannot use the database")]
    Database(#[from] conductor_db::Error),
}
