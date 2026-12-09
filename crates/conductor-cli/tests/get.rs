//! Runs the get command against a database in a temporary folder.

use std::path::Path;

use conductor_cli::get::{self, Error};
use conductor_core::entry::{EntryId, EntryKind, NewEntry, Scope};
use conductor_core::id::SessionId;
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_fixtures::db::{TempDatabase, add_member, write_entry};

/// A database with one bucket whose members have the sessions `a` and `b`.
fn bucket() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p2", "b").unwrap();
    db
}

/// Writes `entry` as the agent with the session `a`.
fn write(db: &mut TempDatabase, entry: &NewEntry, replaces: Option<i64>) {
    write_entry(db.database_mut(), "a", entry, replaces, 10).unwrap();
}

fn finding(title: &str) -> NewEntry {
    NewEntry::new(
        EntryKind::Finding,
        title,
        "cargo test --features slow",
        Scope::whole_bucket(),
        None,
        None,
    )
    .unwrap()
}

fn decision() -> NewEntry {
    NewEntry::new(
        EntryKind::Decision,
        "parse() returns Result",
        "fn parse(s: &str) -> Result<Ast, ParseError>\nIt never panics.",
        Scope::new(["src/parser/*", "docs/grammar.md"]).unwrap(),
        Some("callers need the error position"),
        None,
    )
    .unwrap()
}

/// Runs `herdr-conductor get` as the agent with the session `session`.
fn get(db: &mut TempDatabase, session: &str, entry: Option<i64>) -> Result<String, Error> {
    let session = SessionId::new(session).unwrap();
    get::run(
        entry.map(EntryId::from_row_id),
        &Caller::new(Some(&session), None),
        db.database_mut(),
        Timestamp::from_unix_millis(70),
    )
}

fn message(error: &Error) -> String {
    conductor_core::error::describe(error)
}

#[test]
fn list_has_one_line_for_each_entry_with_the_scopes_in_one_column() {
    let mut db = bucket();
    write(&mut db, &finding("integration tests need a flag"), None);
    write(&mut db, &decision(), None);

    let list = get(&mut db, "b", None).unwrap();

    assert_eq!(
        list,
        "   2  decision  parse() returns Result         src/parser/*, docs/grammar.md\n   \
            1  finding   integration tests need a flag  *\n"
    );
}

#[test]
fn bucket_without_entries_says_so() {
    let mut db = bucket();

    assert_eq!(
        get(&mut db, "b", None).unwrap(),
        "no entries in this bucket\n"
    );
}

#[test]
fn entry_is_printed_in_full_with_the_statement_last() {
    let mut db = bucket();
    write(&mut db, &decision(), None);

    let entry = get(&mut db, "b", Some(1)).unwrap();

    assert_eq!(
        entry,
        "entry 1: decision\n\
         title: parse() returns Result\n\
         scope: src/parser/*, docs/grammar.md\n\
         reason: callers need the error position\n\
         by: w1:p1 (claude)\n\
         \n\
         fn parse(s: &str) -> Result<Ast, ParseError>\n\
         It never panics.\n"
    );
}

#[test]
fn doc_entry_is_printed_with_the_path_of_its_document() {
    let mut db = bucket();
    let doc = NewEntry::new(
        EntryKind::Doc,
        "migration plan",
        "steps and order",
        Scope::whole_bucket(),
        None,
        Some(Path::new("/repo/docs/plan.md")),
    )
    .unwrap();
    write(&mut db, &doc, None);

    assert_eq!(
        get(&mut db, "b", Some(1)).unwrap(),
        "entry 1: doc\ntitle: migration plan\nscope: *\ndocument: /repo/docs/plan.md\n\
         by: w1:p1 (claude)\n\n\
         steps and order\n"
    );
}

#[test]
fn replaced_entry_is_printed_with_the_entry_that_replaced_it() {
    let mut db = bucket();
    write(&mut db, &finding("wrong"), None);
    write(&mut db, &finding("corrected"), Some(1));

    let entry = get(&mut db, "b", Some(1)).unwrap();

    assert_eq!(
        entry,
        "entry 1: finding\ntitle: wrong\nscope: *\nby: w1:p1 (claude)\n\
         status: closed, replaced by entry 2\n\n\
         cargo test --features slow\n"
    );
    // The list has only the entry that is open.
    assert_eq!(
        get(&mut db, "b", None).unwrap(),
        "   2  finding   corrected  *\n"
    );
}

#[test]
fn agent_that_is_no_member_is_refused() {
    let mut db = bucket();
    write(&mut db, &finding("one"), None);

    for entry in [None, Some(1)] {
        let error = get(&mut db, "stranger", entry).unwrap_err();
        assert_eq!(message(&error), "this agent is not in a bucket");
    }
}

#[test]
fn entry_that_is_not_in_the_bucket_is_named_in_the_message() {
    let mut db = bucket();

    let error = get(&mut db, "b", Some(9)).unwrap_err();

    assert!(matches!(error, Error::NoSuchEntry(_)), "{error:?}");
    assert_eq!(
        message(&error),
        "entry 9 is not in the bucket of this agent"
    );
}
