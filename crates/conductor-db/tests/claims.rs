//! Checks when a claim stops being live: at the end of a turn of its author,
//! when its author has no pane, and when its time is over.

use std::path::Path;
use std::time::{Duration, SystemTime};

use conductor_core::entry::{EntryId, EntryKind, NewEntry};
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::Caller;
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_core::repository::Repository;
use conductor_core::time::Timestamp;
use conductor_db::{Fetching, Writing};
use conductor_fixtures::db::{TempDatabase, add_member, finding, write_entry};

/// A file that the claims of these tests cover.
const LEXER: &str = "src/parser/lex.rs";

const CLAIMS: &str = "SELECT id, member_id, kind, closed_at FROM entry ORDER BY id";

/// Returns a claim of the files in `src/parser`. It lasts `lasts`, or the
/// usual time.
fn claim(lasts: Option<&str>) -> NewEntry {
    let root = Path::new("/repo");
    let claim = NewEntry::new(
        EntryKind::Claim,
        "rewriting the lexer",
        "token type changes",
        Repository::new(root).scope(["src/parser/*"], root).unwrap(),
        None,
        None,
    )
    .unwrap();
    match lasts {
        Some(time) => claim.lasting(time.parse().unwrap()).unwrap(),
        None => claim,
    }
}

/// Returns the time `minutes` minutes before now. The view of live entries
/// reads the clock, so the tests of the time limit do too.
fn minutes_ago(minutes: u64) -> Timestamp {
    Timestamp::from(SystemTime::now() - Duration::from_secs(minutes * 60))
}

fn at(millis: i64) -> Timestamp {
    Timestamp::from_unix_millis(millis)
}

/// The bucket `backend` with the members `a` in `w1:p1` and `b` in `w1:p2`.
fn two_members() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p2", "b").unwrap();
    db
}

/// Stores `entry` as the member with the session `session`, at `now`.
fn write(db: &mut TempDatabase, session: &str, entry: &NewEntry, now: Timestamp) -> EntryId {
    let writing = write_entry(
        db.database_mut(),
        session,
        entry,
        None,
        now.as_unix_millis(),
    );
    match writing.unwrap() {
        Writing::Stored(id) => id,
        other => panic!("the entry is not stored: {other:?}"),
    }
}

/// Ends a turn of the member with the session `session` at time 90.
fn end_turn(db: &mut TempDatabase, session: &str, subagent: Option<&str>) -> usize {
    let session = SessionId::new(session).unwrap();
    let caller = Caller::new(Some(&session), None).with_subagent(subagent);
    db.database_mut().release_claims(&caller, at(90)).unwrap()
}

/// Returns the IDs of the entries that cover [`LEXER`] and are new to `b`.
fn unread_by_b(db: &TempDatabase) -> Vec<EntryId> {
    let session = SessionId::new("b").unwrap();
    let root = Path::new("/repo");
    let file = Repository::new(root).file(&root.join(LEXER)).unwrap();
    let entries = db
        .database()
        .unread_entries(&Caller::new(Some(&session), None), &file)
        .unwrap();
    entries.iter().map(|entry| entry.id()).collect()
}

#[test]
fn claim_is_stored_with_the_time_at_which_it_is_over() {
    let mut db = two_members();

    write(&mut db, "a", &claim(None), at(1_000));
    write(&mut db, "a", &claim(Some("45m")), at(1_000));
    write(&mut db, "a", &finding("tests need a flag"), at(1_000));

    assert_eq!(
        db.rows("SELECT kind, expires_at FROM entry ORDER BY id")
            .unwrap(),
        [
            format!("claim|{}", 1_000 + 4 * 60 * 60_000),
            format!("claim|{}", 1_000 + 45 * 60_000),
            "finding|NULL".to_owned()
        ]
    );
}

#[test]
fn claim_is_given_to_another_member_that_changes_a_file_of_it() {
    let mut db = two_members();

    let id = write(&mut db, "a", &claim(None), minutes_ago(1));

    assert_eq!(unread_by_b(&db), [id]);
    let bucket = db.database().buckets().unwrap()[0].id();
    assert_eq!(db.database().entries(bucket).unwrap().len(), 1);
}

#[test]
fn claim_whose_time_is_over_is_not_live() {
    let mut db = two_members();
    // Five hours ago: the usual four hours are over, twelve are not.
    let over = write(&mut db, "a", &claim(None), minutes_ago(5 * 60));
    let long = write(&mut db, "a", &claim(Some("12h")), minutes_ago(5 * 60));

    assert_eq!(unread_by_b(&db), [long]);
    let bucket = db.database().buckets().unwrap()[0].id();
    let listed = db.database().entries(bucket).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id(), long);

    // In full, the claim reads as closed. No row was changed for that.
    let session = SessionId::new("b").unwrap();
    let fetching = db
        .database_mut()
        .fetch_entry(&Caller::new(Some(&session), None), over, minutes_ago(0))
        .unwrap();
    let Fetching::Found(entry) = fetching else {
        panic!("the claim is not found: {fetching:?}");
    };
    assert!(entry.is_closed());
    assert_eq!(
        db.rows("SELECT count(*) FROM entry WHERE closed_at IS NOT NULL")
            .unwrap(),
        ["0"]
    );
}

#[test]
fn end_of_a_turn_closes_the_claims_of_that_member_only() {
    let mut db = two_members();
    write(&mut db, "a", &claim(None), at(10));
    write(&mut db, "a", &finding("tests need a flag"), at(10));
    write(&mut db, "a", &claim(Some("45m")), at(10));
    write(&mut db, "b", &claim(None), at(10));

    assert_eq!(end_turn(&mut db, "a", None), 2);

    assert_eq!(
        db.rows(CLAIMS).unwrap(),
        [
            "1|1|claim|90",
            "2|1|finding|NULL",
            "3|1|claim|90",
            "4|2|claim|NULL"
        ]
    );
    // A second end of a turn has nothing left to close.
    assert_eq!(end_turn(&mut db, "a", None), 0);
}

#[test]
fn end_of_a_turn_of_a_subagent_or_of_no_member_closes_nothing() {
    let mut db = two_members();
    write(&mut db, "a", &claim(None), at(10));

    assert_eq!(end_turn(&mut db, "a", Some("agent-7")), 0);
    assert_eq!(end_turn(&mut db, "stranger", None), 0);

    assert_eq!(db.rows(CLAIMS).unwrap(), ["1|1|claim|NULL"]);
}

#[test]
fn claims_of_a_member_whose_pane_is_gone_are_closed() {
    let mut db = two_members();
    write(&mut db, "a", &claim(None), at(10));
    write(&mut db, "a", &finding("tests need a flag"), at(10));
    write(&mut db, "b", &claim(None), at(10));
    // Herdr has only the pane of `b` now.
    let workspace = HerdrWorkspaceId::new("w1").unwrap();
    let pane = PaneId::new("w1:p2").unwrap();
    let terminal = TerminalId::new("term-of-w1:p2").unwrap();

    db.database_mut()
        .reconcile(
            &Snapshot::new(&[LivePane::new(&pane, &terminal)], &[&workspace]),
            at(70),
        )
        .unwrap();

    assert_eq!(
        db.rows(CLAIMS).unwrap(),
        ["1|1|claim|70", "2|1|finding|NULL", "3|2|claim|NULL"]
    );
}
