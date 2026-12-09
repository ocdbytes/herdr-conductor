//! Stand-ins for a Herdr server.
//!
//! [`MockClient`] is an in-memory [`Client`] that records its calls.
//! [`MockSocket`] and [`serve`] give the tests of
//! [`SocketClient`](conductor_herdr::SocketClient) a real socket.
//! [`with_snapshot`] gives a database call what Herdr has, from text.
//!
//! # Examples
//!
//! ```
//! use conductor_core::id::{HerdrWorkspaceId, PaneId, TerminalId};
//! use conductor_fixtures::herdr::{Call, MockClient};
//! use conductor_herdr::{Client, Pane};
//!
//! let workspace = HerdrWorkspaceId::new("w1")?;
//! let pane = Pane::new(
//!     PaneId::new("w1:p1")?,
//!     TerminalId::new("term_1")?,
//!     workspace.clone(),
//! );
//! let herdr = MockClient::new().with_pane(pane);
//!
//! let panes = herdr.pane_list(Some(&workspace)).expect("the mock does not fail here");
//!
//! assert_eq!(panes.len(), 1);
//! assert_eq!(herdr.calls(), [Call::PaneList(Some(workspace))]);
//! # Ok::<(), conductor_core::id::IdError>(())
//! ```

use std::cell::RefCell;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

use conductor_core::id::{HerdrWorkspaceId, PaneId, TerminalId};
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_herdr::{Agent, Client, Error, Pane, Workspace};

use crate::temp::TempDir;

/// Returns the pane ID `id`.
///
/// # Panics
///
/// Panics if `id` is not a valid ID.
#[track_caller]
pub fn pane_id(id: &str) -> PaneId {
    PaneId::new(id).expect("the test gives a valid pane ID")
}

/// Returns the workspace ID `id`.
///
/// # Panics
///
/// Panics if `id` is not a valid ID.
#[track_caller]
pub fn workspace_id(id: &str) -> HerdrWorkspaceId {
    HerdrWorkspaceId::new(id).expect("the test gives a valid workspace ID")
}

/// Returns the pane `id` with the terminal `terminal`. Its workspace is the
/// part of `id` before the colon: `w1` for `w1:p2`.
///
/// # Panics
///
/// Panics if `id` has no colon, or if an ID is not valid.
#[track_caller]
pub fn pane(id: &str, terminal: &str) -> Pane {
    let (workspace, _) = id
        .split_once(':')
        .expect("the test gives an ID such as w1:p2");
    Pane::new(
        pane_id(id),
        TerminalId::new(terminal).expect("the test gives a valid terminal ID"),
        workspace_id(workspace),
    )
}

/// Calls `use_snapshot` with a Herdr session that has `panes`, each a pane
/// ID and its terminal ID, and `workspaces`. Returns what `use_snapshot`
/// returns.
///
/// The snapshot borrows the IDs, so it lives only for the call.
///
/// # Panics
///
/// Panics if an ID is not valid.
pub fn with_snapshot<T>(
    panes: &[(&str, &str)],
    workspaces: &[&str],
    use_snapshot: impl FnOnce(&Snapshot<'_>) -> T,
) -> T {
    let panes: Vec<(PaneId, TerminalId)> = panes
        .iter()
        .map(|(pane, terminal)| {
            let terminal = TerminalId::new(*terminal).expect("the test gives a valid terminal ID");
            (pane_id(pane), terminal)
        })
        .collect();
    let live: Vec<LivePane<'_>> = panes
        .iter()
        .map(|(pane, terminal)| LivePane::new(pane, terminal))
        .collect();
    let workspaces: Vec<HerdrWorkspaceId> = workspaces.iter().copied().map(workspace_id).collect();
    let open: Vec<&HerdrWorkspaceId> = workspaces.iter().collect();
    use_snapshot(&Snapshot::new(&live, &open))
}

/// A call that a [`MockClient`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// [`Client::agent_list`].
    AgentList,
    /// [`Client::pane_list`] for this workspace, or for every workspace.
    PaneList(Option<HerdrWorkspaceId>),
    /// [`Client::pane_get`] for this pane ID.
    PaneGet(PaneId),
    /// [`Client::workspace_get`] for this workspace.
    WorkspaceGet(HerdrWorkspaceId),
    /// [`Client::workspace_list`].
    WorkspaceList,
    /// [`Client::plugin_pane_open`].
    PluginPaneOpen {
        /// The plugin whose pane was asked for.
        plugin_id: String,
        /// The `[[panes]]` entry that was asked for.
        entrypoint: String,
        /// The pane that the new pane was to be placed next to.
        target: PaneId,
    },
    /// [`Client::plugin_pane_close`] for this pane.
    PluginPaneClose(PaneId),
}

/// A [`Client`] that answers from memory and records its calls.
///
/// Its answers never change: `pane_list` still returns a pane after its
/// close call.
#[derive(Debug, Default)]
pub struct MockClient {
    agents: Vec<Agent>,
    panes: Vec<Pane>,
    plugin_panes: Vec<PaneId>,
    old_pane_ids: Vec<(PaneId, PaneId)>,
    workspaces: Vec<Workspace>,
    calls: RefCell<Vec<Call>>,
}

impl MockClient {
    /// Creates a mock of a server that has no agents and no panes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an agent that [`Client::agent_list`] returns.
    #[must_use]
    pub fn with_agent(mut self, agent: Agent) -> Self {
        self.agents.push(agent);
        self
    }

    /// Adds a pane that no plugin opened.
    ///
    /// [`Client::pane_list`] returns it for every workspace.
    /// [`Client::plugin_pane_close`] refuses it with `plugin_pane_not_found`.
    #[must_use]
    pub fn with_pane(mut self, pane: Pane) -> Self {
        self.panes.push(pane);
        self
    }

    /// Adds a pane that a plugin opened.
    ///
    /// [`Client::pane_list`] returns it for every workspace, and
    /// [`Client::plugin_pane_close`] accepts it.
    #[must_use]
    pub fn with_plugin_pane(mut self, pane: Pane) -> Self {
        self.plugin_panes.push(pane.pane_id().clone());
        self.panes.push(pane);
        self
    }

    /// Makes [`Client::pane_get`] answer a request for `old` with the pane
    /// `current`, as Herdr does for a moved pane. `current` must be added too.
    #[must_use]
    pub fn with_old_pane_id(mut self, old: PaneId, current: PaneId) -> Self {
        self.old_pane_ids.push((old, current));
        self
    }

    /// Adds a workspace that [`Client::workspace_get`] returns for its ID
    /// and that [`Client::workspace_list`] returns.
    ///
    /// Any other ID gives the code `workspace_not_found`.
    #[must_use]
    pub fn with_workspace(mut self, workspace: Workspace) -> Self {
        self.workspaces.push(workspace);
        self
    }

    /// Returns the calls that the mock has received, in order.
    pub fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    fn record(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }
}

impl Client for MockClient {
    fn agent_list(&self) -> Result<Vec<Agent>, Error> {
        self.record(Call::AgentList);
        Ok(self.agents.clone())
    }

    fn pane_list(&self, workspace: Option<&HerdrWorkspaceId>) -> Result<Vec<Pane>, Error> {
        self.record(Call::PaneList(workspace.cloned()));
        Ok(self.panes.clone())
    }

    fn pane_get(&self, pane: &PaneId) -> Result<Pane, Error> {
        self.record(Call::PaneGet(pane.clone()));
        let current = self
            .old_pane_ids
            .iter()
            .find(|(old, _)| old == pane)
            .map_or(pane, |(_, current)| current);
        self.panes
            .iter()
            .find(|known| known.pane_id() == current)
            .cloned()
            .ok_or_else(|| Error::api("pane_not_found", format!("pane {pane} not found")))
    }

    fn workspace_get(&self, workspace: &HerdrWorkspaceId) -> Result<Workspace, Error> {
        self.record(Call::WorkspaceGet(workspace.clone()));
        self.workspaces
            .iter()
            .find(|known| known.workspace_id() == workspace)
            .cloned()
            .ok_or_else(|| {
                Error::api(
                    "workspace_not_found",
                    format!("workspace {workspace} not found"),
                )
            })
    }

    fn workspace_list(&self) -> Result<Vec<Workspace>, Error> {
        self.record(Call::WorkspaceList);
        Ok(self.workspaces.clone())
    }

    fn plugin_pane_open(
        &self,
        plugin_id: &str,
        entrypoint: &str,
        target: &PaneId,
    ) -> Result<(), Error> {
        self.record(Call::PluginPaneOpen {
            plugin_id: plugin_id.to_owned(),
            entrypoint: entrypoint.to_owned(),
            target: target.clone(),
        });
        Ok(())
    }

    fn plugin_pane_close(&self, pane: &PaneId) -> Result<(), Error> {
        self.record(Call::PluginPaneClose(pane.clone()));
        if self.plugin_panes.contains(pane) {
            Ok(())
        } else {
            Err(Error::api("plugin_pane_not_found", "plugin pane not found"))
        }
    }
}

/// A Unix socket in a temporary folder of its own, for a test that plays
/// the Herdr server. The folder is removed when the value is dropped.
#[derive(Debug)]
pub struct MockSocket {
    path: PathBuf,
    _dir: TempDir,
}

impl MockSocket {
    /// Creates a socket in a new folder and listens on it.
    ///
    /// # Errors
    ///
    /// Returns the OS error if the folder or the socket cannot be created.
    pub fn bind() -> io::Result<(Self, UnixListener)> {
        let dir = TempDir::new()?;
        let path = dir.path().join("herdr.sock");
        let listener = UnixListener::bind(&path)?;
        Ok((Self { path, _dir: dir }, listener))
    }

    /// Returns the path of the socket.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Starts a server that answers one connection per element of `replies`, in
/// order.
///
/// A reply must end with a newline. The handle returns the request lines
/// that the server received.
///
/// # Errors
///
/// Returns the OS error if the socket cannot be created. An error on a
/// connection ends the server, and the handle returns it.
pub fn serve(replies: &[&str]) -> io::Result<(MockSocket, JoinHandle<io::Result<Vec<String>>>)> {
    let (socket, listener) = MockSocket::bind()?;
    let replies: Vec<String> = replies.iter().map(ToString::to_string).collect();
    let requests = thread::spawn(move || {
        replies
            .iter()
            .map(|reply| {
                let (mut stream, _) = listener.accept()?;
                let mut request = String::new();
                BufReader::new(&stream).read_line(&mut request)?;
                stream.write_all(reply.as_bytes())?;
                Ok(request)
            })
            .collect()
    });
    Ok((socket, requests))
}
