//! Checks the turns that `Database::turns` returns, and the entries of each.

use conductor_core::bucket::BucketId;
use conductor_core::entry::{Entry, EntryId};
use conductor_core::id::SessionId;
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_core::turn::Turn;
use conductor_fixtures::db::{TempDatabase, finding, two_buckets, write_entry};

/// The bucket `backend` of [`two_buckets`], with the sessions `a` and `b`.
const BACKEND: BucketId = BucketId::from_row_id(1);
/// The bucket `frontend` of [`two_buckets`], with the session `c`.
const FRONTEND: BucketId = BucketId::from_row_id(2);

/// Ends a turn of the session `session` at `now`.
fn end_turn(db: &mut TempDatabase, session: &str, message: &str, now: i64) {
    let session = SessionId::new(session).unwrap();
    let stored = db
        .database_mut()
        .record_turn(
            &Caller::new(Some(&session), None),
            message,
            Timestamp::from_unix_millis(now),
        )
        .unwrap();
    assert!(stored);
}

/// Writes a finding at `now`, as the session `session`. `replaces` is the ID
/// of an entry that the finding corrects.
fn write(db: &mut TempDatabase, session: &str, replaces: Option<i64>, now: i64) {
    write_entry(
        db.database_mut(),
        session,
        &finding("a title"),
        replaces,
        now,
    )
    .unwrap();
}

fn turns(db: &TempDatabase, bucket: BucketId, limit: usize) -> Vec<Turn> {
    db.database().turns(bucket, limit).unwrap()
}

/// What [`summary`] has for a message that was removed.
const REMOVED: &str = "<removed>";

/// Returns the message of each turn with the IDs of its entries.
fn summary(turns: &[Turn]) -> Vec<(&str, Vec<i64>)> {
    let ids = |entries: &[Entry]| entries.iter().map(|entry| entry.id.as_row_id()).collect();
    turns
        .iter()
        .map(|turn| {
            (
                turn.message.as_deref().unwrap_or(REMOVED),
                ids(&turn.entries),
            )
        })
        .collect()
}

#[test]
fn turns_of_a_bucket_are_returned_newest_first_with_their_members() {
    let mut db = two_buckets().unwrap();
    end_turn(&mut db, "a", "first of a", 20);
    end_turn(&mut db, "b", "first of b", 30);
    end_turn(&mut db, "a", "second of a", 40);
    end_turn(&mut db, "c", "a turn in the other bucket", 50);

    let turns = turns(&db, BACKEND, 10);

    let shown: Vec<(String, &str, i64)> = turns
        .iter()
        .map(|turn| {
            (
                turn.member.label(),
                turn.message.as_deref().unwrap(),
                turn.ended_at.as_unix_millis(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("w1:p1 (claude)".to_owned(), "second of a", 40),
            ("w1:p2 (claude)".to_owned(), "first of b", 30),
            ("w1:p1 (claude)".to_owned(), "first of a", 20),
        ]
    );
}

#[test]
fn entries_of_a_turn_are_those_that_the_member_wrote_after_its_turn_before() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", None, 10); // entry 1
    write(&mut db, "b", None, 12); // entry 2
    end_turn(&mut db, "a", "first of a", 20);
    write(&mut db, "a", None, 25); // entry 3
    write(&mut db, "a", None, 30); // entry 4
    end_turn(&mut db, "b", "first of b", 35);
    end_turn(&mut db, "a", "second of a", 40);
    end_turn(&mut db, "a", "a turn without entries", 50);

    assert_eq!(
        summary(&turns(&db, BACKEND, 10)),
        [
            ("a turn without entries", vec![]),
            ("second of a", vec![3, 4]),
            ("first of b", vec![2]),
            ("first of a", vec![1]),
        ]
    );
}

#[test]
fn entry_that_was_replaced_later_stays_with_its_turn() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", None, 10); // entry 1
    end_turn(&mut db, "a", "first of a", 20);
    write(&mut db, "a", Some(1), 30); // entry 2 replaces entry 1
    end_turn(&mut db, "a", "second of a", 40);

    let turns = turns(&db, BACKEND, 10);

    assert_eq!(
        summary(&turns),
        [("second of a", vec![2]), ("first of a", vec![1])]
    );
    let replaced = &turns[1].entries[0];
    assert!(replaced.is_closed);
    assert_eq!(replaced.replaced_by, Some(EntryId::from_row_id(2)));
}

#[test]
fn oldest_turn_that_is_returned_does_not_take_the_entries_of_older_turns() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", None, 10); // entry 1
    end_turn(&mut db, "a", "first of a", 20);
    write(&mut db, "a", None, 30); // entry 2
    end_turn(&mut db, "a", "second of a", 40);

    assert_eq!(summary(&turns(&db, BACKEND, 1)), [("second of a", vec![2])]);
}

#[test]
fn bucket_without_turns_has_none() {
    let mut db = two_buckets().unwrap();
    end_turn(&mut db, "a", "first of a", 20);

    assert!(turns(&db, FRONTEND, 10).is_empty());
    assert!(turns(&db, BucketId::from_row_id(99), 10).is_empty());
}

// Removing the message of a turn.

#[test]
fn message_of_a_turn_can_be_removed_and_the_turn_keeps_its_time_and_its_entries() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", None, 10);
    end_turn(&mut db, "a", "the key is sk-123", 20);
    write(&mut db, "a", None, 30);
    end_turn(&mut db, "a", "second", 40);
    let first = turns(&db, BACKEND, 10)[1].id;

    assert!(db.database_mut().remove_message(first).unwrap());

    let after = turns(&db, BACKEND, 10);
    assert_eq!(summary(&after), [("second", vec![2]), (REMOVED, vec![1])]);
    assert_eq!(after[1].ended_at, Timestamp::from_unix_millis(20));
    assert_eq!(
        db.rows("SELECT count(*) FROM turn WHERE message LIKE '%sk-123%'")
            .unwrap(),
        ["0"]
    );
    // Nothing is left to remove, and a turn that does not exist has none.
    assert!(!db.database_mut().remove_message(first).unwrap());
    let unknown = conductor_core::turn::TurnId::from_row_id(99);
    assert!(!db.database_mut().remove_message(unknown).unwrap());
}

#[test]
fn removed_message_is_not_in_the_files_of_the_database_any_more() {
    let mut db = two_buckets().unwrap();
    // Longer than a page, so that SQLite stores a part of it on pages of
    // its own.
    let secret = format!("the key is sk-123 {}", "x".repeat(10_000));
    end_turn(&mut db, "a", &secret, 20);
    let files = |db: &TempDatabase| {
        let log = format!("{}-wal", db.path().display());
        let mut bytes = std::fs::read(db.path()).unwrap();
        bytes.extend(std::fs::read(log).unwrap_or_default());
        String::from_utf8_lossy(&bytes).into_owned()
    };
    assert!(files(&db).contains("sk-123"));
    let turn = turns(&db, BACKEND, 10)[0].id;

    db.database_mut().remove_message(turn).unwrap();

    let after = files(&db);
    assert!(!after.contains("sk-123"));
    assert!(!after.contains("xxxxxxxx"));
}

/// One day in milliseconds.
const DAY: i64 = 24 * 60 * 60 * 1000;

#[test]
fn messages_of_turns_older_than_the_limit_are_removed_when_a_turn_is_stored() {
    let mut db = two_buckets().unwrap();
    write(&mut db, "a", None, DAY - 5);
    end_turn(&mut db, "a", "one day old", DAY);
    end_turn(&mut db, "b", "one day and a bit", DAY + 1);
    end_turn(&mut db, "a", "ten days", 10 * DAY);

    // 30 days after the second turn, to the millisecond: it is not older.
    end_turn(&mut db, "b", "new", 31 * DAY + 1);

    assert_eq!(
        summary(&turns(&db, BACKEND, 10)),
        [
            ("new", vec![]),
            ("ten days", vec![]),
            ("one day and a bit", vec![]),
            (REMOVED, vec![1]),
        ]
    );
}

#[test]
fn reconcile_removes_the_messages_of_turns_older_than_the_limit() {
    let mut db = two_buckets().unwrap();
    end_turn(&mut db, "a", "old", DAY);
    end_turn(&mut db, "a", "newer", 20 * DAY);
    let workspace = conductor_core::id::HerdrWorkspaceId::new("w1").unwrap();

    db.database_mut()
        .reconcile(
            &conductor_core::reconcile::Snapshot::new(&[], &[&workspace]),
            Timestamp::from_unix_millis(40 * DAY),
        )
        .unwrap();

    assert_eq!(
        summary(&turns(&db, BACKEND, 10)),
        [("newer", vec![]), (REMOVED, vec![])]
    );
}
