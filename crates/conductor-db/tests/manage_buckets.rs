//! Checks what the database writes when the user renames or deletes a bucket
//! and adds an agent to one.

use conductor_core::agent::AgentKind;
use conductor_core::bucket::{BucketId, BucketName};
use conductor_core::hook::Source;
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::{Arrival, Identity, NewMember};
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_db::{Addition, Creation, Deletion, Membership, Renaming};
use conductor_fixtures::db::TempDatabase;

/// A bucket ID that no bucket has.
const NO_BUCKET: BucketId = BucketId::from_row_id(99);

/// An agent in a pane of Herdr.
#[derive(Clone, Copy)]
struct Agent {
    pane: &'static str,
    terminal: &'static str,
    session: Option<&'static str>,
    kind: AgentKind,
}

/// The two agents that Herdr has in these tests, in the panes of `w1`.
const CLAUDE: Agent = Agent {
    pane: "w1:p1",
    terminal: "term_1",
    session: Some("a"),
    kind: AgentKind::Claude,
};
const CODEX: Agent = Agent {
    pane: "w1:p2",
    terminal: "term_2",
    session: Some("b"),
    kind: AgentKind::Codex,
};

/// Calls `use_ids` with the IDs of `agent` and a snapshot with both agents.
fn with_herdr<T>(
    agent: Agent,
    use_ids: impl FnOnce(&HerdrWorkspaceId, &NewMember<'_>, &Snapshot<'_>) -> T,
) -> T {
    let workspace = HerdrWorkspaceId::new("w1").unwrap();
    let ids = |agent: Agent| {
        (
            PaneId::new(agent.pane).unwrap(),
            TerminalId::new(agent.terminal).unwrap(),
        )
    };
    let (claude, codex) = (ids(CLAUDE), ids(CODEX));
    let panes = [
        LivePane::new(&claude.0, &claude.1),
        LivePane::new(&codex.0, &codex.1),
    ];
    let (pane, terminal) = ids(agent);
    let session = agent.session.map(|id| SessionId::new(id).unwrap());
    let member = NewMember::new(&pane, &terminal, session.as_ref(), agent.kind);
    use_ids(&workspace, &member, &Snapshot::new(&panes, &[&workspace]))
}

/// Creates the bucket `name` in `w1` at time 10 and returns its ID.
fn create(db: &mut TempDatabase, name: &str) -> BucketId {
    let creation = with_herdr(CLAUDE, |workspace, _, herdr| {
        db.database_mut()
            .create_bucket(
                &NewWorkspace::new(workspace, "/repo", "my project"),
                &BucketName::new(name).unwrap(),
                herdr,
                Timestamp::from_unix_millis(10),
            )
            .unwrap()
    });
    assert_eq!(creation, Creation::Created);
    let buckets = db.database().buckets().unwrap();
    buckets
        .iter()
        .find(|bucket| bucket.name() == name)
        .unwrap()
        .id()
}

/// Adds `agent` to `bucket` at time 20.
fn add(db: &mut TempDatabase, bucket: BucketId, agent: Agent) -> Addition {
    with_herdr(agent, |_, member, herdr| {
        db.database_mut()
            .add_member(bucket, member, herdr, Timestamp::from_unix_millis(20))
            .unwrap()
    })
}

fn rename(db: &mut TempDatabase, bucket: BucketId, name: &str) -> Renaming {
    db.database_mut()
        .rename_bucket(bucket, &BucketName::new(name).unwrap())
        .unwrap()
}

fn names(db: &TempDatabase) -> Vec<String> {
    db.rows("SELECT name FROM bucket ORDER BY id").unwrap()
}

const MEMBERS: &str = "SELECT bucket_id, pane_id, terminal_id, session_id, agent, context_at,
                              joined_at
                       FROM member ORDER BY id";

// Rename.

#[test]
fn bucket_gets_its_new_name() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");

    assert_eq!(rename(&mut db, bucket, "api"), Renaming::Renamed);

    assert_eq!(names(&db), ["api"]);
}

#[test]
fn name_of_another_bucket_of_the_workspace_is_refused() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");
    create(&mut db, "frontend");

    assert_eq!(rename(&mut db, bucket, "frontend"), Renaming::NameTaken);

    assert_eq!(names(&db), ["backend", "frontend"]);
}

#[test]
fn bucket_can_be_renamed_to_the_name_it_has() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");

    assert_eq!(rename(&mut db, bucket, "backend"), Renaming::Renamed);
}

#[test]
fn bucket_that_does_not_exist_is_not_renamed() {
    let mut db = TempDatabase::new().unwrap();

    assert_eq!(rename(&mut db, NO_BUCKET, "api"), Renaming::NoBucket);
}

// Delete.

#[test]
fn bucket_without_members_is_removed_and_its_name_is_free_again() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");

    assert_eq!(
        db.database_mut().delete_bucket(bucket).unwrap(),
        Deletion::Deleted
    );

    assert_eq!(db.database().buckets().unwrap(), []);
    create(&mut db, "backend");
    assert_eq!(names(&db), ["backend"]);
}

#[test]
fn bucket_with_a_member_is_kept() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");
    add(&mut db, bucket, CLAUDE);

    assert_eq!(
        db.database_mut().delete_bucket(bucket).unwrap(),
        Deletion::InUse
    );

    assert_eq!(names(&db), ["backend"]);
    assert_eq!(db.rows(MEMBERS).unwrap().len(), 1);
}

#[test]
fn bucket_that_does_not_exist_is_not_deleted() {
    let mut db = TempDatabase::new().unwrap();

    assert_eq!(
        db.database_mut().delete_bucket(NO_BUCKET).unwrap(),
        Deletion::NoBucket
    );
}

// Add an agent.

#[test]
fn agent_becomes_a_member_of_the_bucket_with_the_ids_that_herdr_has() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");

    assert_eq!(add(&mut db, bucket, CLAUDE), Addition::Added);

    // `context_at` is 0: the context of an added agent has not started.
    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_1|a|claude|0|20"]);
}

#[test]
fn agent_whose_session_herdr_does_not_know_is_added_without_one() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");
    let no_session = Agent {
        session: None,
        ..CODEX
    };

    assert_eq!(add(&mut db, bucket, no_session), Addition::Added);

    assert_eq!(
        db.rows(MEMBERS).unwrap(),
        ["1|w1:p2|term_2|NULL|codex|0|20"]
    );
}

#[test]
fn bucket_can_have_several_members() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");
    add(&mut db, bucket, CLAUDE);

    assert_eq!(add(&mut db, bucket, CODEX), Addition::Added);

    assert_eq!(db.rows(MEMBERS).unwrap().len(), 2);
}

#[test]
fn agent_that_is_a_member_is_not_added_to_a_second_bucket() {
    let mut db = TempDatabase::new().unwrap();
    let backend = create(&mut db, "backend");
    let frontend = create(&mut db, "frontend");
    add(&mut db, backend, CLAUDE);

    assert_eq!(add(&mut db, frontend, CLAUDE), Addition::AlreadyMember);
    assert_eq!(add(&mut db, backend, CLAUDE), Addition::AlreadyMember);

    assert_eq!(db.rows(MEMBERS).unwrap().len(), 1);
}

#[test]
fn member_is_known_by_its_pane_its_terminal_or_its_session() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");
    add(&mut db, bucket, CLAUDE);

    // Each of these has one ID of the member and two of the other agent.
    let same_session = Agent {
        session: CLAUDE.session,
        ..CODEX
    };
    let same_terminal = Agent {
        terminal: CLAUDE.terminal,
        ..CODEX
    };
    let same_pane = Agent {
        pane: CLAUDE.pane,
        ..CODEX
    };
    for agent in [same_session, same_terminal, same_pane] {
        assert_eq!(add(&mut db, bucket, agent), Addition::AlreadyMember);
    }
}

#[test]
fn agent_is_not_added_to_a_bucket_that_does_not_exist() {
    let mut db = TempDatabase::new().unwrap();

    assert_eq!(add(&mut db, NO_BUCKET, CLAUDE), Addition::NoBucket);

    assert_eq!(db.rows(MEMBERS).unwrap().len(), 0);
}

#[test]
fn added_agent_is_found_as_the_member_when_it_starts_a_session() {
    let mut db = TempDatabase::new().unwrap();
    let bucket = create(&mut db, "backend");
    let no_session = Agent {
        session: None,
        ..CLAUDE
    };
    add(&mut db, bucket, no_session);

    // The session-start hook knows the session ID.
    let membership = with_herdr(CLAUDE, |workspace, member, herdr| {
        db.database_mut()
            .start_session(
                &NewWorkspace::new(workspace, "/repo", "my project"),
                &Arrival::new(*member, Source::Clear),
                herdr,
                Timestamp::from_unix_millis(30),
            )
            .unwrap()
    });

    assert_eq!(membership, Membership::Known(Identity::NewSession));
    assert_eq!(db.rows(MEMBERS).unwrap(), ["1|w1:p1|term_1|a|claude|30|20"]);
}
