//! Client for the socket API of a running Herdr server.
//!
//! [`Client`] is the trait with the calls; [`SocketClient`] implements it for
//! a running server. Herdr answers one request per connection, so every call
//! opens its own connection. The calls block.
//!
//! # Examples
//!
//! ```no_run
//! use conductor_herdr::{Client, SocketClient};
//!
//! // The processes of a Herdr pane find the socket in `HERDR_SOCKET_PATH`.
//! let client = SocketClient::new("/path/to/herdr.sock");
//! for agent in client.agent_list()? {
//!     println!("{} {}", agent.pane_id(), agent.status());
//! }
//! # Ok::<(), conductor_herdr::Error>(())
//! ```

use std::error::Error as StdError;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_core::workspace::NewWorkspace;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::json;

use crate::wire::{AgentList, PaneList, PaneReply, Reply, WorkspaceList, WorkspaceReply};

mod wire;

/// Longest reply the client reads, in bytes. A longer reply is an error.
const MAX_REPLY_LEN: u64 = 4 * 1024 * 1024;

/// The calls that herdr-conductor makes to a Herdr server.
pub trait Client {
    /// Returns the agents that Herdr knows, in every workspace of its session.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if Herdr cannot be reached, does not answer in
    /// time, answers with an error, or sends an invalid reply.
    fn agent_list(&self) -> Result<Vec<Agent>, Error>;

    /// Returns the panes of `workspace`, or of every workspace of the Herdr
    /// session if `workspace` is `None`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] for the same reasons as [`Client::agent_list`].
    /// An unknown workspace gives [`Error::Api`].
    fn pane_list(&self, workspace: Option<&HerdrWorkspaceId>) -> Result<Vec<Pane>, Error>;

    /// Returns what Herdr reports about `pane`.
    ///
    /// `pane` can be the ID from before a move to another workspace. The
    /// result has the current IDs.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] for the same reasons as [`Client::agent_list`].
    /// An unknown pane gives [`Error::Api`] with the code `pane_not_found`.
    fn pane_get(&self, pane: &PaneId) -> Result<Pane, Error>;

    /// Returns what Herdr reports about `workspace`, such as its name.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] for the same reasons as [`Client::agent_list`].
    /// An unknown workspace gives [`Error::Api`] with the code
    /// `workspace_not_found`.
    fn workspace_get(&self, workspace: &HerdrWorkspaceId) -> Result<Workspace, Error>;

    /// Returns the workspaces of the Herdr session.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] for the same reasons as [`Client::agent_list`].
    fn workspace_list(&self) -> Result<Vec<Workspace>, Error>;

    /// Opens a pane of a plugin, without giving it the focus.
    ///
    /// `entrypoint` names a `[[panes]]` entry in the manifest of `plugin_id`.
    /// The manifest sets the placement; a split pane goes next to `target`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] for the same reasons as [`Client::agent_list`].
    /// An unknown plugin, entry or target pane gives [`Error::Api`].
    fn plugin_pane_open(
        &self,
        plugin_id: &str,
        entrypoint: &str,
        target: &PaneId,
    ) -> Result<(), Error>;

    /// Closes a pane that a plugin opened.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] for the same reasons as [`Client::agent_list`].
    /// If `pane` does not exist or was not opened by a plugin, the error is
    /// one for which [`Error::is_plugin_pane_not_found`] holds.
    fn plugin_pane_close(&self, pane: &PaneId) -> Result<(), Error>;
}

/// Asks `client` for all the panes and workspaces of its Herdr session, and
/// calls `use_snapshot` with them. Returns what `use_snapshot` returns.
///
/// The snapshot borrows from the replies, so it lives only for the call.
///
/// # Errors
///
/// Returns the [`Error`] of the Herdr call that fails. `use_snapshot` is
/// then not called.
pub fn with_snapshot<T>(
    client: &impl Client,
    use_snapshot: impl FnOnce(&Snapshot<'_>) -> T,
) -> Result<T, Error> {
    let panes = client.pane_list(None)?;
    let workspaces = client.workspace_list()?;
    let panes: Vec<LivePane<'_>> = panes
        .iter()
        .map(|pane| LivePane::new(pane.pane_id(), pane.terminal_id()))
        .collect();
    let workspaces: Vec<&HerdrWorkspaceId> =
        workspaces.iter().map(Workspace::workspace_id).collect();
    Ok(use_snapshot(&Snapshot::new(&panes, &workspaces)))
}

/// A [`Client`] for the socket of one running Herdr server.
///
/// Creating a client does not connect. Every call uses its own connection.
#[derive(Debug, Clone)]
pub struct SocketClient {
    socket: PathBuf,
    timeout: Duration,
}

impl SocketClient {
    /// Time a call waits for Herdr unless [`SocketClient::with_timeout`] sets
    /// another.
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(1);

    /// Creates a client for the Herdr server that listens on `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            timeout: Self::DEFAULT_TIMEOUT,
        }
    }

    /// Sets how long a call waits for Herdr to accept and answer a request.
    ///
    /// A zero timeout makes every call fail with [`Error::Io`].
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sends one request on a new connection and returns its `result`.
    fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<T, Error> {
        let mut stream = UnixStream::connect(&self.socket).map_err(|source| Error::Connect {
            socket: self.socket.clone(),
            source,
        })?;
        stream
            .set_write_timeout(Some(self.timeout))
            .map_err(io_error)?;
        stream
            .set_read_timeout(Some(self.timeout))
            .map_err(io_error)?;

        // Herdr rejects a request that has no `params` field.
        let request = json!({ "id": "conductor", "method": method, "params": params });
        stream
            .write_all(format!("{request}\n").as_bytes())
            .map_err(io_error)?;

        let mut line = String::new();
        BufReader::new(stream.take(MAX_REPLY_LEN))
            .read_line(&mut line)
            .map_err(io_error)?;
        if line.len() as u64 == MAX_REPLY_LEN && !line.ends_with('\n') {
            return Err(Error::InvalidReply("the reply is too long".into()));
        }
        let reply: Reply<T> = serde_json::from_str(&line).map_err(invalid_reply)?;
        match (reply.error, reply.result) {
            (Some(error), _) => Err(Error::Api {
                code: error.code,
                message: error.message,
            }),
            (None, Some(result)) => Ok(result),
            (None, None) => Err(Error::InvalidReply(
                "the reply has no result and no error".into(),
            )),
        }
    }
}

impl Client for SocketClient {
    fn agent_list(&self) -> Result<Vec<Agent>, Error> {
        let reply: AgentList = self.call("agent.list", json!({}))?;
        Ok(reply.agents)
    }

    fn pane_list(&self, workspace: Option<&HerdrWorkspaceId>) -> Result<Vec<Pane>, Error> {
        // Without `workspace_id`, Herdr lists the panes of all workspaces.
        let params = match workspace {
            Some(workspace) => json!({ "workspace_id": workspace.as_str() }),
            None => json!({}),
        };
        let reply: PaneList = self.call("pane.list", params)?;
        Ok(reply.panes)
    }

    fn pane_get(&self, pane: &PaneId) -> Result<Pane, Error> {
        let params = json!({ "pane_id": pane.as_str() });
        let reply: PaneReply = self.call("pane.get", params)?;
        Ok(reply.pane)
    }

    fn workspace_get(&self, workspace: &HerdrWorkspaceId) -> Result<Workspace, Error> {
        let params = json!({ "workspace_id": workspace.as_str() });
        let reply: WorkspaceReply = self.call("workspace.get", params)?;
        Ok(reply.workspace)
    }

    fn workspace_list(&self) -> Result<Vec<Workspace>, Error> {
        let reply: WorkspaceList = self.call("workspace.list", json!({}))?;
        Ok(reply.workspaces)
    }

    fn plugin_pane_open(
        &self,
        plugin_id: &str,
        entrypoint: &str,
        target: &PaneId,
    ) -> Result<(), Error> {
        let params = json!({
            "plugin_id": plugin_id,
            "entrypoint": entrypoint,
            "target_pane_id": target.as_str(),
        });
        self.call::<IgnoredAny>("plugin.pane.open", params)?;
        Ok(())
    }

    fn plugin_pane_close(&self, pane: &PaneId) -> Result<(), Error> {
        let params = json!({ "pane_id": pane.as_str() });
        self.call::<IgnoredAny>("plugin.pane.close", params)?;
        Ok(())
    }
}

/// An agent as `agent.list` reports it. Herdr names it `AgentInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Agent {
    pane_id: PaneId,
    terminal_id: TerminalId,
    workspace_id: HerdrWorkspaceId,
    #[serde(rename = "agent")]
    kind: Option<String>,
    #[serde(rename = "agent_status")]
    status: String,
    #[serde(
        rename = "agent_session",
        default,
        deserialize_with = "wire::session_value"
    )]
    session_id: Option<SessionId>,
    /// The terminal title without the status mark of an agent at its start.
    #[serde(
        rename = "terminal_title_stripped",
        default,
        deserialize_with = "wire::non_blank"
    )]
    title: Option<String>,
}

impl Agent {
    /// Creates an agent from the values that Herdr reports for every agent.
    ///
    /// The `with_` methods set the kind, the session and the working
    /// directory.
    pub fn new(
        pane_id: PaneId,
        terminal_id: TerminalId,
        workspace_id: HerdrWorkspaceId,
        status: impl Into<String>,
    ) -> Self {
        Self {
            pane_id,
            terminal_id,
            workspace_id,
            kind: None,
            status: status.into(),
            session_id: None,
            title: None,
        }
    }

    /// Sets the title that the agent has set for its terminal.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Returns the title that the agent has set for its terminal, without
    /// the status mark that Herdr removes from its start. An agent can show
    /// the name of its session there.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Sets Herdr's label for the kind of agent.
    #[must_use]
    pub fn with_kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// Sets the agent's own session ID.
    #[must_use]
    pub fn with_session_id(mut self, session_id: SessionId) -> Self {
        self.session_id = Some(session_id);
        self
    }

    /// Returns the current ID of the pane that the agent runs in.
    ///
    /// After a pane was moved to another workspace, this differs from the
    /// `HERDR_PANE_ID` that the processes of the pane still see.
    pub fn pane_id(&self) -> &PaneId {
        &self.pane_id
    }

    /// Returns the ID of the terminal behind the pane.
    pub fn terminal_id(&self) -> &TerminalId {
        &self.terminal_id
    }

    /// Returns the ID of the workspace that holds the pane.
    pub fn workspace_id(&self) -> &HerdrWorkspaceId {
        &self.workspace_id
    }

    /// Returns Herdr's label for the kind of agent, if Herdr reports one.
    pub fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    /// Returns the agent's state as Herdr names it, such as `idle` or
    /// `working`.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Returns the agent's own session ID, if Herdr has learned it from the
    /// agent's hooks.
    pub fn session_id(&self) -> Option<&SessionId> {
        self.session_id.as_ref()
    }
}

/// A pane as `pane.list` and `pane.get` report it. Herdr names it
/// `PaneInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Pane {
    pane_id: PaneId,
    terminal_id: TerminalId,
    workspace_id: HerdrWorkspaceId,
    terminal_title: Option<String>,
    #[serde(default, deserialize_with = "wire::session_value")]
    agent_session: Option<SessionId>,
    cwd: Option<PathBuf>,
}

impl Pane {
    /// Creates a pane whose program has set no terminal title.
    pub fn new(pane_id: PaneId, terminal_id: TerminalId, workspace_id: HerdrWorkspaceId) -> Self {
        Self {
            pane_id,
            terminal_id,
            workspace_id,
            terminal_title: None,
            agent_session: None,
            cwd: None,
        }
    }

    /// Sets the terminal title that the program in the pane has set.
    #[must_use]
    pub fn with_terminal_title(mut self, title: impl Into<String>) -> Self {
        self.terminal_title = Some(title.into());
        self
    }

    /// Sets the session that Herdr has for the agent in the pane.
    #[must_use]
    pub fn with_agent_session(mut self, session: SessionId) -> Self {
        self.agent_session = Some(session);
        self
    }

    /// Sets the working directory that Herdr reports for the pane.
    #[must_use]
    pub fn with_cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// Returns the current ID of the pane.
    pub fn pane_id(&self) -> &PaneId {
        &self.pane_id
    }

    /// Returns the ID of the terminal behind the pane. It stays the same when
    /// the pane is moved and changes when the Herdr server is restarted.
    pub fn terminal_id(&self) -> &TerminalId {
        &self.terminal_id
    }

    /// Returns the ID of the workspace that holds the pane now.
    pub fn workspace_id(&self) -> &HerdrWorkspaceId {
        &self.workspace_id
    }

    /// Returns the terminal title that the program in the pane has set, if
    /// any. Renaming the pane in Herdr does not change it.
    pub fn terminal_title(&self) -> Option<&str> {
        self.terminal_title.as_deref()
    }

    /// Returns the session that Herdr has for the agent in the pane, if any.
    ///
    /// Herdr learns it from a hook of its own agent integration, so an agent
    /// can run in the pane without one. After the agent starts a new
    /// session, the value is the old session for a short time.
    pub fn agent_session(&self) -> Option<&SessionId> {
        self.agent_session.as_ref()
    }

    /// Returns the working directory that Herdr has for the pane, if any.
    /// It is not the directory of the process that runs in the pane now.
    pub fn cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }
}

/// A workspace as `workspace.get` reports it. Herdr names it
/// `WorkspaceInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Workspace {
    workspace_id: HerdrWorkspaceId,
    label: String,
    #[serde(rename = "worktree", default, deserialize_with = "wire::checkout_path")]
    worktree_path: Option<PathBuf>,
}

impl Workspace {
    /// Creates a workspace with the name `label`.
    pub fn new(workspace_id: HerdrWorkspaceId, label: impl Into<String>) -> Self {
        Self {
            workspace_id,
            label: label.into(),
            worktree_path: None,
        }
    }

    /// Sets the folder of the Git worktree that the workspace was opened for.
    #[must_use]
    pub fn with_worktree_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.worktree_path = Some(path.into());
        self
    }

    /// Returns the ID of the workspace.
    pub fn workspace_id(&self) -> &HerdrWorkspaceId {
        &self.workspace_id
    }

    /// Returns the name that Herdr shows for the workspace. The user can
    /// change it.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Returns the folder of the Git worktree that the workspace was opened
    /// for, if Herdr reports one.
    pub fn worktree_path(&self) -> Option<&Path> {
        self.worktree_path.as_deref()
    }

    /// Returns the workspace as the database stores it. Its folder is the
    /// folder of its Git worktree, or else `cwd`: the working directory of
    /// an agent or a pane in it.
    ///
    /// # Errors
    ///
    /// Returns a [`FolderError`] if the workspace has neither folder, or if
    /// the folder is not valid UTF-8.
    pub fn to_new_workspace<'a>(
        &'a self,
        cwd: Option<&'a Path>,
    ) -> Result<NewWorkspace<'a>, FolderError> {
        let folder = self.worktree_path().or(cwd).ok_or(FolderError::Missing)?;
        let folder = folder
            .to_str()
            .ok_or_else(|| FolderError::NotUtf8(folder.to_path_buf()))?;
        Ok(NewWorkspace::new(&self.workspace_id, folder, &self.label))
    }
}

/// Error for a workspace whose folder cannot be stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FolderError {
    /// Herdr reports no worktree for the workspace, and no working directory
    /// was given.
    #[error("Herdr reports no folder for the workspace")]
    Missing,
    /// The folder is not valid UTF-8.
    #[error("the folder {} is not valid UTF-8", .0.display())]
    NotUtf8(PathBuf),
}

/// Error returned by the calls of a [`Client`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The socket could not be connected to. Herdr is not running, or the
    /// path is wrong.
    #[error("cannot connect to the Herdr socket {}", .socket.display())]
    Connect {
        /// The socket path that was tried.
        socket: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// Sending the request or reading the reply failed.
    #[error("the connection to Herdr failed")]
    Io(#[source] io::Error),
    /// Herdr did not accept the request or did not answer within the timeout.
    #[error("Herdr did not answer in time")]
    Timeout,
    /// Herdr answered with an error.
    #[error("Herdr returned {code}: {message}")]
    Api {
        /// Herdr's error code, such as `invalid_request`.
        code: String,
        /// Herdr's description of the error.
        message: String,
    },
    /// The reply breaks the API contract: it is not JSON, a required field is
    /// missing, or an ID in it is not valid.
    #[error("Herdr sent an invalid reply")]
    InvalidReply(#[source] Box<dyn StdError + Send + Sync>),
}

impl Error {
    /// Creates the error for a reply in which Herdr reports an error.
    ///
    /// `code` is Herdr's error code, such as `plugin_pane_not_found`. For a
    /// [`Client`] that answers without a server.
    pub fn api(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Api {
            code: code.into(),
            message: message.into(),
        }
    }

    /// Tells whether Herdr refused the call because the pane does not exist
    /// or was not opened by a plugin.
    pub fn is_plugin_pane_not_found(&self) -> bool {
        matches!(self, Self::Api { code, .. } if code == "plugin_pane_not_found")
    }
}

/// Converts a socket failure. The kind of a timeout depends on the platform.
fn io_error(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Io(error),
    }
}

fn invalid_reply(error: impl StdError + Send + Sync + 'static) -> Error {
    Error::InvalidReply(Box::new(error))
}
