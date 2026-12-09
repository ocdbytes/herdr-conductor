//! The kinds of agent that can be a member of a bucket.
//!
//! Each kind implements [`Harness`] in its own submodule. No other code names
//! a kind.

mod claude;
mod codex;

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::hook::{
    HookInputError, OutputLimit, SessionStart, Source, ToolAnswer, ToolUse, TurnEnd, read_json,
};
use crate::id::SessionId;
use crate::install::{ConfigDir, Hook, SettingsError};

/// A kind of agent that herdr-conductor has hooks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AgentKind {
    /// Claude Code.
    Claude,
    /// The Codex CLI.
    Codex,
}

impl AgentKind {
    /// Every kind.
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];

    /// Returns the name of the kind, as it is stored and as Herdr reports it:
    /// `claude` or `codex`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    /// Returns what the program knows about agents of this kind.
    pub fn harness(self) -> &'static dyn Harness {
        match self {
            Self::Claude => &claude::ClaudeCode,
            Self::Codex => &codex::Codex,
        }
    }

    /// Returns the names of all kinds as the user knows them, as a list in a
    /// sentence: `Claude Code and Codex`.
    pub fn all_names() -> String {
        listed(&Self::ALL.map(|kind| kind.harness().name().to_owned()))
    }
}

/// Returns `items` as a list in a sentence: `a`, `a and b`, or `a, b and c`.
pub fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// The hooks that this program has for every agent: at the start of a
/// session, before a tool is used, and at the end of a turn, with the name of
/// each event in the settings of the agent.
pub const HOOKS: [Hook; 3] = [
    Hook::new("SessionStart", "start"),
    Hook::new("PreToolUse", "tool"),
    Hook::new("Stop", "stop"),
];

/// The fields of the input of the pre-tool hook that every kind reads.
#[derive(Deserialize)]
pub(crate) struct ToolInput {
    pub(crate) session_id: String,
    pub(crate) cwd: PathBuf,
    // ponytail: the page of Codex does not list this field for the event.
    // Check what Codex sends in a subagent when its hooks are built.
    pub(crate) agent_id: Option<String>,
    pub(crate) tool_name: Option<String>,
    #[serde(default)]
    pub(crate) tool_input: Value,
}

mod private {
    /// Implemented by the types that implement [`Harness`](super::Harness).
    pub trait Sealed {}
}

/// What the program needs from one kind of agent.
///
/// The hook commands rely on these rules for every kind. The submodule of a
/// kind cites them for its agent:
///
/// - The agent adds the text that the session-start hook gives it to the
///   context of its model.
/// - A hook that exits with code 0 and prints nothing changes nothing.
/// - Another exit code can block the agent, so a hook command always exits
///   with code 0.
pub trait Harness: fmt::Debug + private::Sealed {
    /// Returns the name of the agent as the user knows it, for a message.
    fn name(&self) -> &'static str;

    /// Reads the input of the hook that runs when a session of the agent
    /// starts. `json` is the text that the agent wrote to the hook.
    ///
    /// The default reads a JSON object with the fields `session_id` and
    /// `cwd`. Two more fields can be missing: `source` tells how the session
    /// started, and `agent_id` is set in a subagent.
    ///
    /// # Errors
    ///
    /// Returns a [`HookInputError`] if `json` does not have a valid session
    /// ID and the working directory.
    fn session_start(&self, json: &str) -> Result<SessionStart, HookInputError> {
        #[derive(Deserialize)]
        struct Input {
            session_id: String,
            cwd: PathBuf,
            source: Option<String>,
            agent_id: Option<String>,
        }

        let input: Input = read_json(json)?;
        let source = match input.source.as_deref() {
            Some("startup") => Source::Startup,
            Some("resume") => Source::Resume,
            Some("clear") => Source::Clear,
            Some("compact") => Source::Compact,
            Some("fork") => Source::Fork,
            _ => Source::Other,
        };
        Ok(SessionStart::new(
            SessionId::new(input.session_id)?,
            input.cwd,
            source,
            input.agent_id.is_some_and(|id| !id.is_empty()),
        ))
    }

    /// Returns `text` as what the session-start hook prints, in the form
    /// that the agent reads. The agent gives `text` to its model.
    ///
    /// The default is a JSON object with one field, `hookSpecificOutput`,
    /// which has `text` in `additionalContext`. Plain text is not used: an
    /// agent can take a text that starts with a bracket for JSON.
    fn start_answer(&self, text: &str) -> String {
        json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": text,
            }
        })
        .to_string()
    }

    /// Reads the input of the hook that runs before the agent uses a tool.
    /// `json` is the text that the agent wrote to the hook.
    ///
    /// # Errors
    ///
    /// Returns a [`HookInputError`] if `json` does not have a valid session
    /// ID, or lacks a field that the kind needs.
    fn tool_use(&self, json: &str) -> Result<ToolUse, HookInputError>;

    /// Returns `answer` as the text that the pre-tool hook prints, in the
    /// form that the agent reads.
    ///
    /// The default is a JSON object with one field, `hookSpecificOutput`.
    /// It has the text for the model in `additionalContext`, or
    /// `permissionDecision: "deny"` with the text in
    /// `permissionDecisionReason`.
    fn tool_answer(&self, answer: &ToolAnswer<'_>) -> String {
        let output = match *answer {
            ToolAnswer::Inform(text) => json!({
                "hookEventName": "PreToolUse",
                "additionalContext": text,
            }),
            ToolAnswer::Deny(text) => json!({
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": text,
            }),
        };
        json!({ "hookSpecificOutput": output }).to_string()
    }

    /// Reads the input of the hook that runs when the agent ends a turn.
    /// `json` is the text that the agent wrote to the hook.
    ///
    /// The default reads a JSON object with the field `session_id`. The
    /// final message of the turn is in `last_assistant_message`, which can
    /// be missing or `null`.
    ///
    /// # Errors
    ///
    /// Returns a [`HookInputError`] if `json` does not have a valid session
    /// ID.
    fn turn_end(&self, json: &str) -> Result<TurnEnd, HookInputError> {
        #[derive(Deserialize)]
        struct Input {
            session_id: String,
            last_assistant_message: Option<String>,
        }

        let input: Input = read_json(json)?;
        Ok(TurnEnd::new(
            SessionId::new(input.session_id)?,
            input.last_assistant_message.unwrap_or_default(),
        ))
    }

    /// Returns the most text of one hook that the agent gives to its model
    /// in full, in the unit in which the agent counts. A longer text is cut
    /// to a preview.
    fn hook_output_limit(&self) -> OutputLimit;

    /// Tells whether a session start with `source` means that the agent of
    /// the pane has changed its own session. If not, the start can come
    /// from a second agent process in the pane.
    ///
    /// Herdr decides in the same way whether a reported session replaces
    /// the one of a pane
    /// ([`session_report_allows_session_replacement`][herdr]).
    ///
    /// [herdr]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/terminal/state.rs#L1385
    fn replaces_session(&self, source: Source) -> bool;

    /// Returns the name of the environment variable in which the agent gives
    /// its session ID to the commands that it runs in its shell tool.
    fn session_variable(&self) -> &'static str;

    /// Returns the name of an environment variable that a hook has only if
    /// an agent of this kind started its process, or `None` if the kind
    /// sets no such variable. The value is the session ID of that agent.
    fn inherited_session_variable(&self) -> Option<&'static str>;

    /// Returns the folder in which the agent keeps the settings of the user.
    fn config_dir(&self) -> ConfigDir;

    /// Returns the name of the file in [`Harness::config_dir`] that has the
    /// hooks of the user. [`with_hooks`](crate::install::with_hooks) changes
    /// its text.
    fn hooks_file(&self) -> &'static str;

    /// Returns the name of the file in [`Harness::config_dir`] that says
    /// which folders the sandbox of the agent may write, or `None` if the
    /// agent needs no such setting for this program.
    ///
    /// The default is `None`.
    fn sandbox_file(&self) -> Option<&'static str> {
        None
    }

    /// Returns `text`, the content of [`Harness::sandbox_file`], changed so
    /// that the sandbox of the agent may write `folder`. The text is
    /// returned as it is if nothing has to change.
    ///
    /// # Errors
    ///
    /// Returns a [`SettingsError`] if `text` cannot be read, or if the
    /// setting in it has another form than the one that the agent documents.
    fn with_writable_folder(&self, text: &str, folder: &str) -> Result<String, SettingsError> {
        let _ = folder;
        Ok(text.to_owned())
    }

    /// Returns `text`, the content of [`Harness::sandbox_file`], without
    /// `folder` among the folders that the sandbox may write.
    ///
    /// # Errors
    ///
    /// Returns a [`SettingsError`] if `text` cannot be read.
    fn without_writable_folder(&self, text: &str, folder: &str) -> Result<String, SettingsError> {
        let _ = folder;
        Ok(text.to_owned())
    }

    /// Returns what the user has to do in the agent after an install before
    /// the hooks run, or `None` if there is nothing.
    ///
    /// The default is `None`.
    fn after_install(&self) -> Option<&'static str> {
        None
    }
}

impl fmt::Display for AgentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AgentKind {
    type Err = UnknownAgentKind;

    fn from_str(name: &str) -> Result<Self, UnknownAgentKind> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == name)
            .ok_or_else(|| UnknownAgentKind(name.to_owned()))
    }
}

/// Error for a name that is not the name of an [`AgentKind`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "unknown agent kind `{0}`; the kinds are {kinds}",
    kinds = listed(&AgentKind::ALL.map(|kind| format!("`{kind}`")))
)]
pub struct UnknownAgentKind(String);
