//! JSON shapes of Herdr's socket API around the public types.
//!
//! The types mirror Herdr 0.9.5 (`response.rs`, `agents.rs`, `panes.rs` and
//! `workspaces.rs` in its `src/api/schema`) and list only the fields that this
//! crate reads. Deserializing checks the JSON types and the IDs.

use std::path::PathBuf;

use conductor_core::id::SessionId;
use serde::{Deserialize, Deserializer};

use crate::{Agent, Pane, Workspace};

/// One reply line: `result` on success, `error` on failure.
#[derive(Deserialize)]
pub(crate) struct Reply<T> {
    pub(crate) result: Option<T>,
    pub(crate) error: Option<ApiError>,
}

/// The `error` object of a reply. Herdr names it `ErrorBody`.
#[derive(Deserialize)]
pub(crate) struct ApiError {
    pub(crate) code: String,
    pub(crate) message: String,
}

/// The `result` of `agent.list`.
#[derive(Deserialize)]
pub(crate) struct AgentList {
    pub(crate) agents: Vec<Agent>,
}

/// The `result` of `pane.list`.
#[derive(Deserialize)]
pub(crate) struct PaneList {
    pub(crate) panes: Vec<Pane>,
}

/// The `result` of `pane.get`.
#[derive(Deserialize)]
pub(crate) struct PaneReply {
    pub(crate) pane: Pane,
}

/// The `result` of `workspace.get`.
#[derive(Deserialize)]
pub(crate) struct WorkspaceReply {
    pub(crate) workspace: Workspace,
}

/// The `result` of `workspace.list`.
#[derive(Deserialize)]
pub(crate) struct WorkspaceList {
    pub(crate) workspaces: Vec<Workspace>,
}

/// Reads the agent's own session reference, which Herdr names
/// `AgentSessionInfo`, as its `value`.
pub(crate) fn session_value<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<SessionId>, D::Error> {
    #[derive(Deserialize)]
    struct Session {
        value: SessionId,
    }
    Ok(Option::<Session>::deserialize(deserializer)?.map(|session| session.value))
}

/// Reads the Git worktree of a workspace, which Herdr names
/// `WorkspaceWorktreeInfo`, as its `checkout_path`.
pub(crate) fn checkout_path<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PathBuf>, D::Error> {
    #[derive(Deserialize)]
    struct Worktree {
        checkout_path: PathBuf,
    }
    Ok(Option::<Worktree>::deserialize(deserializer)?.map(|worktree| worktree.checkout_path))
}

/// Reads a text that is `None` if it has only white space.
pub(crate) fn non_blank<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.filter(|text| !text.trim().is_empty()))
}
