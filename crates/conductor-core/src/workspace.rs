//! Workspaces of Herdr, as herdr-conductor stores them.

use crate::id::HerdrWorkspaceId;

/// A workspace that is to be stored.
#[derive(Debug, Clone, Copy)]
pub struct NewWorkspace<'a> {
    herdr_id: &'a HerdrWorkspaceId,
    folder: &'a str,
    label: &'a str,
}

impl<'a> NewWorkspace<'a> {
    /// Describes the workspace that Herdr calls `herdr_id`.
    ///
    /// `folder` is the folder of its Git worktree, or else the working
    /// directory of an agent or a pane in it. `label` is the name that Herdr
    /// shows for it.
    pub fn new(herdr_id: &'a HerdrWorkspaceId, folder: &'a str, label: &'a str) -> Self {
        Self {
            herdr_id,
            folder,
            label,
        }
    }

    /// Returns the ID that Herdr gives the workspace.
    pub fn herdr_id(&self) -> &'a HerdrWorkspaceId {
        self.herdr_id
    }

    /// Returns the folder of the workspace.
    pub fn folder(&self) -> &'a str {
        self.folder
    }

    /// Returns the name that Herdr shows for the workspace.
    pub fn label(&self) -> &'a str {
        self.label
    }
}

/// A workspace that is open in Herdr, as the database has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWorkspace {
    herdr_id: HerdrWorkspaceId,
    label: String,
}

impl OpenWorkspace {
    /// Describes the open workspace that Herdr calls `herdr_id`, stored
    /// with the name `label`.
    pub fn new(herdr_id: HerdrWorkspaceId, label: impl Into<String>) -> Self {
        Self {
            herdr_id,
            label: label.into(),
        }
    }

    /// Returns the ID that Herdr gives the workspace.
    pub fn herdr_id(&self) -> &HerdrWorkspaceId {
        &self.herdr_id
    }

    /// Returns the name that Herdr showed for the workspace when it was
    /// stored. The user can have changed it since.
    pub fn label(&self) -> &str {
        &self.label
    }
}
