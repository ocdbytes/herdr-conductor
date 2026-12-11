//! Checks the folder that is stored for a workspace, and the error for a
//! pane that no plugin opened.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use conductor_core::id::HerdrWorkspaceId;
use conductor_herdr::{Error, FolderError, Workspace};

fn workspace() -> Workspace {
    Workspace::new(HerdrWorkspaceId::new("w1").unwrap(), "my project")
}

#[test]
fn folder_of_a_workspace_is_its_worktree() {
    let workspace = Workspace {
        worktree_path: Some("/repo".into()),
        ..workspace()
    };

    // The working directory of an agent can be a folder inside the worktree.
    let stored = workspace
        .to_new_workspace(Some(Path::new("/repo/crates")))
        .unwrap();

    assert_eq!(stored.herdr_id.as_str(), "w1");
    assert_eq!(stored.folder, "/repo");
    assert_eq!(stored.label, "my project");
}

#[test]
fn folder_of_a_workspace_without_a_worktree_is_the_working_directory() {
    let workspace = workspace();

    let stored = workspace
        .to_new_workspace(Some(Path::new("/home/me/notes")))
        .unwrap();

    assert_eq!(stored.folder, "/home/me/notes");
}

#[test]
fn workspace_without_a_folder_is_refused() {
    let error = workspace().to_new_workspace(None).unwrap_err();

    assert_eq!(error, FolderError::Missing);
    assert_eq!(
        error.to_string(),
        "Herdr reports no folder for the workspace"
    );
}

#[test]
fn folder_that_is_not_utf8_is_refused() {
    let folder = Path::new(OsStr::from_bytes(b"/repo/\xff"));

    let error = workspace().to_new_workspace(Some(folder)).unwrap_err();

    assert_eq!(error, FolderError::NotUtf8(folder.to_path_buf()));
}

#[test]
fn error_for_a_pane_that_no_plugin_opened_is_told_apart() {
    let refused = Error::api("plugin_pane_not_found", "plugin pane not found");
    let other = Error::api("workspace_not_found", "no such workspace");

    assert!(refused.is_plugin_pane_not_found());
    assert!(!other.is_plugin_pane_not_found());
    assert!(!Error::Timeout.is_plugin_pane_not_found());
}
