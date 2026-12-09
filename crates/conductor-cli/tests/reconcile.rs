//! Runs the reconcile command against a mock of the Herdr client and a
//! database in a temporary folder.

use std::path::Path;

use conductor_cli::hook::Invocation;
use conductor_cli::{hook, reconcile};
use conductor_core::agent::AgentKind;
use conductor_core::id::{HerdrWorkspaceId, PaneId};
use conductor_core::time::Timestamp;
use conductor_fixtures::db::TempDatabase;
use conductor_fixtures::herdr::{Call, MockClient, pane};
use conductor_herdr::Workspace;

fn workspace(id: &str) -> Workspace {
    Workspace::new(HerdrWorkspaceId::new(id).unwrap(), "my project")
}

/// Returns a database with a member in the pane `w1:p1`, terminal `term_1`.
fn database_with_a_member() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(workspace("w1"));
    let pane = PaneId::new("w1:p1").unwrap();
    let invocation = Invocation::new(&pane, AgentKind::Claude, Path::new("/opt/herdr-conductor"));
    hook::start(
        r#"{"session_id":"session-1","cwd":"/repo","source":"startup"}"#,
        &invocation,
        &herdr,
        db.database_mut(),
        Timestamp::from_unix_millis(1_000),
    )
    .unwrap();
    db
}

const MEMBER: &str = "SELECT pane_id, terminal_id, session_id FROM member";

#[test]
fn member_gets_the_terminal_that_its_pane_has_after_a_restart() {
    let mut db = database_with_a_member();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_9"))
        .with_workspace(workspace("w1"));

    reconcile::run(
        &herdr,
        db.database_mut(),
        Timestamp::from_unix_millis(2_000),
    )
    .unwrap();

    assert_eq!(herdr.calls(), [Call::PaneList(None), Call::WorkspaceList]);
    assert_eq!(db.rows(MEMBER).unwrap(), ["w1:p1|term_9|session-1"]);
}

#[test]
fn closed_workspace_and_its_pane_are_written_as_gone() {
    let mut db = database_with_a_member();
    let herdr = MockClient::new()
        .with_pane(pane("w2:p1", "term_5"))
        .with_workspace(workspace("w2"));

    reconcile::run(
        &herdr,
        db.database_mut(),
        Timestamp::from_unix_millis(2_000),
    )
    .unwrap();

    assert_eq!(db.rows(MEMBER).unwrap(), ["NULL|NULL|session-1"]);
    assert_eq!(
        db.rows("SELECT herdr_id, closed_at FROM workspace")
            .unwrap(),
        ["NULL|2000"]
    );
}

#[test]
fn manifest_runs_the_reconcile_at_server_start_and_on_each_event_that_moves_or_removes_a_pane() {
    let manifest = include_str!("../../../herdr-plugin.toml");
    let command = "command = [\"./target/release/herdr-conductor\", \"reconcile\"]\n";

    assert!(manifest.contains(&format!("[[startup]]\n{command}")));
    for event in [
        "pane.closed",
        "pane.exited",
        "pane.moved",
        "tab.closed",
        "workspace.closed",
    ] {
        let entry = format!("[[events]]\non = \"{event}\"\n{command}");
        assert!(manifest.contains(&entry), "not in the manifest:\n{entry}");
    }
}
