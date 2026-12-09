//! Checks what `Database::buckets` returns.

use conductor_core::agent::AgentKind;
use conductor_core::bucket::{Bucket, BucketId};
use conductor_core::hook::Source;
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::{Arrival, Member, MemberIds, NewMember};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_fixtures::db::TempDatabase;
use conductor_fixtures::herdr::with_snapshot;

/// Starts a session for the agent, while Herdr has `panes` and `workspaces`.
fn start(
    db: &mut TempDatabase,
    (workspace, pane, terminal, session): (&str, &str, &str, &str),
    agent: AgentKind,
    panes: &[(&str, &str)],
    workspaces: &[&str],
) {
    let workspace = HerdrWorkspaceId::new(workspace).unwrap();
    let pane = PaneId::new(pane).unwrap();
    let terminal = TerminalId::new(terminal).unwrap();
    let session = SessionId::new(session).unwrap();

    with_snapshot(panes, workspaces, |herdr| {
        db.database_mut()
            .start_session(
                &NewWorkspace::new(&workspace, "/repo", "my project"),
                &Arrival::new(
                    NewMember::new(&pane, &terminal, Some(&session), agent),
                    Source::Startup,
                ),
                herdr,
                Timestamp::from_unix_millis(10),
            )
            .unwrap();
    });
}

fn member(pane: Option<&str>, terminal: Option<&str>, session: &str, agent: AgentKind) -> Member {
    Member::new(
        MemberIds::new(
            pane.map(|id| PaneId::new(id).unwrap()),
            terminal.map(|id| TerminalId::new(id).unwrap()),
            Some(SessionId::new(session).unwrap()),
        ),
        agent,
        // The time at which `start` runs.
        Timestamp::from_unix_millis(10),
    )
}

fn bucket(id: i64, workspace: Option<&str>, members: Vec<Member>) -> Bucket {
    Bucket::new(
        BucketId::from_row_id(id),
        "main",
        workspace.map(|id| HerdrWorkspaceId::new(id).unwrap()),
        members,
    )
}

#[test]
fn new_database_has_no_buckets() {
    let db = TempDatabase::new().unwrap();

    assert_eq!(db.database().buckets().unwrap(), []);
}

#[test]
fn each_bucket_comes_with_its_workspace_and_its_members() {
    let mut db = TempDatabase::new().unwrap();
    let panes = [("w1:p1", "term_1"), ("w2:p1", "term_2")];
    let workspaces = ["w1", "w2"];
    start(
        &mut db,
        ("w1", "w1:p1", "term_1", "a"),
        AgentKind::Claude,
        &panes,
        &workspaces,
    );
    start(
        &mut db,
        ("w2", "w2:p1", "term_2", "b"),
        AgentKind::Codex,
        &panes,
        &workspaces,
    );

    assert_eq!(
        db.database().buckets().unwrap(),
        [
            bucket(
                1,
                Some("w1"),
                vec![member(
                    Some("w1:p1"),
                    Some("term_1"),
                    "a",
                    AgentKind::Claude
                )]
            ),
            bucket(
                2,
                Some("w2"),
                vec![member(Some("w2:p1"), Some("term_2"), "b", AgentKind::Codex)]
            ),
        ]
    );
}

#[test]
fn bucket_of_a_closed_workspace_has_no_workspace_and_keeps_its_member() {
    let mut db = TempDatabase::new().unwrap();
    start(
        &mut db,
        ("w1", "w1:p1", "term_1", "a"),
        AgentKind::Claude,
        &[("w1:p1", "term_1")],
        &["w1"],
    );
    // The workspace `w1` is closed; this session start tells the database.
    start(
        &mut db,
        ("w2", "w2:p1", "term_2", "b"),
        AgentKind::Claude,
        &[("w2:p1", "term_2")],
        &["w2"],
    );

    assert_eq!(
        db.database().buckets().unwrap(),
        [
            bucket(1, None, vec![member(None, None, "a", AgentKind::Claude)]),
            bucket(
                2,
                Some("w2"),
                vec![member(
                    Some("w2:p1"),
                    Some("term_2"),
                    "b",
                    AgentKind::Claude
                )]
            ),
        ]
    );
}
