//! Checks what `Database::create_bucket` writes.

use conductor_core::agent::AgentKind;
use conductor_core::bucket::{Bucket, BucketId, BucketName};
use conductor_core::hook::Source;
use conductor_core::id::{PaneId, SessionId, TerminalId};
use conductor_core::member::{Arrival, NewMember};
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_db::{Creation, Membership};
use conductor_fixtures::db::TempDatabase;
use conductor_fixtures::herdr::workspace_id;

/// Creates the bucket `name` in `workspace` at time 10.
fn create(db: &mut TempDatabase, workspace: &str, name: &str) -> Creation {
    let (w1, w2) = (workspace_id("w1"), workspace_id("w2"));
    db.database_mut()
        .create_bucket(
            &NewWorkspace::new(&workspace_id(workspace), "/repo", "my project"),
            &BucketName::new(name).unwrap(),
            &Snapshot::new(&[], &[&w1, &w2]),
            Timestamp::from_unix_millis(10),
        )
        .unwrap()
}

fn bucket(id: i64, name: &str, workspace: &str) -> Bucket {
    Bucket::new(
        BucketId::from_row_id(id),
        name,
        Some(workspace_id(workspace)),
        Vec::new(),
    )
}

const WORKSPACES: &str = "SELECT herdr_id, folder, label, opened_at FROM workspace ORDER BY id";

#[test]
fn bucket_in_a_workspace_that_is_not_stored_yet_stores_the_workspace() {
    let mut db = TempDatabase::new().unwrap();

    assert_eq!(create(&mut db, "w1", "backend"), Creation::Created);

    assert_eq!(db.rows(WORKSPACES).unwrap(), ["w1|/repo|my project|10"]);
    assert_eq!(
        db.database().buckets().unwrap(),
        [bucket(1, "backend", "w1")]
    );
    assert_eq!(
        db.rows("SELECT name, created_at FROM bucket").unwrap(),
        ["backend|10"]
    );
}

#[test]
fn workspace_can_have_several_buckets() {
    let mut db = TempDatabase::new().unwrap();
    create(&mut db, "w1", "backend");

    assert_eq!(create(&mut db, "w1", "frontend"), Creation::Created);

    assert_eq!(db.rows(WORKSPACES).unwrap().len(), 1);
    assert_eq!(
        db.database().buckets().unwrap(),
        [bucket(1, "backend", "w1"), bucket(2, "frontend", "w1")]
    );
}

#[test]
fn name_that_the_workspace_already_has_is_not_created_again() {
    let mut db = TempDatabase::new().unwrap();
    create(&mut db, "w1", "backend");

    assert_eq!(create(&mut db, "w1", "backend"), Creation::NameTaken);

    assert_eq!(
        db.database().buckets().unwrap(),
        [bucket(1, "backend", "w1")]
    );
}

#[test]
fn two_workspaces_can_have_buckets_with_the_same_name() {
    let mut db = TempDatabase::new().unwrap();
    create(&mut db, "w1", "backend");

    assert_eq!(create(&mut db, "w2", "backend"), Creation::Created);

    assert_eq!(
        db.database().buckets().unwrap(),
        [bucket(1, "backend", "w1"), bucket(2, "backend", "w2")]
    );
}

/// A bucket comes from the first agent or from the user, never from both.
#[test]
fn agent_that_starts_in_a_workspace_with_a_bucket_of_the_user_does_not_join() {
    let mut db = TempDatabase::new().unwrap();
    create(&mut db, "w1", "backend");

    let (workspace, pane) = (workspace_id("w1"), PaneId::new("w1:p1").unwrap());
    let (terminal, session) = (
        TerminalId::new("term_1").unwrap(),
        SessionId::new("a").unwrap(),
    );
    let membership = db
        .database_mut()
        .start_session(
            &NewWorkspace::new(&workspace, "/repo", "my project"),
            &Arrival::new(
                NewMember::new(&pane, &terminal, Some(&session), AgentKind::Claude),
                Source::Startup,
            ),
            &Snapshot::new(&[LivePane::new(&pane, &terminal)], &[&workspace]),
            Timestamp::from_unix_millis(20),
        )
        .unwrap();

    assert_eq!(membership, Membership::NotMember);
    assert_eq!(
        db.database().buckets().unwrap(),
        [bucket(1, "backend", "w1")]
    );
}
