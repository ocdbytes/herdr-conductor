//! Checks what `Database::reconcile` writes when Herdr has changed without
//! an agent session starting.

use conductor_core::agent::AgentKind;
use conductor_core::hook::Source;
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::{Arrival, NewMember};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_fixtures::db::TempDatabase;
use conductor_fixtures::herdr::with_snapshot;

/// The panes and workspaces of a Herdr session, as text.
struct Herdr {
    /// Pairs of pane ID and terminal ID.
    panes: &'static [(&'static str, &'static str)],
    workspaces: &'static [&'static str],
}

/// Herdr with the workspace `w1` and its pane `w1:p1`.
const AT_FIRST: Herdr = Herdr {
    panes: &[("w1:p1", "term_a")],
    workspaces: &["w1"],
};

/// A Claude Code agent with the session `a` joined at time 10, in `w1:p1`.
fn database_with_a_member() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    let workspace = HerdrWorkspaceId::new("w1").unwrap();
    let pane = PaneId::new("w1:p1").unwrap();
    let terminal = TerminalId::new("term_a").unwrap();
    let session = SessionId::new("a").unwrap();
    let member = NewMember::new(&pane, &terminal, Some(&session), AgentKind::Claude);
    with_snapshot(AT_FIRST.panes, AT_FIRST.workspaces, |snapshot| {
        db.database_mut()
            .start_session(
                &NewWorkspace::new(&workspace, "/repo", "my project"),
                &Arrival::new(member, Source::Startup),
                snapshot,
                Timestamp::from_unix_millis(10),
            )
            .unwrap()
    });
    db
}

/// Calls `reconcile` at time 50.
fn reconcile(db: &mut TempDatabase, herdr: &Herdr) {
    with_snapshot(herdr.panes, herdr.workspaces, |snapshot| {
        db.database_mut()
            .reconcile(snapshot, Timestamp::from_unix_millis(50))
            .unwrap();
    });
}

const WORKSPACE: &str = "SELECT herdr_id, closed_at FROM workspace";
const MEMBER: &str = "SELECT pane_id, terminal_id, session_id, context_at FROM member";

#[test]
fn nothing_changes_while_herdr_is_the_same() {
    let mut db = database_with_a_member();

    reconcile(&mut db, &AT_FIRST);

    assert_eq!(db.rows(WORKSPACE).unwrap(), ["w1|NULL"]);
    assert_eq!(db.rows(MEMBER).unwrap(), ["w1:p1|term_a|a|10"]);
}

#[test]
fn member_gets_the_new_terminal_of_its_pane_after_a_restart() {
    let mut db = database_with_a_member();

    let restarted = Herdr {
        panes: &[("w1:p1", "term_b")],
        workspaces: &["w1"],
    };
    reconcile(&mut db, &restarted);

    // The context of the agent has not changed, so `context_at` stays.
    assert_eq!(db.rows(MEMBER).unwrap(), ["w1:p1|term_b|a|10"]);
}

#[test]
fn member_gets_the_new_id_of_its_moved_pane() {
    let mut db = database_with_a_member();

    // The pane was moved to a new workspace. `w1` still has another pane.
    let moved = Herdr {
        panes: &[("w1:p2", "term_x"), ("w2:p1", "term_a")],
        workspaces: &["w1", "w2"],
    };
    reconcile(&mut db, &moved);

    assert_eq!(db.rows(MEMBER).unwrap(), ["w2:p1|term_a|a|10"]);
    assert_eq!(db.rows(WORKSPACE).unwrap(), ["w1|NULL"]);
}

#[test]
fn member_whose_pane_was_closed_stays_a_member_without_a_pane() {
    let mut db = database_with_a_member();

    let closed = Herdr {
        panes: &[("w1:p2", "term_x")],
        workspaces: &["w1"],
    };
    reconcile(&mut db, &closed);

    assert_eq!(db.rows(MEMBER).unwrap(), ["NULL|NULL|a|10"]);
}

#[test]
fn workspace_that_herdr_no_longer_has_is_closed() {
    let mut db = database_with_a_member();

    let elsewhere = Herdr {
        panes: &[("w2:p1", "term_x")],
        workspaces: &["w2"],
    };
    reconcile(&mut db, &elsewhere);

    assert_eq!(db.rows(WORKSPACE).unwrap(), ["NULL|50"]);
    // The bucket is kept, and the member keeps its membership.
    assert_eq!(db.rows("SELECT name FROM bucket").unwrap(), ["main"]);
    assert_eq!(db.rows(MEMBER).unwrap(), ["NULL|NULL|a|10"]);
}

#[test]
fn member_whose_pane_moved_out_of_a_closed_workspace_keeps_its_pane() {
    let mut db = database_with_a_member();

    // The only pane of `w1` was moved to a new workspace, so Herdr closed `w1`.
    let moved = Herdr {
        panes: &[("w2:p1", "term_a")],
        workspaces: &["w2"],
    };
    reconcile(&mut db, &moved);

    assert_eq!(db.rows(WORKSPACE).unwrap(), ["NULL|50"]);
    assert_eq!(db.rows(MEMBER).unwrap(), ["w2:p1|term_a|a|10"]);
}

#[test]
fn second_reconcile_writes_nothing_more() {
    let mut db = database_with_a_member();
    let restarted = Herdr {
        panes: &[("w1:p1", "term_b")],
        workspaces: &["w1"],
    };
    reconcile(&mut db, &restarted);
    let after_one = db.rows(MEMBER).unwrap();

    reconcile(&mut db, &restarted);

    assert_eq!(db.rows(MEMBER).unwrap(), after_one);
}
