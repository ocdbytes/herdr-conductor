//! Checks when `Database::start_context` starts the context of a member.

use conductor_core::id::{PaneId, SessionId};
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_fixtures::db::{TempDatabase, add_member};

/// The user has added the agent with the session `a` to a bucket.
fn added() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    db
}

/// Starts the context at `now`, as `session` or its subagent `subagent`.
fn start(db: &mut TempDatabase, session: &str, subagent: Option<&str>, now: i64) -> bool {
    let session = SessionId::new(session).unwrap();
    let caller = Caller::new(Some(&session), None).with_subagent(subagent);
    db.database_mut()
        .start_context(&caller, Timestamp::from_unix_millis(now))
        .unwrap()
}

const CONTEXT_AT: &str = "SELECT context_at FROM member";

#[test]
fn context_of_an_added_member_starts_once() {
    let mut db = added();
    assert_eq!(db.rows(CONTEXT_AT).unwrap(), ["0"]);

    assert!(start(&mut db, "a", None, 30));
    assert!(!start(&mut db, "a", None, 40));

    assert_eq!(db.rows(CONTEXT_AT).unwrap(), ["30"]);
}

#[test]
fn side_context_and_an_agent_that_is_no_member_start_nothing() {
    let mut db = added();

    // A subagent of the member.
    assert!(!start(&mut db, "a", Some("agent-7"), 30));
    // Another session in the pane of the member.
    let (nested, pane) = (
        SessionId::new("nested").unwrap(),
        PaneId::new("w1:p1").unwrap(),
    );
    let nested = Caller::new(Some(&nested), Some(&pane));
    assert!(
        !db.database_mut()
            .start_context(&nested, Timestamp::from_unix_millis(30))
            .unwrap()
    );
    assert!(!start(&mut db, "stranger", None, 30));

    assert_eq!(db.rows(CONTEXT_AT).unwrap(), ["0"]);
    // The conversation of the member can still start it.
    assert!(start(&mut db, "a", None, 50));
}

#[test]
fn undone_start_is_made_again_at_the_next_call() {
    let mut db = added();
    let session = SessionId::new("a").unwrap();
    let caller = Caller::new(Some(&session), None);
    let undo = |db: &mut TempDatabase, started: i64| {
        db.database_mut()
            .undo_start_context(&caller, Timestamp::from_unix_millis(started))
            .unwrap();
    };

    assert!(start(&mut db, "a", None, 30));
    undo(&mut db, 30);
    assert_eq!(db.rows(CONTEXT_AT).unwrap(), ["0"]);

    assert!(start(&mut db, "a", None, 40));
    // The undo of an older start leaves a later one.
    undo(&mut db, 30);
    assert_eq!(db.rows(CONTEXT_AT).unwrap(), ["40"]);
}
