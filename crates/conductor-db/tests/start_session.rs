//! Checks what the start of an agent session writes: that the database reads
//! the right members for the rules of `conductor-core` and writes what they
//! decide. Every start says which other panes Herdr has.

use conductor_core::agent::AgentKind;
use conductor_core::hook::Source;
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::{Arrival, Identity, NewMember};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_db::Membership;
use conductor_fixtures::db::TempDatabase;
use conductor_fixtures::herdr::with_snapshot;

/// An agent at the start of a session, and the time of that start.
#[derive(Clone, Copy)]
struct Start {
    workspace: &'static str,
    pane: &'static str,
    terminal: &'static str,
    session: &'static str,
    agent: AgentKind,
    source: Source,
    /// Session that Herdr reports for the pane.
    herdr: Option<&'static str>,
    /// The other panes that Herdr has, as pairs of pane ID and terminal ID.
    others: &'static [(&'static str, &'static str)],
    at: i64,
}

/// A Claude Code agent that starts its session `a` in `w1:p1` at time 10.
const FIRST: Start = Start {
    workspace: "w1",
    pane: "w1:p1",
    terminal: "term_a",
    session: "a",
    agent: AgentKind::Claude,
    source: Source::Startup,
    herdr: None,
    others: &[],
    at: 10,
};

/// The pane of [`FIRST`], for a start in another pane while it is open.
const FIRST_PANE: &[(&str, &str)] = &[("w1:p1", "term_a")];

/// Calls `start_session` for `start`. Herdr has its pane and `start.others`.
fn start(db: &mut TempDatabase, start: Start) -> Membership {
    let workspace = HerdrWorkspaceId::new(start.workspace).unwrap();
    let pane = PaneId::new(start.pane).unwrap();
    let terminal = TerminalId::new(start.terminal).unwrap();
    let session = SessionId::new(start.session).unwrap();
    let herdr = start.herdr.map(|id| SessionId::new(id).unwrap());
    let member = NewMember::new(&pane, &terminal, Some(&session), start.agent);

    let panes: Vec<(&str, &str)> = [(start.pane, start.terminal)]
        .iter()
        .chain(start.others)
        .copied()
        .collect();
    // A pane ID starts with the ID of its workspace.
    let workspaces: Vec<&str> = panes
        .iter()
        .map(|(pane, _)| pane.split(':').next().unwrap())
        .collect();

    with_snapshot(&panes, &workspaces, |snapshot| {
        db.database_mut()
            .start_session(
                &NewWorkspace::new(&workspace, "/repo", "my project"),
                &Arrival {
                    herdr_session: herdr.as_ref(),
                    ..Arrival::new(member, start.source)
                },
                snapshot,
                Timestamp::from_unix_millis(start.at),
            )
            .unwrap()
    })
}

const WORKSPACES: &str = "SELECT herdr_id, folder, label, opened_at FROM workspace ORDER BY id";
const BUCKETS: &str = "SELECT workspace_id, name, created_at FROM bucket ORDER BY id";
const MEMBERS: &str = "SELECT bucket_id, pane_id, terminal_id, session_id, agent, context_at,
                              joined_at
                       FROM member ORDER BY id";

// An agent that no member has to do with.

#[test]
fn first_agent_gets_the_workspace_the_bucket_and_a_member_row() {
    let mut db = TempDatabase::new().unwrap();

    assert_eq!(start(&mut db, FIRST), Membership::Joined);

    assert_eq!(db.rows(WORKSPACES).unwrap(), ["w1|/repo|my project|10"]);
    assert_eq!(db.rows(BUCKETS).unwrap(), ["1|main|10"]);
    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_a|a|claude|10|10"]);
}

#[test]
fn later_agent_of_the_workspace_gets_nothing() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    let second = Start {
        pane: "w1:p2",
        terminal: "term_b",
        session: "b",
        agent: AgentKind::Codex,
        others: FIRST_PANE,
        at: 20,
        ..FIRST
    };
    assert_eq!(start(&mut db, second), Membership::NotMember);

    assert_eq!(db.rows(WORKSPACES).unwrap().len(), 1);
    assert_eq!(db.rows(BUCKETS).unwrap().len(), 1);
    assert_eq!(db.rows(MEMBERS).unwrap().len(), 1);
}

#[test]
fn each_workspace_gets_its_own_bucket() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    let other = Start {
        workspace: "w2",
        pane: "w2:p1",
        terminal: "term_b",
        session: "b",
        agent: AgentKind::Codex,
        others: FIRST_PANE,
        ..FIRST
    };
    assert_eq!(start(&mut db, other), Membership::Joined);

    assert_eq!(db.rows(BUCKETS).unwrap(), ["1|main|10", "2|main|10"]);
    assert_eq!(
        db.rows("SELECT bucket_id, pane_id, agent FROM member ORDER BY id")
            .unwrap(),
        ["1|w1:p1|claude", "2|w2:p1|codex"]
    );
}

// A member that starts a session.

/// A clear empties the context, so entries given before count as not given.
#[test]
fn new_session_of_a_member_gets_its_session_id_and_a_new_context_time() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    let cleared = Start {
        session: "b",
        source: Source::Clear,
        herdr: Some("a"),
        at: 30,
        ..FIRST
    };
    assert_eq!(
        start(&mut db, cleared),
        Membership::Known(Identity::NewSession)
    );

    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_a|b|claude|30|10"]);
}

#[test]
fn another_kind_of_agent_in_the_pane_of_a_member_is_stored_with_its_kind() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    // The Claude Code agent has exited; the user starts Codex in the same pane.
    let codex = Start {
        session: "b",
        agent: AgentKind::Codex,
        at: 30,
        ..FIRST
    };
    assert_eq!(
        start(&mut db, codex),
        Membership::Known(Identity::NewSession)
    );

    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_a|b|codex|30|10"]);
}

#[test]
fn member_that_herdr_resumed_after_a_restart_gets_its_new_terminal_id() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    // A Herdr restart: a new terminal, the same session. The pane finds the
    // member first, so the session start sees no change.
    let resumed = Start {
        terminal: "term_b",
        source: Source::Resume,
        at: 30,
        ..FIRST
    };
    assert_eq!(
        start(&mut db, resumed),
        Membership::Known(Identity::SameSession)
    );

    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_b|a|claude|30|10"]);
}

#[test]
fn member_whose_conversation_is_resumed_in_another_pane_moves_to_that_pane() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    // The agent has exited in `w1:p1`; the pane is still open.
    let resumed = Start {
        pane: "w1:p4",
        terminal: "term_d",
        source: Source::Resume,
        others: FIRST_PANE,
        at: 30,
        ..FIRST
    };
    assert_eq!(
        start(&mut db, resumed),
        Membership::Known(Identity::Resumed)
    );

    // One row, and it has left the old pane.
    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p4|term_d|a|claude|30|10"]);
}

#[test]
fn member_whose_pane_was_moved_and_restarted_stays_in_its_bucket() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    // The move to `w2` gave the pane a new pane ID and the restart a new
    // terminal ID. Only the session ID is still the stored one.
    let resumed = Start {
        workspace: "w2",
        pane: "w2:p1",
        terminal: "term_b",
        source: Source::Resume,
        at: 30,
        ..FIRST
    };
    assert_eq!(
        start(&mut db, resumed),
        Membership::Known(Identity::Resumed)
    );

    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w2:p1|term_b|a|claude|30|10"]);
    // `w1` has no pane any more, so it is closed. `w2` gets no bucket.
    assert_eq!(
        db.rows("SELECT herdr_id, closed_at FROM workspace")
            .unwrap(),
        ["NULL|30"]
    );
    assert_eq!(db.rows(BUCKETS).unwrap().len(), 1);
}

#[test]
fn member_that_takes_the_pane_of_another_member_leaves_that_one_without_a_pane() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);
    let second = Start {
        workspace: "w2",
        pane: "w2:p1",
        terminal: "term_b",
        session: "b",
        others: FIRST_PANE,
        ..FIRST
    };
    start(&mut db, second);

    // The user resumes the conversation `a` of the first member in `w2:p1`.
    let resumed = Start {
        source: Source::Resume,
        at: 30,
        ..Start {
            session: "a",
            ..second
        }
    };
    assert_eq!(
        start(&mut db, resumed),
        Membership::Known(Identity::Resumed)
    );

    // The second member keeps its bucket and its session, without a pane.
    assert_eq!(
        db.rows(MEMBERS).unwrap(),
        [
            "1|w2:p1|term_b|a|claude|30|10",
            "2|NULL|NULL|b|claude|10|10"
        ]
    );
}

// A side session.

#[test]
fn agent_that_a_member_runs_in_its_shell_tool_changes_nothing() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    // A new session in the pane while Herdr still reports the member's session.
    let nested = Start {
        session: "nested",
        herdr: Some("a"),
        at: 30,
        ..FIRST
    };
    assert_eq!(start(&mut db, nested), Membership::SideSession);

    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_a|a|claude|10|10"]);
}

#[test]
fn side_session_does_not_join_as_the_first_agent_of_a_workspace() {
    let mut db = TempDatabase::new().unwrap();

    let nested = Start {
        session: "nested",
        herdr: Some("outer"),
        ..FIRST
    };
    assert_eq!(start(&mut db, nested), Membership::SideSession);

    assert_eq!(db.rows(WORKSPACES).unwrap().len(), 0);
    assert_eq!(db.rows(MEMBERS).unwrap().len(), 0);
}

// A restart of Herdr, without a resume.

#[test]
fn new_conversation_in_the_pane_of_a_member_after_a_restart_keeps_the_member() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);

    // `w1:p1` is back with a new terminal; the user starts a new conversation.
    let other = Start {
        terminal: "term_b",
        session: "b",
        at: 30,
        ..FIRST
    };
    assert_eq!(
        start(&mut db, other),
        Membership::Known(Identity::NewSession)
    );

    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_b|b|claude|30|10"]);
}

#[test]
fn agent_in_a_new_workspace_with_the_id_of_a_closed_one_gets_its_own_bucket() {
    let mut db = TempDatabase::new().unwrap();
    start(&mut db, FIRST);
    // The workspace `w1` is closed; this session start tells the database.
    let elsewhere = Start {
        workspace: "w2",
        pane: "w2:p1",
        terminal: "term_b",
        session: "b",
        at: 20,
        ..FIRST
    };
    start(&mut db, elsewhere);

    // After a restart Herdr gives the IDs `w1` and `w1:p1` to a new workspace.
    let reused = Start {
        terminal: "term_c",
        session: "c",
        others: &[("w2:p1", "term_d")],
        at: 30,
        ..FIRST
    };
    assert_eq!(start(&mut db, reused), Membership::Joined);

    assert_eq!(
        db.rows("SELECT id, herdr_id, closed_at FROM workspace ORDER BY id")
            .unwrap(),
        ["1|NULL|20", "2|w2|NULL", "3|w1|NULL"]
    );
    // The member of the closed workspace keeps its bucket and has no pane.
    assert_eq!(
        db.rows("SELECT bucket_id, pane_id, session_id FROM member ORDER BY id")
            .unwrap(),
        ["1|NULL|a", "2|w2:p1|b", "3|w1:p1|c"]
    );
}
