//! Checks which workspaces `Database::same_folder_workspaces` returns.

use conductor_core::bucket::BucketName;
use conductor_core::id::HerdrWorkspaceId;
use conductor_core::reconcile::Snapshot;
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_fixtures::db::TempDatabase;

fn id(workspace: &str) -> HerdrWorkspaceId {
    HerdrWorkspaceId::new(workspace).unwrap()
}

/// Stores `workspace`, which is in `folder`, with a bucket. Herdr has the
/// workspaces `open` at that time.
fn store(db: &mut TempDatabase, workspace: &str, folder: &str, label: &str, open: &[&str]) {
    let (workspace, open): (_, Vec<_>) =
        (id(workspace), open.iter().map(|open| id(open)).collect());
    let open: Vec<&HerdrWorkspaceId> = open.iter().collect();
    db.database_mut()
        .create_bucket(
            &NewWorkspace::new(&workspace, folder, label),
            &BucketName::new("main").unwrap(),
            &Snapshot::new(&[], &open),
            Timestamp::from_unix_millis(1),
        )
        .unwrap();
}

/// Returns the ID and the name of each workspace in the folder of
/// `workspace`.
fn others(db: &TempDatabase, workspace: &str) -> Vec<(String, String)> {
    db.database()
        .same_folder_workspaces(&id(workspace))
        .unwrap()
        .iter()
        .map(|other| (other.herdr_id().to_string(), other.label().to_owned()))
        .collect()
}

fn named(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(id, label)| ((*id).to_owned(), (*label).to_owned()))
        .collect()
}

/// `w1` and `w2` are in `/repo`, and `w3` is in another folder.
fn three_workspaces() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    store(&mut db, "w1", "/repo", "backend work", &["w1"]);
    store(&mut db, "w2", "/repo", "frontend work", &["w1", "w2"]);
    store(&mut db, "w3", "/other", "notes", &["w1", "w2", "w3"]);
    db
}

#[test]
fn workspaces_in_one_folder_name_each_other() {
    let db = three_workspaces();

    assert_eq!(others(&db, "w1"), named(&[("w2", "frontend work")]));
    assert_eq!(others(&db, "w2"), named(&[("w1", "backend work")]));
    assert_eq!(others(&db, "w3"), named(&[]));
}

#[test]
fn every_other_workspace_of_the_folder_is_named_oldest_first() {
    let mut db = three_workspaces();
    store(&mut db, "w4", "/repo", "", &["w1", "w2", "w3", "w4"]);

    assert_eq!(
        others(&db, "w4"),
        named(&[("w1", "backend work"), ("w2", "frontend work")])
    );
    assert_eq!(
        others(&db, "w1"),
        named(&[("w2", "frontend work"), ("w4", "")])
    );
}

#[test]
fn closed_workspace_is_not_named() {
    let mut db = three_workspaces();
    // Herdr has closed `w2`.
    let open = [id("w1"), id("w3")];
    let open: Vec<&HerdrWorkspaceId> = open.iter().collect();
    db.database_mut()
        .reconcile(&Snapshot::new(&[], &open), Timestamp::from_unix_millis(2))
        .unwrap();

    assert_eq!(others(&db, "w1"), named(&[]));
    // A closed workspace has no Herdr ID, so nothing is found for it.
    assert_eq!(others(&db, "w2"), named(&[]));
}

#[test]
fn workspace_that_is_not_stored_has_none() {
    let db = three_workspaces();

    assert_eq!(others(&db, "w9"), named(&[]));
}
