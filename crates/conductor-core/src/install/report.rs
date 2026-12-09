//! The report of `herdr-conductor install --report`: what the install
//! changes, part by part, as one line of JSON that a program reads.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What an install or an uninstall changes, or has changed: its parts, the
/// key of the pane, and notes for the user.
///
/// The command prints it with `--report` as one line of JSON, and the pane
/// reads it. The JSON object has the fields of this type:
///
/// ```json
/// {"is_done": false,
///  "parts": [{"name": "Program", "state": "ready", "files": [
///    {"path": "/home/me/.local/bin/herdr-conductor",
///     "summary": "add the program", "lines": ["a copy of ..."]}]}],
///  "key": {"added": "prefix+shift+c"},
///  "key_file": {"path": "...", "summary": "add 1 key", "lines": ["..."]},
///  "notes": []}
/// ```
///
/// The state of a part is `"ready"`, `{"todo": text}` or
/// `{"left_out": reason}`. The key is `"no_key"`, `{"added": key}`,
/// `{"kept": {"key": .., "file": ..}}` or
/// `{"refused": {"reason": .., "free": [..]}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    is_done: bool,
    parts: Vec<Part>,
    key: KeyState,
    key_file: Option<FileChange>,
    notes: Vec<String>,
}

impl Report {
    /// Returns a report without parts. `is_done` tells whether the changes
    /// were made.
    #[must_use]
    pub fn new(is_done: bool) -> Self {
        Self {
            is_done,
            parts: Vec::new(),
            key: KeyState::default(),
            key_file: None,
            notes: Vec::new(),
        }
    }

    /// Returns the report with `part` after its other parts.
    #[must_use]
    pub fn with_part(mut self, part: Part) -> Self {
        self.parts.push(part);
        self
    }

    /// Returns the report with `key` as what the install does about the key
    /// of the pane.
    #[must_use]
    pub fn with_key(mut self, key: KeyState) -> Self {
        self.key = key;
        self
    }

    /// Returns the report with `file` as the file that gets or loses the
    /// key of the pane.
    #[must_use]
    pub fn with_key_file(mut self, file: FileChange) -> Self {
        self.key_file = Some(file);
        self
    }

    /// Returns the report with `note` after its other notes.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Tells whether the changes were made.
    pub fn is_done(&self) -> bool {
        self.is_done
    }

    /// Returns the parts: the program and the agents.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Returns what the install does about the key of the pane.
    pub fn key(&self) -> &KeyState {
        &self.key
    }

    /// Returns what the user has to know besides the parts and the key.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Returns every file that changes: the files of the parts, then the
    /// file of the key.
    pub fn files(&self) -> impl Iterator<Item = &FileChange> {
        let of_parts = self.parts.iter().flat_map(|part| &part.files);
        of_parts.chain(&self.key_file)
    }

    /// Tells whether no file changes.
    pub fn is_empty(&self) -> bool {
        self.files().next().is_none()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let json = serde_json::to_string(self).map_err(|_| fmt::Error)?;
        f.write_str(&json)
    }
}

impl FromStr for Report {
    type Err = ReportError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        serde_json::from_str(text).map_err(|error| ReportError(Box::new(error)))
    }
}

/// One part of an install: the program, or the settings of one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    name: String,
    files: Vec<FileChange>,
    state: PartState,
}

impl Part {
    /// Returns a part with the name `name` that changes no file and that
    /// nothing stands in the way of.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            files: Vec::new(),
            state: PartState::default(),
        }
    }

    /// Returns the part with `file` after its other files.
    #[must_use]
    pub fn with_file(mut self, file: FileChange) -> Self {
        self.files.push(file);
        self
    }

    /// Returns the part with the state `state`.
    #[must_use]
    pub fn with_state(mut self, state: PartState) -> Self {
        self.state = state;
        self
    }

    /// Returns the name of the part, such as the name of an agent.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the files that the part changes. There is none if the part
    /// is installed already, or if it is left out.
    pub fn files(&self) -> &[FileChange] {
        &self.files
    }

    /// Returns what stands between the part and its use.
    pub fn state(&self) -> &PartState {
        &self.state
    }
}

/// What stands between a part of an install and its use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PartState {
    /// Nothing: the part works once its files are changed.
    #[default]
    Ready,
    /// The user has to do this after the install.
    Todo(String),
    /// The part is left out, for this reason.
    LeftOut(String),
}

/// A file that an install changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    path: String,
    summary: String,
    lines: Vec<String>,
}

impl FileChange {
    /// Returns the change of the file `path`. `summary` says the change in
    /// a few words, such as `add 3 hooks`, and `lines` are the lines that
    /// the file gets or loses.
    #[must_use]
    pub fn new(path: impl Into<String>, summary: impl Into<String>, lines: Vec<String>) -> Self {
        Self {
            path: path.into(),
            summary: summary.into(),
            lines,
        }
    }

    /// Returns the path of the file.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Returns the change in a few words.
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// Returns the lines that the file gets or loses.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}

/// What an install does about the key that opens and closes the pane.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum KeyState {
    /// No key was asked for.
    #[default]
    NoKey,
    /// The install adds this key.
    Added(String),
    /// The pane has a key already, and keeps it.
    Kept {
        /// The key.
        key: String,
        /// The file that binds it.
        file: String,
    },
    /// The key that was asked for is not added.
    Refused {
        /// Why not.
        reason: String,
        /// Keys that can be added in its place.
        free: Vec<String>,
    },
}

/// Error for a text that is no report of an install.
#[derive(Debug, thiserror::Error)]
#[error("the text is no report of an install")]
pub struct ReportError(#[source] Box<dyn Error + Send + Sync>);
