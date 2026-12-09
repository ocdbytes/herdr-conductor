//! Checks the buckets of closed workspaces: which ones are archived for a
//! folder, that they hold the first agent of a new workspace back, and how
//! `Database::reattach_bucket` brings one back.

use conductor_core::agent::AgentKind;
use conductor_core::bucket::{BucketId, BucketName};
use conductor_core::hook::Source;
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::{Arrival, NewMember};
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_db::{Membership, Reattachment};
use conductor_fixtures::db::{TempDatabase, add_member, write_finding};

fn id(workspace: &str) -> HerdrWorkspaceId {
    HerdrWorkspaceId::new(workspace).unwrap()
}

/// Closes every workspace but `open`, at time 20.
fn close_all_but(db: &mut TempDatabase, open: &[&str]) {
    let open: Vec<HerdrWorkspaceId> = open.iter().map(|open| id(open)).collect();
    let open: Vec<&HerdrWorkspaceId> = open.iter().collect();
    db.database_mut()
        .reconcile(&Snapshot::new(&[], &open), Timestamp::from_unix_millis(20))
        .unwrap();
}

/// The workspace `w1` in `/repo` had the bucket `main` with the member `a`
/// and one finding. It is closed.
fn closed_workspace_with_a_bucket() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "main", "w1:p1", "a").unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    close_all_but(&mut db, &[]);
    db
}

/// Starts the session `session` in the pane `p1` of `workspace`, which is in
/// `folder` and is the only workspace that Herdr has.
fn start(
    db: &mut TempDatabase,
    workspace: &str,
    folder: &str,
    session: &str,
    source: Source,
) -> Membership {
    let workspace = id(workspace);
    let pane = PaneId::new(format!("{workspace}:p1")).unwrap();
    let terminal = TerminalId::new("term-new").unwrap();
    let session = SessionId::new(session).unwrap();
    db.database_mut()
        .start_session(
            &NewWorkspace::new(&workspace, folder, "reopened"),
            &Arrival::new(
                NewMember::new(&pane, &terminal, Some(&session), AgentKind::Claude),
                source,
            ),
            &Snapshot::new(&[LivePane::new(&pane, &terminal)], &[&workspace]),
            Timestamp::from_unix_millis(30),
        )
        .unwrap()
}

/// Re-attaches the bucket 1 to `workspace`, which is in `/repo` and is the
/// only workspace that Herdr has.
fn reattach(db: &mut TempDatabase, bucket: i64, workspace: &str) -> Reattachment {
    let workspace = id(workspace);
    db.database_mut()
        .reattach_bucket(
            BucketId::from_row_id(bucket),
            &NewWorkspace::new(&workspace, "/repo", "reopened"),
            &Snapshot::new(&[], &[&workspace]),
            Timestamp::from_unix_millis(40),
        )
        .unwrap()
}

/// Returns the ID, the name and the number of entries of each archived
/// bucket of `folder`.
fn archived(db: &TempDatabase, folder: &str) -> Vec<(i64, String, usize)> {
    db.database()
        .archived_buckets(folder)
        .unwrap()
        .iter()
        .map(|bucket| {
            (
                bucket.id().as_row_id(),
                bucket.name().to_owned(),
                bucket.entries(),
            )
        })
        .collect()
}

const ROWS: &str = "SELECT (SELECT count(*) FROM workspace), (SELECT count(*) FROM bucket),
                           (SELECT count(*) FROM member)";

#[test]
fn bucket_with_entries_is_archived_for_its_folder_once_its_workspace_is_closed() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "main", "w1:p1", "a").unwrap();
    write_finding(db.database_mut(), "a", "*", None).unwrap();
    assert!(archived(&db, "/repo").is_empty());

    close_all_but(&mut db, &[]);

    assert_eq!(archived(&db, "/repo"), [(1, "main".to_owned(), 1)]);
    let closed_at = db.database().archived_buckets("/repo").unwrap()[0].closed_at();
    assert_eq!(closed_at, Timestamp::from_unix_millis(20));
    assert!(archived(&db, "/other").is_empty());
}

#[test]
fn archived_bucket_without_an_entry_is_not_offered_and_holds_nobody_back() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "main", "w1:p1", "a").unwrap();
    close_all_but(&mut db, &[]);

    assert!(archived(&db, "/repo").is_empty());
    assert_eq!(
        start(&mut db, "w2", "/repo", "new", Source::Startup),
        Membership::Joined
    );
}

#[test]
fn first_agent_of_a_new_workspace_in_the_folder_waits_while_a_bucket_is_archived() {
    let mut db = closed_workspace_with_a_bucket();
    let before = db.rows(ROWS).unwrap();

    let membership = start(&mut db, "w2", "/repo", "new", Source::Startup);

    assert_eq!(membership, Membership::NotMember);
    // No workspace, no bucket and no member was made.
    assert_eq!(db.rows(ROWS).unwrap(), before);
    // A workspace in another folder is not held back.
    assert_eq!(
        start(&mut db, "w3", "/other", "elsewhere", Source::Startup),
        Membership::Joined
    );
}

#[test]
fn reattached_bucket_is_a_bucket_of_the_workspace_with_its_entries_and_members() {
    let mut db = closed_workspace_with_a_bucket();

    assert_eq!(reattach(&mut db, 1, "w2"), Reattachment::Reattached);

    let buckets = db.database().buckets().unwrap();
    assert_eq!(buckets.len(), 1);
    assert_eq!(buckets[0].name(), "main");
    assert_eq!(buckets[0].workspace(), Some(&id("w2")));
    // The old member is still a member, without a pane.
    assert_eq!(buckets[0].members().len(), 1);
    assert_eq!(buckets[0].members()[0].ids().pane_id(), None);
    assert_eq!(db.database().entries(buckets[0].id()).unwrap().len(), 1);
    assert!(archived(&db, "/repo").is_empty());
    // The workspace has a bucket now, so a new agent is added by the user.
    assert_eq!(
        start(&mut db, "w2", "/repo", "new", Source::Startup),
        Membership::NotMember
    );
}

#[test]
fn agent_that_resumes_the_session_of_an_old_member_is_that_member_again() {
    let mut db = closed_workspace_with_a_bucket();
    reattach(&mut db, 1, "w2");

    let membership = start(&mut db, "w2", "/repo", "a", Source::Resume);

    assert!(matches!(membership, Membership::Known(_)), "{membership:?}");
    let buckets = db.database().buckets().unwrap();
    assert_eq!(
        buckets[0].members()[0].ids().pane_id(),
        Some(&PaneId::new("w2:p1").unwrap())
    );
}

#[test]
fn bucket_whose_name_the_workspace_has_is_not_reattached() {
    let mut db = closed_workspace_with_a_bucket();
    // The user made a new bucket `main` in the new workspace first.
    let workspace = id("w2");
    db.database_mut()
        .create_bucket(
            &NewWorkspace::new(&workspace, "/repo", "reopened"),
            &BucketName::new("main").unwrap(),
            &Snapshot::new(&[], &[&workspace]),
            Timestamp::from_unix_millis(30),
        )
        .unwrap();

    assert_eq!(reattach(&mut db, 1, "w2"), Reattachment::NameTaken);

    // It is still archived, and can come back after a rename.
    assert_eq!(archived(&db, "/repo"), [(1, "main".to_owned(), 1)]);
    db.database_mut()
        .rename_bucket(BucketId::from_row_id(2), &BucketName::new("fresh").unwrap())
        .unwrap();
    assert_eq!(reattach(&mut db, 1, "w2"), Reattachment::Reattached);
}

#[test]
fn bucket_of_an_open_workspace_and_a_bucket_that_does_not_exist_are_not_reattached() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "main", "w1:p1", "a").unwrap();
    let before = db.rows(ROWS).unwrap();
    let open = [id("w1"), id("w2")];
    let reattach_open = |db: &mut TempDatabase, bucket: i64| {
        db.database_mut()
            .reattach_bucket(
                BucketId::from_row_id(bucket),
                &NewWorkspace::new(&open[1], "/repo", "second"),
                &Snapshot::new(&[], &[&open[0], &open[1]]),
                Timestamp::from_unix_millis(40),
            )
            .unwrap()
    };

    assert_eq!(reattach_open(&mut db, 1), Reattachment::NotArchived);
    assert_eq!(reattach_open(&mut db, 99), Reattachment::NotArchived);

    assert_eq!(db.rows(ROWS).unwrap(), before);
}

// Dismissing an archived bucket.

#[test]
fn dismissed_bucket_is_not_offered_and_holds_no_agent_back() {
    let mut db = closed_workspace_with_a_bucket();
    let bucket = BucketId::from_row_id(1);
    let now = Timestamp::from_unix_millis(25);

    assert!(db.database_mut().dismiss_bucket(bucket, now).unwrap());

    assert!(archived(&db, "/repo").is_empty());
    assert_eq!(reattach(&mut db, 1, "w2"), Reattachment::NotArchived);
    assert_eq!(
        start(&mut db, "w2", "/repo", "new", Source::Startup),
        Membership::Joined
    );
    // Its rows stay.
    assert_eq!(
        db.rows("SELECT name, dismissed_at, (SELECT count(*) FROM entry) FROM bucket WHERE id = 1")
            .unwrap(),
        ["main|25|1"]
    );
    // It cannot be dismissed twice.
    assert!(!db.database_mut().dismiss_bucket(bucket, now).unwrap());
}

#[test]
fn bucket_of_an_open_workspace_and_a_bucket_that_does_not_exist_are_not_dismissed() {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "main", "w1:p1", "a").unwrap();
    let now = Timestamp::from_unix_millis(25);

    for bucket in [1, 99] {
        let bucket = BucketId::from_row_id(bucket);
        assert!(!db.database_mut().dismiss_bucket(bucket, now).unwrap());
    }

    assert_eq!(
        db.rows("SELECT dismissed_at FROM bucket").unwrap(),
        ["NULL"]
    );
}
