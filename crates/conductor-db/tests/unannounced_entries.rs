//! Checks which entries for the whole bucket
//! `Database::unannounced_entries` finds new to a caller.

use conductor_core::entry::EntryId;
use conductor_core::id::SessionId;
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_db::Form;
use conductor_fixtures::db::{TempDatabase, two_buckets, write_finding};

/// Returns the IDs of the whole-bucket entries that are new to the caller.
fn unannounced(db: &TempDatabase, session: &str, subagent: Option<&str>) -> Vec<i64> {
    let session = SessionId::new(session).unwrap();
    let caller = Caller::new(Some(&session), None).with_subagent(subagent);
    let entries = db.database().unannounced_entries(&caller).unwrap();
    entries.iter().map(|entry| entry.id().as_row_id()).collect()
}

const NONE: [i64; 0] = [];

#[test]
fn entry_for_the_whole_bucket_is_new_to_the_other_member() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();
    write_finding(db.database_mut(), "c", "*", None).unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();

    // Entry 2 is for some files, entry 3 is in the other bucket. Newest first.
    assert_eq!(unannounced(&db, "b", None), [4, 1]);
    assert_eq!(unannounced(&db, "c", None), NONE);
    assert_eq!(unannounced(&db, "stranger", None), NONE);
    assert_eq!(db.rows("SELECT 1 FROM delivery").unwrap().len(), 0);
}

#[test]
fn entry_that_was_shown_in_any_form_is_not_new_any_more() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    let session = SessionId::new("b").unwrap();
    let caller = Caller::new(Some(&session), None);
    let now = Timestamp::from_unix_millis(20);

    // A hook shows the title of entry 1; `herdr-conductor get 2` gives entry 2.
    db.database_mut()
        .record(&caller, &[EntryId::from_row_id(1)], Form::Title, now)
        .unwrap();
    db.database_mut()
        .fetch_entry(&caller, EntryId::from_row_id(2), now)
        .unwrap();

    assert_eq!(unannounced(&db, "b", None), [3]);
    // `herdr-conductor get` lists all titles.
    db.database_mut().list_entries(&caller, now).unwrap();
    assert_eq!(unannounced(&db, "b", None), NONE);
}

#[test]
fn subagent_is_a_context_of_its_own() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    let session = SessionId::new("b").unwrap();
    let subagent = Caller::new(Some(&session), None).with_subagent(Some("agent-7"));

    db.database_mut()
        .record(
            &subagent,
            &[EntryId::from_row_id(1)],
            Form::Title,
            Timestamp::from_unix_millis(20),
        )
        .unwrap();

    assert_eq!(unannounced(&db, "b", Some("agent-7")), NONE);
    assert_eq!(unannounced(&db, "b", None), [1]);
    assert_eq!(unannounced(&db, "b", Some("agent-8")), [1]);
}

#[test]
fn member_is_not_told_what_it_wrote_in_this_conversation() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();

    assert_eq!(unannounced(&db, "a", None), NONE);
    // A subagent of the author has not seen it.
    assert_eq!(unannounced(&db, "a", Some("agent-1")), [1]);
}

#[test]
fn closed_entry_is_not_announced() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    write_finding(db.database_mut(), "a", "*", Some(1)).unwrap();

    assert_eq!(unannounced(&db, "b", None), [2]);
}
