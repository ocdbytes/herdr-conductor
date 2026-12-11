//! What an agent gives to its hooks, and what a hook answers.
//!
//! The types have the fields that herdr-conductor uses, and no form of an
//! agent: the [`Harness`](crate::agent::Harness) of each kind reads them from
//! the text of its agent, and writes the answer in the form of its agent.

use std::error::Error;

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::id::{IdError, SessionId};

/// Input of the hook that runs when an agent session starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStart {
    session_id: SessionId,
    cwd: PathBuf,
    source: Source,
    subagent: bool,
}

/// How an agent session started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Source {
    /// A new session in a new agent process.
    Startup,
    /// An earlier session was opened again.
    Resume,
    /// The user cleared the conversation. The session is a new one.
    Clear,
    /// The conversation was compacted. The session stays the same.
    Compact,
    /// A new session that starts as a copy of another one.
    Fork,
    /// A way that this program does not know, or none given.
    Other,
}

impl SessionStart {
    /// Describes the start of the session `session_id` in the working
    /// directory `cwd`. `subagent` tells whether the hook ran inside a
    /// subagent.
    pub(crate) fn new(session_id: SessionId, cwd: PathBuf, source: Source, subagent: bool) -> Self {
        Self {
            session_id,
            cwd,
            source,
            subagent,
        }
    }

    /// Returns how the session started.
    pub fn source(&self) -> Source {
        self.source
    }

    /// Tells whether the hook ran inside a subagent.
    pub fn is_subagent(&self) -> bool {
        self.subagent
    }

    /// Returns the agent's own ID of the session.
    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    /// Returns the working directory of the agent.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }
}

/// Input of the hook that runs before an agent uses a tool, as
/// [`Harness::tool_use`](crate::agent::Harness::tool_use) reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUse {
    session_id: SessionId,
    agent_id: Option<String>,
    accesses: Vec<Access>,
}

/// What a tool call does to a file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Access {
    /// The tool reads the file with this absolute path.
    Read(PathBuf),
    /// The tool creates or changes the file with this absolute path.
    Change(PathBuf),
}

impl Access {
    /// Returns the absolute path of the file.
    pub fn path(&self) -> &Path {
        match self {
            Self::Read(path) | Self::Change(path) => path,
        }
    }

    /// Tells whether the tool creates or changes the file.
    pub fn is_change(&self) -> bool {
        matches!(self, Self::Change(_))
    }
}

impl ToolUse {
    /// Describes a tool call in the session `session_id`. `agent_id` is the
    /// ID of the subagent that uses the tool; an empty ID is none.
    /// `accesses` are the files that the tool reads or changes.
    pub(crate) fn new(
        session_id: SessionId,
        agent_id: Option<String>,
        accesses: Vec<Access>,
    ) -> Self {
        Self {
            session_id,
            agent_id: agent_id.filter(|id| !id.is_empty()),
            accesses,
        }
    }

    /// Returns the agent's own ID of the session. In a subagent it is the
    /// session of the conversation that started the subagent.
    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    /// Returns the ID of the subagent that uses the tool, if one does.
    pub fn agent_id(&self) -> Option<&str> {
        self.agent_id.as_deref()
    }

    /// Returns the files that the tool reads or changes. There is none for
    /// a tool that does neither, or that this program does not know.
    pub fn accesses(&self) -> &[Access] {
        &self.accesses
    }
}

/// Input of the hook that runs when an agent ends a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnEnd {
    session_id: SessionId,
    message: String,
}

impl TurnEnd {
    /// Describes the end of a turn of the session `session_id`. `message`
    /// is the final message of the turn, empty if the agent gave none.
    pub(crate) fn new(session_id: SessionId, message: String) -> Self {
        Self {
            session_id,
            message,
        }
    }

    /// Returns the agent's own ID of the session.
    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    /// Returns the final message of the turn, as the agent wrote it. It is
    /// empty if the agent gave none.
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// The most text that an agent gives to its model in full from one hook, and
/// how the agent counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputLimit {
    max: usize,
    unit: Unit,
}

/// The unit in which an agent counts the text of a hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Utf16,
    Bytes,
}

impl OutputLimit {
    /// Returns a limit of `max` UTF-16 code units.
    pub const fn utf16_units(max: usize) -> Self {
        Self {
            max,
            unit: Unit::Utf16,
        }
    }

    /// Returns a limit of `max` bytes of UTF-8.
    pub const fn bytes(max: usize) -> Self {
        Self {
            max,
            unit: Unit::Bytes,
        }
    }

    /// Returns the most text, in the unit of the limit.
    pub fn max(&self) -> usize {
        self.max
    }

    /// Returns the size of `text` in the unit of the limit.
    pub fn size_of(&self, text: &str) -> usize {
        match self.unit {
            Unit::Utf16 => text.encode_utf16().count(),
            Unit::Bytes => text.len(),
        }
    }

    /// Returns the room that is left after `text`.
    pub(crate) fn room_after(&self, text: &str) -> usize {
        self.max.saturating_sub(self.size_of(text))
    }

    /// Returns the limit for the text that follows `text`.
    #[must_use]
    pub(crate) fn after(self, text: &str) -> Self {
        self.less(self.size_of(text))
    }

    /// Returns the limit with `size` less room.
    #[must_use]
    pub(crate) fn less(self, size: usize) -> Self {
        Self {
            max: self.max.saturating_sub(size),
            ..self
        }
    }
}

/// What the pre-tool hook answers to the agent.
/// [`Harness::tool_answer`](crate::agent::Harness::tool_answer) turns it into
/// the text that the hook prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ToolAnswer<'a> {
    /// The tool runs, and the model gets this text with its result.
    Inform(&'a str),
    /// The tool does not run, and the model gets this text as the reason.
    Deny(&'a str),
}

/// Error for hook input that cannot be used.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum HookInputError {
    /// The text is not JSON, or a field is missing or has the wrong type.
    #[error("the hook input is not the expected JSON")]
    Json(#[source] Box<dyn Error + Send + Sync>),
    /// The session ID is not a valid ID.
    #[error("the session ID in the hook input is not valid")]
    SessionId(#[from] IdError),
}

/// Reads a value from `json`, the text that an agent wrote to a hook.
///
/// # Errors
///
/// Returns [`HookInputError::Json`] if `json` is not JSON, or if a field is
/// missing or has the wrong type.
pub(crate) fn read_json<'a, T: Deserialize<'a>>(json: &'a str) -> Result<T, HookInputError> {
    serde_json::from_str(json).map_err(|error| HookInputError::Json(Box::new(error)))
}
