//! Checks what `Database::write_entry` stores.

use std::path::Path;

use conductor_core::bucket::BucketId;
use conductor_core::entry::{EntryId, EntryKind, NewEntry, Scope};
use conductor_core::id::{PaneId, SessionId};
use conductor_core::member::Caller;
use conductor_core::repository::Repository;
use conductor_core::time::Timestamp;
use conductor_db::Writing;
use conductor_fixtures::db::{TempDatabase, add_member, finding, write_entry};

fn write(
    db: &mut TempDatabase,
    session: &str,
    entry: &NewEntry,
    replaces: Option<i64>,
    at: i64,
) -> Writing {
    write_entry(db.database_mut(), session, entry, replaces, at).unwrap()
}

fn stored(id: i64) -> Writing {
    Writing::Stored(EntryId::from_row_id(id))
}

const ENTRIES: &str = "SELECT id, bucket_id, member_id, kind, title, statement, reason, scope,
                              doc_path, replaces, created_at, closed_at
                       FROM entry ORDER BY id";

#[test]
fn entry_is_stored_in_the_bucket_of_its_author_with_all_its_fields() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    let decision = NewEntry::new(
        EntryKind::Decision,
        "parse() returns Result",
        "fn parse(s: &str) -> Result<Ast, ParseError>",
        Scope::new(["src/parser/*", "docs/grammar.md"]).unwrap(),
        Some("callers need the error position"),
        None,
    )
    .unwrap();

    assert_eq!(write(&mut db, "a", &decision, None, 50), stored(1));

    assert_eq!(
        db.rows(ENTRIES).unwrap(),
        [concat!(
            "1|1|1|decision|parse() returns Result|fn parse(s: &str) -> Result<Ast, ParseError>|",
            r#"callers need the error position|["src/parser/*","docs/grammar.md"]|NULL|NULL|50|NULL"#
        )]
    );
}

#[test]
fn doc_entry_is_stored_with_the_path_of_its_document() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    let doc = NewEntry::new(
        EntryKind::Doc,
        "migration plan",
        "steps and order",
        Scope::whole_bucket(),
        None,
        Some(std::path::Path::new("/repo/docs/plan.md")),
    )
    .unwrap();

    assert_eq!(write(&mut db, "a", &doc, None, 50), stored(1));

    assert_eq!(
        db.rows("SELECT kind, doc_path, scope FROM entry").unwrap(),
        [r#"doc|/repo/docs/plan.md|["*"]"#]
    );
}

#[test]
fn agent_that_is_no_member_stores_nothing() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();

    assert_eq!(
        write(&mut db, "stranger", &finding("x"), None, 50),
        Writing::NoBucket
    );

    assert_eq!(db.rows(ENTRIES).unwrap().len(), 0);
}

#[test]
fn author_is_found_by_its_pane_when_its_session_is_not_stored() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    let (session, pane) = (
        SessionId::new("another").unwrap(),
        PaneId::new("w1:p1").unwrap(),
    );

    let writing = db
        .database_mut()
        .write_entry(
            &Caller::new(Some(&session), Some(&pane)),
            &finding("x"),
            None,
            Timestamp::from_unix_millis(50),
        )
        .unwrap();

    assert_eq!(writing, stored(1));
    assert_eq!(db.rows("SELECT member_id FROM entry").unwrap(), ["1"]);
}

#[test]
fn replacement_closes_the_entry_that_it_replaces() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    write(&mut db, "a", &finding("first"), None, 50);

    assert_eq!(
        write(&mut db, "a", &finding("corrected"), Some(1), 60),
        stored(2)
    );

    assert_eq!(
        db.rows("SELECT id, title, replaces, created_at, closed_at FROM entry ORDER BY id")
            .unwrap(),
        ["1|first|NULL|50|60", "2|corrected|1|60|NULL"]
    );
}

#[test]
fn entry_that_is_closed_already_is_not_replaced_again() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    write(&mut db, "a", &finding("first"), None, 50);
    write(&mut db, "a", &finding("second"), Some(1), 60);

    assert_eq!(
        write(&mut db, "a", &finding("third"), Some(1), 70),
        Writing::AlreadyClosed(EntryId::from_row_id(1))
    );

    assert_eq!(db.rows(ENTRIES).unwrap().len(), 2);
}

#[test]
fn entry_of_another_bucket_is_not_replaced() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    add_member(db.database_mut(), "w2", "frontend", "w2:p1", "b").unwrap();
    write(&mut db, "a", &finding("of the backend"), None, 50);

    // Entry 1 is in the other bucket, and entry 99 does not exist.
    for id in [1, 99] {
        assert_eq!(
            write(&mut db, "b", &finding("x"), Some(id), 60),
            Writing::NoSuchEntry(EntryId::from_row_id(id))
        );
    }

    assert_eq!(
        db.rows("SELECT id, closed_at FROM entry").unwrap(),
        ["1|NULL"]
    );
}

#[test]
fn entry_is_stored_and_read_with_the_root_of_its_scope() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    let in_repository = Repository::new(Path::new("/repo"))
        .scope(["lex.rs"], Path::new("/repo/src/parser"))
        .unwrap();
    let scoped = |scope| NewEntry::new(EntryKind::Finding, "t", "s", scope, None, None).unwrap();

    write(&mut db, "a", &scoped(in_repository), None, 10);
    // A scope that is made from patterns alone is named from `/`.
    write(&mut db, "a", &finding("for all"), None, 11);

    assert_eq!(
        db.rows("SELECT scope, root FROM entry ORDER BY id")
            .unwrap(),
        [r#"["src/parser/lex.rs"]|/repo"#, r#"["*"]|/"#]
    );
    let roots: Vec<String> = db
        .database()
        .entries(bucket)
        .unwrap()
        .iter()
        .map(|entry| format!("{} {}", entry.id(), entry.root()))
        .collect();
    assert_eq!(roots, ["2 /", "1 /repo"]);
}

// Entries of the user.

/// Returns a `doc` entry about the plan of `/repo`, for the files in `docs`.
fn plan_document() -> NewEntry {
    let root = Path::new("/repo");
    NewEntry::new(
        EntryKind::Doc,
        "Plan of the parser rewrite",
        "Read it before you change the grammar.",
        Repository::new(root).scope(["docs/*"], root).unwrap(),
        None,
        Some(&root.join("docs/plan.md")),
    )
    .unwrap()
}

/// Stores [`plan_document`] in `bucket` as the user does, at time `at`.
fn write_as_user(
    db: &mut TempDatabase,
    bucket: BucketId,
    replaces: Option<i64>,
    at: i64,
) -> Writing {
    db.database_mut()
        .write_user_entry(
            bucket,
            &plan_document(),
            replaces.map(EntryId::from_row_id),
            Timestamp::from_unix_millis(at),
        )
        .unwrap()
}

#[test]
fn entry_of_the_user_is_stored_without_an_author() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();

    let writing = write_as_user(&mut db, bucket, None, 7);

    assert_eq!(writing, Writing::Stored(EntryId::from_row_id(1)));
    assert_eq!(
        db.rows(ENTRIES).unwrap(),
        [
            "1|1|NULL|doc|Plan of the parser rewrite|Read it before you change the grammar.\
             |NULL|[\"docs/*\"]|/repo/docs/plan.md|NULL|7|NULL"
        ]
    );
    let entries = db.database().entries(bucket).unwrap();
    assert!(entries[0].author().is_none());
    assert_eq!(entries[0].author_label(), "the user");
}

#[test]
fn entry_of_the_user_is_new_to_every_member_of_the_bucket() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p2", "b").unwrap();
    write_as_user(&mut db, bucket, None, 7);
    let root = Path::new("/repo");
    let grammar = Repository::new(root)
        .file(&root.join("docs/grammar.md"))
        .unwrap();

    for session in ["a", "b"] {
        let session = SessionId::new(session).unwrap();
        let unread = db
            .database()
            .unread_entries(&Caller::new(Some(&session), None), &grammar)
            .unwrap();
        assert_eq!(unread.len(), 1, "{session}");
    }
}

#[test]
fn entry_of_the_user_for_a_bucket_that_does_not_exist_is_not_stored() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();

    let writing = write_as_user(&mut db, BucketId::from_row_id(9), None, 7);

    assert_eq!(writing, Writing::NoBucket);
    assert!(db.rows(ENTRIES).unwrap().is_empty());
}

#[test]
fn entry_of_the_user_replaces_an_open_entry_of_the_bucket() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    let other = add_member(db.database_mut(), "w2", "frontend", "w2:p1", "c").unwrap();
    // The entry 1 is of an agent, the entry 2 is in another bucket.
    assert_eq!(write(&mut db, "a", &finding("old"), None, 5), stored(1));
    assert_eq!(
        write(&mut db, "c", &finding("elsewhere"), None, 5),
        stored(2)
    );
    let entry = |id| EntryId::from_row_id(id);

    assert_eq!(
        write_as_user(&mut db, bucket, Some(1), 7),
        Writing::Stored(entry(3))
    );
    assert_eq!(
        write_as_user(&mut db, bucket, Some(1), 8),
        Writing::AlreadyClosed(entry(1))
    );
    assert_eq!(
        write_as_user(&mut db, bucket, Some(2), 8),
        Writing::NoSuchEntry(entry(2))
    );

    assert_eq!(
        db.rows("SELECT id, member_id, replaces, closed_at FROM entry ORDER BY id")
            .unwrap(),
        ["1|1|NULL|7", "2|2|NULL|NULL", "3|NULL|1|NULL"]
    );
    assert_eq!(db.database().entries(other).unwrap().len(), 1);
}
