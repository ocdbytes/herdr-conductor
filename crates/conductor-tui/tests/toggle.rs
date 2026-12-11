//! Runs the toggle against a mock of the Herdr client and checks its calls.

use conductor_fixtures::herdr::{self, Call, MockClient, pane_id, workspace_id};
use conductor_herdr::Pane;
use conductor_tui::toggle::{TERMINAL_TITLE, UI_ENTRYPOINT, toggle};

const PLUGIN_ID: &str = "ocdbytes.conductor";

/// Returns a pane whose program has set `terminal_title`.
fn pane(id: &str, terminal_title: &str) -> Pane {
    Pane {
        terminal_title: Some(terminal_title.to_owned()),
        ..herdr::pane(id, "term_1")
    }
}

/// Runs `toggle` with the focus on `w1:p1` and returns the calls of `herdr`.
fn calls_of_toggle(herdr: &MockClient) -> Vec<Call> {
    let workspace = workspace_id("w1");
    toggle(herdr, PLUGIN_ID, &workspace, &pane_id("w1:p1")).unwrap();
    herdr.calls()
}

fn pane_list() -> Call {
    Call::PaneList(Some(workspace_id("w1")))
}

/// The call that opens the UI next to the focused pane `w1:p1`.
fn open() -> Call {
    Call::PluginPaneOpen {
        plugin_id: PLUGIN_ID.to_owned(),
        entrypoint: UI_ENTRYPOINT.to_owned(),
        target: pane_id("w1:p1"),
    }
}

fn close(id: &str) -> Call {
    Call::PluginPaneClose(pane_id(id))
}

#[test]
fn opens_the_ui_when_none_is_open() {
    // `w1:p2` runs a shell, like a UI pane that Herdr restored after a restart.
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "claude"))
        .with_pane(pane("w1:p2", "user@host:~"));

    assert_eq!(calls_of_toggle(&herdr), [pane_list(), open()]);
}

#[test]
fn closes_the_ui_when_it_is_open() {
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "claude"))
        .with_plugin_pane(pane("w1:p2", TERMINAL_TITLE));

    assert_eq!(calls_of_toggle(&herdr), [pane_list(), close("w1:p2")]);
}

#[test]
fn one_call_closes_one_ui_pane() {
    let herdr = MockClient::new()
        .with_plugin_pane(pane("w1:p2", TERMINAL_TITLE))
        .with_plugin_pane(pane("w1:p3", TERMINAL_TITLE));

    assert_eq!(calls_of_toggle(&herdr), [pane_list(), close("w1:p2")]);
}

#[test]
fn ui_in_a_pane_that_is_no_plugin_pane_is_left_open() {
    // The user started the UI by hand, so Herdr refuses to close its pane.
    let herdr = MockClient::new().with_pane(pane("w1:p2", TERMINAL_TITLE));

    assert_eq!(
        calls_of_toggle(&herdr),
        [pane_list(), close("w1:p2"), open()]
    );
}

#[test]
fn entrypoint_matches_the_manifest() {
    let manifest = include_str!("../../../herdr-plugin.toml");
    let entry = format!("[[panes]]\nid = \"{UI_ENTRYPOINT}\"\n");
    assert!(manifest.contains(&entry), "not in the manifest:\n{entry}");
}
