//! Checks which entries `Database::unread_entries` finds new to a caller,
//! and what `Database::record` writes into the delivery log.

use std::path::Path;

use conductor_core::entry::{Entry, EntryId};
use conductor_core::id::{PaneId, SessionId};
use conductor_core::member::Caller;
use conductor_core::repository::{RepoFile, Repository};
use conductor_core::time::Timestamp;
use conductor_db::Form;
use conductor_fixtures::db::{TempDatabase, two_buckets, write_finding};

/// A file that the scope `src/parser/*` covers.
const LEXER: &str = "src/parser/lex.rs";

/// A caller of these tests: a session, and the subagent that it is, if any.
#[derive(Clone, Copy)]
struct Who {
    session: &'static str,
    subagent: Option<&'static str>,
}

const A: Who = Who {
    session: "a",
    subagent: None,
};
const B: Who = Who {
    session: "b",
    subagent: None,
};
/// A subagent of the member with the session `b`.
const B_SUBAGENT: Who = Who {
    session: "b",
    subagent: Some("agent-7"),
};

/// Returns the file `path` of a repository.
fn repo_file(path: &str) -> RepoFile {
    let root = Path::new("/repo");
    Repository::new(root).file(&root.join(path)).unwrap()
}

/// Returns the IDs of the entries that cover `file` and are new to `who`.
fn unread(db: &TempDatabase, who: Who, file: &str) -> Vec<i64> {
    let session = SessionId::new(who.session).unwrap();
    let caller = Caller::new(Some(&session), None).with_subagent(who.subagent);
    let entries = db
        .database()
        .unread_entries(&caller, &repo_file(file))
        .unwrap();
    entries.iter().map(|entry| entry.id().as_row_id()).collect()
}

/// Records at time 20 that `who` was given the entries `ids` in full.
fn push(db: &mut TempDatabase, who: Who, ids: &[i64]) {
    let session = SessionId::new(who.session).unwrap();
    let caller = Caller::new(Some(&session), None).with_subagent(who.subagent);
    let ids: Vec<EntryId> = ids.iter().copied().map(EntryId::from_row_id).collect();
    db.database_mut()
        .record(&caller, &ids, Form::Pushed, Timestamp::from_unix_millis(20))
        .unwrap();
}

const DELIVERIES: &str = "SELECT member_id, entry_id, form, at, ifnull(context, 'none')
                          FROM delivery ORDER BY rowid";

#[test]
fn entry_that_covers_the_file_is_new_to_the_other_member_of_the_bucket() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();

    assert_eq!(unread(&db, B, LEXER), [1]);
    // Another file, and a member of another bucket.
    assert_eq!(unread(&db, B, "src/main.rs"), [0i64; 0]);
    let c = Who {
        session: "c",
        subagent: None,
    };
    assert_eq!(unread(&db, c, LEXER), [0i64; 0]);
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn entries_are_in_the_order_of_a_list_and_closed_ones_are_left_out() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();
    write_finding(db.database_mut(), "a", "src/parser/lex.rs", None).unwrap();
    write_finding(db.database_mut(), "a", "src/*", Some(1)).unwrap();

    let session = SessionId::new("b").unwrap();
    let entries: Vec<Entry> = db
        .database()
        .unread_entries(&Caller::new(Some(&session), None), &repo_file(LEXER))
        .unwrap();

    // Entry 1 is replaced. The newest of a kind is first.
    let ids: Vec<i64> = entries.iter().map(|entry| entry.id().as_row_id()).collect();
    assert_eq!(ids, [3, 2]);
    assert_eq!(entries[0].author_label(), "w1:p1 (claude)");
}

#[test]
fn entry_for_the_whole_bucket_is_not_given_for_a_file() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();

    assert_eq!(unread(&db, B, LEXER), [0i64; 0]);
}

#[test]
fn entry_that_was_given_in_full_is_not_new_any_more() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();
    write_finding(db.database_mut(), "a", "src/parser/lex.rs", None).unwrap();

    push(&mut db, B, &[1]);

    assert_eq!(unread(&db, B, LEXER), [2]);
    assert_eq!(db.rows(DELIVERIES).unwrap(), ["2|1|pushed|20|none"]);
}

#[test]
fn title_of_an_entry_does_not_make_it_read_but_fetching_it_does() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();
    write_finding(db.database_mut(), "a", "src/parser/lex.rs", None).unwrap();
    let session = SessionId::new("b").unwrap();
    let caller = Caller::new(Some(&session), None);
    let now = Timestamp::from_unix_millis(20);

    // `herdr-conductor get` lists both titles; `herdr-conductor get 2` gives entry 2.
    db.database_mut().list_entries(&caller, now).unwrap();
    assert_eq!(unread(&db, B, LEXER), [2, 1]);
    db.database_mut()
        .fetch_entry(&caller, EntryId::from_row_id(2), now)
        .unwrap();

    assert_eq!(unread(&db, B, LEXER), [1]);
}

#[test]
fn subagent_is_a_context_of_its_own() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();

    push(&mut db, B_SUBAGENT, &[1]);

    assert_eq!(db.rows(DELIVERIES).unwrap(), ["2|1|pushed|20|agent-7"]);
    // The subagent has the entry. Its conversation and another subagent do not.
    assert_eq!(unread(&db, B_SUBAGENT, LEXER), [0i64; 0]);
    assert_eq!(unread(&db, B, LEXER), [1]);
    let other = Who {
        session: "b",
        subagent: Some("agent-8"),
    };
    assert_eq!(unread(&db, other, LEXER), [1]);

    // And the other way round.
    push(&mut db, B, &[1]);
    assert_eq!(unread(&db, B, LEXER), [0i64; 0]);
    assert_eq!(unread(&db, other, LEXER), [1]);
}

#[test]
fn other_session_in_the_pane_of_a_member_is_a_context_of_its_own() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();
    // An agent that the member runs in its shell tool: own session, same pane.
    let (nested, pane) = (
        SessionId::new("nested").unwrap(),
        PaneId::new("w1:p2").unwrap(),
    );
    let caller = Caller::new(Some(&nested), Some(&pane));

    let lexer = repo_file(LEXER);
    let new = db.database().unread_entries(&caller, &lexer).unwrap();
    db.database_mut()
        .record(
            &caller,
            &[new[0].id()],
            Form::Pushed,
            Timestamp::from_unix_millis(20),
        )
        .unwrap();

    assert_eq!(db.rows(DELIVERIES).unwrap(), ["2|1|pushed|20|nested"]);
    assert_eq!(
        db.database().unread_entries(&caller, &lexer).unwrap().len(),
        0
    );
    assert_eq!(unread(&db, B, LEXER), [1]);
}

#[test]
fn member_does_not_get_what_it_wrote_in_this_conversation() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();

    assert_eq!(unread(&db, A, LEXER), [0i64; 0]);
    // A subagent of the author has not seen it.
    let subagent = Who {
        session: "a",
        subagent: Some("agent-1"),
    };
    assert_eq!(unread(&db, subagent, LEXER), [1]);
}

#[test]
fn agent_that_is_no_member_has_no_new_entries_and_records_nothing() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "a", "src/parser/*", None).unwrap();
    let stranger = Who {
        session: "stranger",
        subagent: None,
    };

    assert_eq!(unread(&db, stranger, LEXER), [0i64; 0]);
    push(&mut db, stranger, &[1]);
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn entry_of_another_bucket_is_not_recorded() {
    let mut db = two_buckets().unwrap();
    write_finding(db.database_mut(), "c", "src/parser/*", None).unwrap();

    push(&mut db, B, &[1, 99]);

    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}
