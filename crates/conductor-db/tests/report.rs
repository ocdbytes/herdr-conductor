//! Checks that `Database::report` reads what the delivery report counts.

use conductor_core::entry::EntryId;
use conductor_core::id::{HerdrWorkspaceId, SessionId};
use conductor_core::member::Caller;
use conductor_core::reconcile::Snapshot;
use conductor_core::time::Timestamp;
use conductor_db::Form;
use conductor_fixtures::db::{TempDatabase, two_buckets, write_finding};

fn at(millis: i64) -> Timestamp {
    Timestamp::from_unix_millis(millis)
}

/// The bucket `backend` of [`two_buckets`], after the member `a` wrote two
/// findings in a turn, and the member `b` got both as a title, fetched the
/// first and was given the second in full.
fn used_bucket() -> TempDatabase {
    let mut db = two_buckets().unwrap();
    let (a, b) = (SessionId::new("a").unwrap(), SessionId::new("b").unwrap());
    let (a, b) = (Caller::new(Some(&a), None), Caller::new(Some(&b), None));
    let database = db.database_mut();
    // The fixture writes at time 10.
    write_finding(database, "a", "*", None).unwrap();
    write_finding(database, "a", "src/*", None).unwrap();
    database.record_turn(&a, "Done.", at(12)).unwrap();
    database.list_entries(&b, at(20)).unwrap();
    database
        .fetch_entry(&b, EntryId::from_row_id(1), at(30))
        .unwrap();
    database
        .record(&b, &[EntryId::from_row_id(2)], Form::Pushed, at(40))
        .unwrap();
    db
}

#[test]
fn report_counts_the_entries_the_deliveries_and_the_turns_of_each_bucket() {
    let db = used_bucket();

    let reports = db.database().report().unwrap();

    assert_eq!(reports.len(), 2);
    assert_eq!(
        reports[0].to_string(),
        "\
Bucket backend (workspace my project)
  agents   2
  turns    1, of which 1 wrote an entry
  entries  2: 2 finding

  Reached another agent
    as a title             2 of 2
    in full before a tool  1
    in full with get       1
    reached nobody         0

  Titles that were then read in full  1 of 2
  Time from write to first delivery   median under 1 min
"
    );
    // The bucket of the other workspace has none of these rows.
    assert_eq!(
        reports[1].to_string(),
        "Bucket frontend (workspace my project)\n  agents   1\n  turns    0, of which 0 wrote an entry\n  entries  0\n"
    );
}

#[test]
fn bucket_of_a_closed_workspace_comes_last_and_says_so() {
    let mut db = used_bucket();
    // Herdr has closed `w1`, the workspace of `backend`.
    let open = HerdrWorkspaceId::new("w2").unwrap();
    db.database_mut()
        .reconcile(&Snapshot::new(&[], &[&open]), at(50))
        .unwrap();

    let reports = db.database().report().unwrap();

    let first_lines: Vec<String> = reports
        .iter()
        .map(|report| report.to_string().lines().next().unwrap().to_owned())
        .collect();
    assert_eq!(
        first_lines,
        [
            "Bucket frontend (workspace my project)",
            "Bucket backend (workspace my project, closed)"
        ]
    );
}

#[test]
fn database_without_a_bucket_has_no_report() {
    let db = TempDatabase::new().unwrap();

    assert!(db.database().report().unwrap().is_empty());
}
