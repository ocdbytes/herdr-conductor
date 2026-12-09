//! Checks which turns `Database::record_turn` stores.

use conductor_core::id::{PaneId, SessionId};
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_fixtures::db::{TempDatabase, two_buckets};

const TURNS: &str = "SELECT member_id, message, ended_at FROM turn ORDER BY id";

/// Ends a turn of the session `session` at `now`. Returns whether it was
/// stored.
fn end_turn(db: &mut TempDatabase, session: &str, message: &str, now: i64) -> bool {
    let session = SessionId::new(session).unwrap();
    db.database_mut()
        .record_turn(
            &Caller::new(Some(&session), None),
            message,
            Timestamp::from_unix_millis(now),
        )
        .unwrap()
}

#[test]
fn turn_of_a_member_is_stored_with_its_final_message() {
    let mut db = two_buckets().unwrap();

    assert!(end_turn(
        &mut db,
        "a",
        "Done: parse() returns a Result.",
        20
    ));
    // An agent can end a turn without a message.
    assert!(end_turn(&mut db, "b", "", 30));
    assert!(end_turn(&mut db, "a", "Renamed the lexer.", 40));

    assert_eq!(
        db.rows(TURNS).unwrap(),
        [
            "1|Done: parse() returns a Result.|20",
            "2||30",
            "1|Renamed the lexer.|40"
        ]
    );
}

#[test]
fn other_context_of_a_member_and_an_agent_that_is_no_member_store_nothing() {
    let mut db = two_buckets().unwrap();
    let now = Timestamp::from_unix_millis(20);
    let (member, nested, pane) = (
        SessionId::new("a").unwrap(),
        SessionId::new("nested").unwrap(),
        PaneId::new("w1:p1").unwrap(),
    );

    // A subagent of the member.
    let subagent = Caller::new(Some(&member), None).with_subagent(Some("agent-7"));
    assert!(!db.database_mut().record_turn(&subagent, "x", now).unwrap());
    // Another session in the pane of the member.
    let nested = Caller::new(Some(&nested), Some(&pane));
    assert!(!db.database_mut().record_turn(&nested, "x", now).unwrap());
    assert!(!end_turn(&mut db, "stranger", "x", 20));

    assert!(db.rows(TURNS).unwrap().is_empty());
}
