//! Checks what `Database::entries`, `Database::list_entries` and
//! `Database::fetch_entry` return, and what they write into the delivery
//! log.

use std::path::Path;

use conductor_core::agent::AgentKind;
use conductor_core::delivery::Form;
use conductor_core::entry::{Entry, EntryId, EntryKind, NewEntry, Scope};
use conductor_core::id::{PaneId, SessionId, TerminalId};
use conductor_core::member::{Caller, Member, MemberIds};
use conductor_core::time::Timestamp;
use conductor_db::{Fetching, Listing};
use conductor_fixtures::db::{TempDatabase, two_buckets, write_entry};

/// An entry of kind `kind` for the whole bucket, with the fields it needs.
fn entry(kind: EntryKind, title: &str) -> NewEntry {
    let reason = (kind == EntryKind::Decision).then_some("the reason");
    let path = (kind == EntryKind::Doc).then_some(Path::new("/repo/docs/plan.md"));
    NewEntry::new(
        kind,
        title,
        "the statement",
        Scope::whole_bucket(),
        reason,
        path,
    )
    .unwrap()
}

/// Writes `entry` at time 10, as the agent with the session `session`.
fn write(db: &mut TempDatabase, session: &str, entry: &NewEntry, replaces: Option<i64>) {
    write_entry(db.database_mut(), session, entry, replaces, 10).unwrap();
}

/// Lists the entries at time 70, as the agent with the session `session`.
fn list(db: &mut TempDatabase, session: &str) -> Listing {
    let session = SessionId::new(session).unwrap();
    db.database_mut()
        .list_entries(
            &Caller::new(Some(&session), None),
            Timestamp::from_unix_millis(70),
        )
        .unwrap()
}

/// Fetches the entry `id` at time 80, as the agent with the session `session`.
fn fetch(db: &mut TempDatabase, session: &str, id: i64) -> Fetching {
    let session = SessionId::new(session).unwrap();
    db.database_mut()
        .fetch_entry(
            &Caller::new(Some(&session), None),
            EntryId::from_row_id(id),
            Timestamp::from_unix_millis(80),
        )
        .unwrap()
}

/// The IDs and the titles of a list.
fn titles(listing: &Listing) -> Vec<(i64, &str)> {
    let Listing::Entries(entries) = listing else {
        panic!("{listing:?}");
    };
    entries
        .iter()
        .map(|entry| (entry.id.as_row_id(), entry.title.as_str()))
        .collect()
}

const DELIVERIES: &str = "SELECT member_id, entry_id, form, at FROM delivery ORDER BY entry_id";

#[test]
fn list_has_the_open_entries_of_the_bucket_in_the_order_of_a_list() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", &entry(EntryKind::Finding, "wrong"), None);
    write(&mut db, "a", &entry(EntryKind::Doc, "plan"), None);
    write(&mut db, "b", &entry(EntryKind::Decision, "contract"), None);
    write(&mut db, "c", &entry(EntryKind::Decision, "elsewhere"), None);
    write(
        &mut db,
        "a",
        &entry(EntryKind::Finding, "corrected"),
        Some(1),
    );
    write(&mut db, "a", &entry(EntryKind::Finding, "newer"), None);

    let listing = list(&mut db, "b");

    // Entry 1 is closed, entry 4 in the other bucket; own entries are listed.
    assert_eq!(
        titles(&listing),
        [(3, "contract"), (6, "newer"), (5, "corrected"), (2, "plan")]
    );
}

#[test]
fn list_is_recorded_as_a_title_delivery_of_each_entry_in_it() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", &entry(EntryKind::Finding, "one"), None);
    write(&mut db, "b", &entry(EntryKind::Finding, "two"), None);
    write(&mut db, "c", &entry(EntryKind::Finding, "elsewhere"), None);

    list(&mut db, "b");

    // The reader is the member 2.
    assert_eq!(
        db.rows(DELIVERIES).unwrap(),
        ["2|1|title|70", "2|2|title|70"]
    );
}

#[test]
fn list_of_a_bucket_without_entries_is_empty() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "c", &entry(EntryKind::Finding, "elsewhere"), None);

    assert_eq!(list(&mut db, "a"), Listing::Entries(vec![]));
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn agent_that_is_no_member_gets_no_list() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", &entry(EntryKind::Finding, "one"), None);

    assert_eq!(list(&mut db, "stranger"), Listing::NotMember);
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn fetch_returns_the_entry_with_all_its_fields_and_is_recorded() {
    let mut db = two_buckets().unwrap();
    let decision = NewEntry::new(
        EntryKind::Decision,
        "parse() returns Result",
        "fn parse(s: &str) -> Result<Ast, ParseError>\nnever panics",
        Scope::new(["src/parser/*", "docs/grammar.md"]).unwrap(),
        Some("callers need the error position"),
        None,
    )
    .unwrap();
    write(&mut db, "a", &decision, None);

    let fetching = fetch(&mut db, "b", 1);

    // The author is the member that wrote the entry, as it is stored now.
    let author = Member::new(
        MemberIds::new(
            Some(PaneId::new("w1:p1").unwrap()),
            Some(TerminalId::new("term-of-w1:p1").unwrap()),
            Some(SessionId::new("a").unwrap()),
        ),
        AgentKind::Claude,
        // The time at which the fixture adds a member.
        Timestamp::from_unix_millis(1),
    );
    assert_eq!(
        fetching,
        Fetching::Found(Box::new(Entry {
            reason: Some("callers need the error position".to_owned()),
            author: Some(author),
            ..Entry::new(
                EntryId::from_row_id(1),
                EntryKind::Decision,
                "parse() returns Result",
                "fn parse(s: &str) -> Result<Ast, ParseError>\nnever panics",
                vec!["src/parser/*".to_owned(), "docs/grammar.md".to_owned()],
                Timestamp::from_unix_millis(10),
            )
        }))
    );
    assert_eq!(db.rows(DELIVERIES).unwrap(), ["2|1|fetched|80"]);
}

#[test]
fn fetch_of_a_doc_entry_has_the_path_of_its_document() {
    let mut db = two_buckets().unwrap();
    let doc = NewEntry::new(
        EntryKind::Doc,
        "migration plan",
        "steps and order",
        Scope::whole_bucket(),
        None,
        Some(Path::new("/repo/docs/plan.md")),
    )
    .unwrap();
    write(&mut db, "a", &doc, None);

    let Fetching::Found(found) = fetch(&mut db, "a", 1) else {
        panic!("the author can fetch its own entry");
    };

    assert_eq!(found.doc_path.as_deref(), Some("/repo/docs/plan.md"));
    assert_eq!(found.scope, ["*"]);
    assert!(!found.is_closed);
}

#[test]
fn fetch_of_a_replaced_entry_names_the_entry_that_replaced_it() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", &entry(EntryKind::Finding, "wrong"), None);
    write(
        &mut db,
        "b",
        &entry(EntryKind::Finding, "corrected"),
        Some(1),
    );

    let Fetching::Found(found) = fetch(&mut db, "b", 1) else {
        panic!("a closed entry can be fetched");
    };

    assert!(found.is_closed);
    assert_eq!(found.replaced_by, Some(EntryId::from_row_id(2)));
}

#[test]
fn entry_of_another_bucket_is_not_fetched() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "c", &entry(EntryKind::Finding, "elsewhere"), None);

    // Entry 1 is in the other bucket, and entry 99 does not exist.
    assert_eq!(fetch(&mut db, "a", 1), Fetching::NoSuchEntry);
    assert_eq!(fetch(&mut db, "a", 99), Fetching::NoSuchEntry);
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn agent_that_is_no_member_fetches_nothing() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", &entry(EntryKind::Finding, "one"), None);

    assert_eq!(fetch(&mut db, "stranger", 1), Fetching::NotMember);
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn entries_of_a_bucket_are_read_for_the_pane_without_a_delivery() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", &entry(EntryKind::Finding, "wrong"), None);
    write(&mut db, "b", &entry(EntryKind::Decision, "contract"), None);
    write(&mut db, "c", &entry(EntryKind::Finding, "elsewhere"), None);
    write(
        &mut db,
        "a",
        &entry(EntryKind::Finding, "corrected"),
        Some(1),
    );
    let buckets = db.database().buckets().unwrap();

    let backend = db.database().entries(buckets[0].id).unwrap();
    let frontend = db.database().entries(buckets[1].id).unwrap();

    let titles = |entries: &[Entry]| -> Vec<String> {
        entries
            .iter()
            .map(|entry| format!("{} {}", entry.id, entry.title))
            .collect()
    };
    assert_eq!(titles(&backend), ["2 contract", "4 corrected"]);
    assert_eq!(titles(&frontend), ["3 elsewhere"]);
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn recipients_of_an_entry_are_the_other_members_with_their_largest_form() {
    // The members `a` and `b` are in one bucket, and `c` in another.
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", &entry(EntryKind::Finding, "first"), None);
    write(&mut db, "a", &entry(EntryKind::Finding, "second"), None);
    let recipients = |db: &TempDatabase, id: i64| -> Vec<(String, Form)> {
        let recipients = db.database().recipients(EntryId::from_row_id(id)).unwrap();
        let named = recipients.iter().map(|recipient| {
            let pane = recipient.member.ids.pane_id.as_ref().unwrap();
            (pane.to_string(), recipient.form)
        });
        named.collect()
    };
    assert_eq!(recipients(&db, 1), []);

    // The author lists the entries too, which is no news to it.
    list(&mut db, "a");
    list(&mut db, "b");
    assert_eq!(recipients(&db, 1), [("w1:p2".to_owned(), Form::Title)]);
    assert_eq!(recipients(&db, 2), [("w1:p2".to_owned(), Form::Title)]);

    // One member got the first entry twice: its title, then all of it.
    fetch(&mut db, "b", 1);
    assert_eq!(recipients(&db, 1), [("w1:p2".to_owned(), Form::Fetched)]);
    assert_eq!(recipients(&db, 2), [("w1:p2".to_owned(), Form::Title)]);
    // An entry that does not exist reached nobody.
    assert_eq!(recipients(&db, 9), []);
}
