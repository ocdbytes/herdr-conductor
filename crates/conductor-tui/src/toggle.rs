//! Opening and closing the UI pane of a workspace.
//!
//! Herdr runs this for the `toggle` action of `herdr-plugin.toml`.

use conductor_core::id::{HerdrWorkspaceId, PaneId};
use conductor_herdr::{Client, Error};

/// Terminal title that the UI sets for its pane. The toggle finds the UI
/// pane by it; renaming the pane in Herdr does not change it.
pub const TERMINAL_TITLE: &str = "herdr-conductor-tui";

/// The `id` of the UI entry in the `[[panes]]` list of `herdr-plugin.toml`.
pub const UI_ENTRYPOINT: &str = "ui";

/// Closes the UI pane of `workspace`, or opens one next to `focused` if none
/// is open.
///
/// `plugin_id` is the ID of this plugin in Herdr. One call closes at most
/// one UI pane. The UI pane is found by its terminal title
/// ([`TERMINAL_TITLE`]).
///
/// # Errors
///
/// Returns the [`Error`] of the first Herdr call that fails. A pane with the
/// title of the UI that no plugin opened is left open, and is not an error.
pub fn toggle(
    client: &impl Client,
    plugin_id: &str,
    workspace: &HerdrWorkspaceId,
    focused: &PaneId,
) -> Result<(), Error> {
    for pane in client.pane_list(Some(workspace))? {
        if pane.terminal_title.as_deref() == Some(TERMINAL_TITLE)
            && close_plugin_pane(client, &pane.pane_id)?
        {
            return Ok(());
        }
    }
    client.plugin_pane_open(plugin_id, UI_ENTRYPOINT, focused)
}

/// Closes `pane` if a plugin opened it. Returns whether it was closed.
fn close_plugin_pane(client: &impl Client, pane: &PaneId) -> Result<bool, Error> {
    match client.plugin_pane_close(pane) {
        Ok(()) => Ok(true),
        Err(error) if error.is_plugin_pane_not_found() => Ok(false),
        Err(error) => Err(error),
    }
}
