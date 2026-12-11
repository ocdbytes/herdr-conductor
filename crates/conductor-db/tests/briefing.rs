//! Checks what `Database::briefing` reads for a member, and what
//! `Database::record` writes into the delivery log.

use conductor_core::briefing::Briefing;
use conductor_core::entry::EntryId;
use conductor_core::hook::OutputLimit;
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::Caller;
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_core::time::Timestamp;
use conductor_db::Form;
use conductor_fixtures::db::{TempDatabase, add_member, finding, write_entry};

/// Members 1, 2 (sessions `a`, `b`) are in `backend`; 3 (`c`) is in `frontend`.
fn two_buckets() -> TempDatabase {
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
    add_member(db.database_mut(), "w1", "backend", "w1:p2", "b").unwrap();
    add_member(db.database_mut(), "w2", "frontend", "w2:p1", "c").unwrap();
    db
}

/// Writes a finding with the title `title`, as the session `session`.
fn write(db: &mut TempDatabase, session: &str, title: &str, replaces: Option<i64>) {
    write_entry(db.database_mut(), session, &finding(title), replaces, 10).unwrap();
}

fn briefing(db: &TempDatabase, session: &str) -> Option<Briefing> {
    let session = SessionId::new(session).unwrap();
    db.database()
        .briefing(&Caller::new(Some(&session), None))
        .unwrap()
}

/// The first sentence of the briefing text: member, bucket, number of others.
fn first_sentence(briefing: &Briefing) -> String {
    let (text, _) = briefing.text("herdr-conductor", OutputLimit::utf16_units(usize::MAX));
    text.split_once(". ").unwrap().0.to_owned()
}

const DELIVERIES: &str = "SELECT member_id, entry_id, form, at FROM delivery ORDER BY entry_id";

#[test]
fn member_is_told_its_bucket_the_other_members_and_the_open_entries() {
    let mut db = two_buckets();
    write(&mut db, "a", "wrong", None);
    write(&mut db, "b", "from the other member", None);
    write(&mut db, "c", "elsewhere", None);
    write(&mut db, "a", "corrected", Some(1));

    let briefing = briefing(&db, "a").unwrap();

    assert_eq!(
        first_sentence(&briefing),
        r#"[conductor] You are w1:p1 (claude) in the bucket "backend", with 1 other agent"#
    );
    // Entry 1 is closed, entry 3 in the other bucket; own entries are listed.
    let titles: Vec<&str> = briefing
        .entries
        .iter()
        .map(|entry| entry.title.as_str())
        .collect();
    assert_eq!(titles, ["corrected", "from the other member"]);
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn member_without_a_pane_is_not_counted_as_another_agent() {
    let mut db = two_buckets();
    // Herdr has only the pane of the first member now.
    let (pane, terminal) = (
        PaneId::new("w1:p1").unwrap(),
        TerminalId::new("term-of-w1:p1").unwrap(),
    );
    let workspace = HerdrWorkspaceId::new("w1").unwrap();
    let panes = [LivePane::new(&pane, &terminal)];
    let workspaces = [&workspace];
    db.database_mut()
        .reconcile(
            &Snapshot::new(&panes, &workspaces),
            Timestamp::from_unix_millis(20),
        )
        .unwrap();

    let briefing = briefing(&db, "a").unwrap();

    assert_eq!(
        first_sentence(&briefing),
        r#"[conductor] You are w1:p1 (claude) in the bucket "backend", with no other agent yet"#
    );
}

#[test]
fn agent_that_is_no_member_gets_no_briefing() {
    let mut db = two_buckets();
    write(&mut db, "a", "one", None);

    assert_eq!(briefing(&db, "stranger"), None);
}

#[test]
fn titles_are_recorded_for_the_entries_of_the_bucket_of_the_member() {
    let mut db = two_buckets();
    write(&mut db, "a", "one", None);
    write(&mut db, "c", "elsewhere", None);
    write(&mut db, "b", "three", None);
    let record = |db: &mut TempDatabase, session: &str| {
        let session = SessionId::new(session).unwrap();
        // Entry 2 is in the other bucket, and entry 99 does not exist.
        let entries = [1, 2, 3, 99].map(EntryId::from_row_id);
        db.database_mut()
            .record(
                &Caller::new(Some(&session), None),
                &entries,
                Form::Title,
                Timestamp::from_unix_millis(70),
            )
            .unwrap();
    };

    record(&mut db, "b");
    // An agent that is no member records nothing.
    record(&mut db, "stranger");

    assert_eq!(
        db.rows(DELIVERIES).unwrap(),
        ["2|1|title|70", "2|3|title|70"]
    );
}
