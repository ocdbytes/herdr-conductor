//! Buckets: the named sets of entries that agents share.

use std::fmt;

use crate::id::HerdrWorkspaceId;
use crate::member::Member;
use crate::time::Timestamp;

/// The ID of a bucket in the database of one Herdr session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BucketId(i64);

impl BucketId {
    /// Wraps the row ID that the database has for the bucket.
    pub const fn from_row_id(id: i64) -> Self {
        Self(id)
    }

    /// Returns the row ID that the database has for the bucket.
    pub const fn as_row_id(self) -> i64 {
        self.0
    }
}

/// The name of a bucket, as a user gives it: one short line, without the
/// spaces around it.
///
/// # Examples
///
/// ```
/// use conductor_core::bucket::{BucketName, BucketNameError};
///
/// assert_eq!(BucketName::new("  backend ")?.as_str(), "backend");
/// assert_eq!(BucketName::new("   "), Err(BucketNameError::Empty));
/// # Ok::<(), BucketNameError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BucketName(String);

impl BucketName {
    /// Longest name, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Checks `name` and returns it without the spaces around it.
    ///
    /// # Errors
    ///
    /// Returns a [`BucketNameError`] if the trimmed name is empty, has more
    /// than [`BucketName::MAX_CHARS`] characters, or has a control character.
    pub fn new(name: &str) -> Result<Self, BucketNameError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(BucketNameError::Empty);
        }
        if name.chars().count() > Self::MAX_CHARS {
            return Err(BucketNameError::TooLong);
        }
        if name.chars().any(char::is_control) {
            return Err(BucketNameError::ControlChar);
        }
        Ok(Self(name.to_owned()))
    }

    /// Returns the name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BucketName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The reason a text was rejected as the name of a bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BucketNameError {
    /// The name is empty, or has only spaces.
    #[error("the name is empty")]
    Empty,
    /// The name has more than [`BucketName::MAX_CHARS`] characters.
    #[error("the name is longer than {} characters", BucketName::MAX_CHARS)]
    TooLong,
    /// The name has a control character, such as a line break.
    #[error("the name has a control character")]
    ControlChar,
}

/// A bucket with its members, as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bucket {
    id: BucketId,
    name: String,
    workspace: Option<HerdrWorkspaceId>,
    members: Vec<Member>,
}

impl Bucket {
    /// Describes the bucket `id` with its name and its members.
    ///
    /// `workspace` is the ID that Herdr has for the workspace of the bucket,
    /// or `None` once that workspace is closed.
    pub fn new(
        id: BucketId,
        name: impl Into<String>,
        workspace: Option<HerdrWorkspaceId>,
        members: Vec<Member>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            workspace,
            members,
        }
    }

    /// Returns the ID of the bucket.
    pub fn id(&self) -> BucketId {
        self.id
    }

    /// Returns the name of the bucket. It is unique in its workspace only.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the ID that Herdr has for the workspace of the bucket, or
    /// `None` if that workspace is closed.
    pub fn workspace(&self) -> Option<&HerdrWorkspaceId> {
        self.workspace.as_ref()
    }

    /// Returns the members of the bucket.
    pub fn members(&self) -> &[Member] {
        &self.members
    }
}

/// A bucket of a closed workspace. It can be re-attached to a workspace
/// that is open in the same folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedBucket {
    id: BucketId,
    name: String,
    entries: usize,
    closed_at: Timestamp,
}

impl ArchivedBucket {
    /// Describes the bucket `id` with its name, the number of its open
    /// entries, and the time at which its workspace was closed.
    pub fn new(
        id: BucketId,
        name: impl Into<String>,
        entries: usize,
        closed_at: Timestamp,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            entries,
            closed_at,
        }
    }

    /// Returns the ID of the bucket.
    pub fn id(&self) -> BucketId {
        self.id
    }

    /// Returns the name of the bucket.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the number of open entries of the bucket.
    pub fn entries(&self) -> usize {
        self.entries
    }

    /// Returns the time at which the workspace of the bucket was closed.
    pub fn closed_at(&self) -> Timestamp {
        self.closed_at
    }
}
