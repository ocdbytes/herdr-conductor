//! The commands that agent hooks run.

use std::path::{Path, PathBuf};

use conductor_core::agent::{AgentKind, Harness};
use conductor_core::entry::EntryId;
use conductor_core::hook::{HookInputError, ToolUse};
use conductor_core::id::{PaneId, SessionId};
use conductor_core::member::{Arrival, Caller, NewMember};
use conductor_core::notice::Pending;
use conductor_core::repository::Repository;
use conductor_core::time::Timestamp;
use conductor_db::{Database, Form, Membership};
use conductor_herdr::{Client, FolderError, with_snapshot};

/// How a hook command was started: what its process knows from its
/// arguments, its environment and its own file.
#[derive(Debug, Clone, Copy)]
pub struct Invocation<'a> {
    pane: &'a PaneId,
    outer_session: Option<&'a SessionId>,
    kind: AgentKind,
    harness: &'static dyn Harness,
    program: &'a Path,
}

impl<'a> Invocation<'a> {
    /// Describes a hook that an agent of the kind `kind` runs.
    ///
    /// `pane` is the `HERDR_PANE_ID` of the process, and `program` the path
    /// of the `herdr-conductor` program that runs.
    pub fn new(pane: &'a PaneId, kind: AgentKind, program: &'a Path) -> Self {
        Self {
            pane,
            outer_session: None,
            kind,
            harness: kind.harness(),
            program,
        }
    }

    /// Sets the session ID that the process inherited from an agent that
    /// started it: the value of [`Harness::inherited_session_variable`].
    #[must_use]
    pub fn with_outer_session(mut self, session: Option<&'a SessionId>) -> Self {
        self.outer_session = session;
        self
    }

    /// Returns the path of the program as one word of a shell command.
    fn program_word(&self) -> Result<String, Error> {
        let program = self
            .program
            .to_str()
            .ok_or_else(|| Error::ProgramNotUtf8(self.program.to_path_buf()))?;
        Ok(shell_word(program))
    }
}

/// What the session-start hook found, and what it prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    membership: Membership,
    text: Option<String>,
    answer: Option<String>,
}

impl Start {
    /// Returns what the hook found about the membership of the agent.
    pub fn membership(&self) -> Membership {
        self.membership
    }

    /// Returns the text that the hook gives to the agent, if the agent is a
    /// member.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// Returns what the hook prints: the text, in the form that the agent
    /// reads ([`Harness::start_answer`]).
    pub fn answer(&self) -> Option<&str> {
        self.answer.as_deref()
    }
}

/// Runs the hook for the start of an agent session.
///
/// Stores the membership of the agent by the rules of
/// [`Database::start_session`], with the IDs that Herdr has for the pane now.
/// A member gets the text of
/// [`Briefing::text`](conductor_core::briefing::Briefing::text) at every
/// start. The agent adds the text of this hook to the context of its model
/// ([`Harness`]).
///
/// `input` is the JSON that the agent wrote to the hook.
///
/// # Errors
///
/// Returns an [`Error`] if the input cannot be read, if Herdr cannot be asked
/// or does not know the pane, or if the database reports an error.
pub fn start(
    input: &str,
    invocation: &Invocation<'_>,
    client: &impl Client,
    database: &mut Database,
    now: Timestamp,
) -> Result<Start, Error> {
    let input = invocation.harness.session_start(input)?;
    let pane = client.pane_get(invocation.pane)?;
    let workspace = client.workspace_get(&pane.workspace_id)?;

    let member = NewMember::new(
        &pane.pane_id,
        &pane.terminal_id,
        Some(&input.session_id),
        invocation.kind,
    );
    let arrival = Arrival {
        subagent: input.subagent,
        outer_session: invocation.outer_session,
        herdr_session: pane.agent_session.as_ref(),
        ..Arrival::new(member, input.source)
    };
    let workspace = workspace.to_new_workspace(Some(&input.cwd))?;
    let membership = with_snapshot(client, |herdr| {
        database.start_session(&workspace, &arrival, herdr, now)
    })??;

    let text = match membership {
        Membership::Joined | Membership::Known(_) => {
            // The member has the session and the pane of this start now.
            let member = Caller::new(Some(&input.session_id), Some(&pane.pane_id));
            briefing_text(&member, invocation, database, now)?
        }
        Membership::NotMember | Membership::SideSession => None,
    };
    let answer = text
        .as_deref()
        .map(|text| invocation.harness.start_answer(text));
    Ok(Start {
        membership,
        text,
        answer,
    })
}

/// Runs the hook for a tool that an agent is about to use. Returns what the
/// hook prints, or `None` if it prints nothing.
///
/// Reads what the context of the caller ([`Caller::context`]) was not given
/// yet, lets [`Pending::compose`] decide what to tell, and records what was
/// given. `input` is the JSON that the agent wrote to the hook.
///
/// # Errors
///
/// Returns an [`Error`] if the input cannot be read, if the database reports
/// an error, or if the path of the program is not valid UTF-8.
pub fn tool(
    input: &str,
    invocation: &Invocation<'_>,
    database: &mut Database,
    now: Timestamp,
) -> Result<Option<String>, Error> {
    let tool_use = invocation.harness.tool_use(input)?;
    // Before the first write, so that an error here changes nothing.
    let program = invocation.program_word()?;
    let caller = Caller::new(Some(&tool_use.session_id), Some(invocation.pane))
        .with_subagent(tool_use.agent_id.as_deref());

    // A member that the user added in the pane has had no session start.
    let started = database.start_context(&caller, now)?;
    let answer = tool_answer(
        &tool_use, &caller, started, &program, invocation, database, now,
    );
    if started && answer.is_err() {
        // The session-start text was not given: the next call offers it.
        // The first error is the one reported.
        let _ = database.undo_start_context(&caller, now);
    }
    answer
}

/// Reads what the context of `caller` was not given yet, lets
/// [`Pending::compose`] decide what to tell, and records what was given.
/// `started` tells whether the context started at this call, which then
/// gets the session-start text.
fn tool_answer(
    tool_use: &ToolUse,
    caller: &Caller<'_>,
    started: bool,
    program: &str,
    invocation: &Invocation<'_>,
    database: &mut Database,
    now: Timestamp,
) -> Result<Option<String>, Error> {
    // Read what this context was not given yet.
    let mut pending = Pending::new();
    if started {
        pending = pending.with_briefing(database.briefing(caller)?);
    }
    pending = pending.with_news(database.unannounced_entries(caller)?);
    for access in &tool_use.accesses {
        // A file can be new, so its folder decides the repository.
        if let Some(folder) = access.path().parent()
            && let Some(file) =
                Repository::containing(folder, |folder| folder.join(Repository::GIT_ENTRY).exists())
                    .file(access.path())
        {
            let covering = database.unread_entries(caller, &file)?;
            pending = pending.with_file(file, covering, access.is_change());
        }
    }

    // Decide what to tell.
    let limit = invocation.harness.hook_output_limit();
    let Some(notice) = pending.compose(program, limit) else {
        return Ok(None);
    };

    // Record what was given, and answer.
    database.record(caller, &notice.titles, Form::Title, now)?;
    database.record(caller, &notice.entries, Form::Pushed, now)?;
    Ok(Some(invocation.harness.tool_answer(&notice.answer())))
}

/// Runs the hook for the end of a turn of an agent: stores the final
/// message of the turn and closes the claims of the agent. Returns whether
/// the message was stored.
///
/// [`Database::record_turn`] tells for which agents that is done. The hook
/// prints nothing. `input` is the JSON that the agent wrote to the hook.
///
/// # Errors
///
/// Returns an [`Error`] if the input cannot be read, or if the database
/// reports an error.
pub fn stop(
    input: &str,
    invocation: &Invocation<'_>,
    database: &mut Database,
    now: Timestamp,
) -> Result<bool, Error> {
    let turn = invocation.harness.turn_end(input)?;
    let caller = Caller::new(Some(&turn.session_id), Some(invocation.pane));
    let is_stored = database.record_turn(&caller, &turn.message, now)?;
    database.release_claims(&caller, now)?;
    Ok(is_stored)
}

/// Returns the session-start text for `member` and records the titles in it.
fn briefing_text(
    member: &Caller<'_>,
    invocation: &Invocation<'_>,
    database: &mut Database,
    now: Timestamp,
) -> Result<Option<String>, Error> {
    let Some(briefing) = database.briefing(member)? else {
        return Ok(None);
    };
    let limit = invocation.harness.hook_output_limit();
    let (text, listed) = briefing.text(&invocation.program_word()?, limit);
    let titles: Vec<EntryId> = briefing.entries[..listed]
        .iter()
        .map(|entry| entry.id)
        .collect();
    database.record(member, &titles, Form::Title, now)?;
    Ok(Some(text))
}

/// Returns `path` as one word of a shell command, in single quotes if it
/// needs them ([POSIX, 2.2.2 Single-Quotes][posix]).
///
/// [posix]: https://pubs.opengroup.org/onlinepubs/9799919799/utilities/V3_chap02.html#tag_19_02_02
pub(crate) fn shell_word(path: &str) -> String {
    let is_plain =
        |character: char| character.is_ascii_alphanumeric() || "/._-+".contains(character);
    if !path.is_empty() && path.chars().all(is_plain) {
        path.to_owned()
    } else {
        // `'\''` ends the quotes, adds a quote and starts them again.
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// Error of a hook command.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The input that the agent gave to the hook cannot be used.
    #[error("cannot read the hook input")]
    Input(#[from] HookInputError),
    /// Herdr could not be asked, or answered with an error.
    #[error("cannot ask Herdr")]
    Herdr(#[from] conductor_herdr::Error),
    /// The database reported an error.
    #[error("cannot use the database")]
    Database(#[from] conductor_db::Error),
    /// The folder of the workspace cannot be stored.
    #[error("cannot store the workspace")]
    Folder(#[from] FolderError),
    /// The path of the `herdr-conductor` program is not valid UTF-8.
    #[error("the path {} is not valid UTF-8", .0.display())]
    ProgramNotUtf8(PathBuf),
}
