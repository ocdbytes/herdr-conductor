//! Runs the stop hook against a database in a temporary folder.

use std::path::Path;

use conductor_cli::hook::{self, Error, Invocation};
use conductor_core::agent::AgentKind;
use conductor_core::entry::{EntryKind, NewEntry, Scope};
use conductor_core::id::{PaneId, SessionId};
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_fixtures::db::{TempDatabase, add_member};

const TURNS: &str = "SELECT member_id, message, ended_at FROM turn ORDER BY id";

/// A database with the member `a` in the pane `w1:p1`.
fn with_a_member() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "main", "w1:p1", "a").unwrap();
    db
}

/// Runs the hook at time 100 for an agent of `kind` in `pane`.
fn stop(db: &mut TempDatabase, kind: AgentKind, pane: &str, input: &str) -> Result<bool, Error> {
    let pane = PaneId::new(pane).unwrap();
    let invocation = Invocation::new(&pane, kind, Path::new("/opt/herdr-conductor"));
    hook::stop(
        input,
        &invocation,
        db.database_mut(),
        Timestamp::from_unix_millis(100),
    )
}

#[test]
fn final_message_of_a_turn_of_a_member_is_stored() {
    let mut db = with_a_member();
    let input = r#"{"session_id":"a","cwd":"/repo","hook_event_name":"Stop",
        "stop_hook_active":false,"last_assistant_message":"Done.\nparse() returns a Result."}"#;

    let stored = stop(&mut db, AgentKind::Claude, "w1:p1", input).unwrap();

    assert!(stored);
    assert_eq!(
        db.rows(TURNS).unwrap(),
        ["1|Done.\nparse() returns a Result.|100"]
    );
}

#[test]
fn turn_without_a_final_message_is_stored_with_an_empty_one() {
    let mut db = with_a_member();
    // Codex gives `null` if it has no message.
    let input = r#"{"session_id":"a","turn_id":"t1","last_assistant_message":null}"#;

    assert!(stop(&mut db, AgentKind::Codex, "w1:p1", input).unwrap());

    assert_eq!(db.rows(TURNS).unwrap(), ["1||100"]);
}

#[test]
fn turn_of_another_session_in_the_pane_and_of_no_member_is_not_stored() {
    let mut db = with_a_member();
    let nested = r#"{"session_id":"nested","last_assistant_message":"Done."}"#;
    let stranger = r#"{"session_id":"x","last_assistant_message":"Done."}"#;

    assert!(!stop(&mut db, AgentKind::Claude, "w1:p1", nested).unwrap());
    assert!(!stop(&mut db, AgentKind::Claude, "w9:p9", stranger).unwrap());

    assert!(db.rows(TURNS).unwrap().is_empty());
}

#[test]
fn input_that_cannot_be_read_is_an_error_and_stores_nothing() {
    let mut db = with_a_member();

    let error = stop(&mut db, AgentKind::Claude, "w1:p1", "not json").unwrap_err();

    assert!(matches!(error, Error::Input(_)), "{error:?}");
    assert!(db.rows(TURNS).unwrap().is_empty());
}

#[test]
fn end_of_a_turn_closes_the_claims_of_the_member() {
    let mut db = with_a_member();
    add_member(db.database_mut(), "w1", "main", "w1:p2", "b").unwrap();
    for session in ["a", "b"] {
        let session = SessionId::new(session).unwrap();
        let claim = NewEntry::new(
            EntryKind::Claim,
            "rewriting the lexer",
            "token type changes",
            Scope::new(["src/parser/*"]).unwrap(),
            None,
            None,
        )
        .unwrap();
        db.database_mut()
            .write_entry(
                &Caller::new(Some(&session), None),
                &claim,
                None,
                Timestamp::from_unix_millis(50),
            )
            .unwrap();
    }
    let input = r#"{"session_id":"a","last_assistant_message":"Done."}"#;

    stop(&mut db, AgentKind::Claude, "w1:p1", input).unwrap();

    assert_eq!(
        db.rows("SELECT member_id, closed_at FROM entry ORDER BY id")
            .unwrap(),
        ["1|100", "2|NULL"]
    );
}
