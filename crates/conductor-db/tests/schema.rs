//! Checks the rules that `schema.sql` must enforce, on a database that
//! `Database::open` creates.

use std::ops::Deref;

use conductor_db::Database;
use conductor_fixtures::temp::TempDir;
use rusqlite::{Connection, ErrorCode};

/// One workspace, two buckets, two members of bucket 1, and two entries.
const SEED: &str = r#"
    INSERT INTO workspace (herdr_id, folder, label, opened_at) VALUES ('w1', '/r', 'R', 1);
    INSERT INTO bucket (workspace_id, name, created_at) VALUES (1, 'main', 1), (1, 'other', 1);
    INSERT INTO member (bucket_id, pane_id, agent, joined_at)
      VALUES (1, 'w1:p1', 'claude', 1), (1, 'w1:p2', 'codex', 1);
    INSERT INTO entry (bucket_id, member_id, kind, title, statement, reason, scope, created_at)
      VALUES (1, 1, 'decision', 'parse returns Result',
              'fn parse(s: &str) -> Result<Ast, ParseError>',
              'callers need the error position', '["src/parser/*"]', 10);
    INSERT INTO entry (bucket_id, member_id, kind, title, statement, scope, created_at)
      VALUES (1, 1, 'finding', 'tests need --features slow',
              'cargo test --features slow', '["*"]', 11);
"#;

/// An entry by member 2 that replaces entry 1 at time 40.
const REPLACEMENT: &str = r#"
    INSERT INTO entry (bucket_id, member_id, kind, title, statement, reason, scope, replaces,
                       created_at)
      VALUES (1, 2, 'decision', 'parse returns Option', 'fn parse(s: &str) -> Option<Ast>',
              'errors are logged', '["src/parser/*"]', 1, 40)
"#;

/// Returns a new database with the schema and [`SEED`] loaded.
fn seeded() -> Seeded {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("seeded.db");
    drop(Database::open(&file).unwrap());

    let connection = Connection::open(&file).unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = ON;")
        .unwrap();
    connection.execute_batch(SEED).unwrap();
    Seeded {
        connection,
        _dir: dir,
    }
}

/// A test connection to a seeded database. The file is removed on drop.
struct Seeded {
    connection: Connection,
    _dir: TempDir,
}

impl Deref for Seeded {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.connection
    }
}

/// Asserts that `sql` fails with a constraint error that contains `want`.
fn assert_rejected(sql: &str, want: &str) {
    let err = seeded().execute_batch(sql).unwrap_err();
    assert_eq!(
        err.sqlite_error_code(),
        Some(ErrorCode::ConstraintViolation),
        "{err}"
    );
    assert!(
        err.to_string().contains(want),
        "rejected for another reason: {err}"
    );
}

/// Returns the single integer that `sql` selects.
fn integer(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn open_workspaces_cannot_share_a_herdr_id() {
    assert_rejected(
        "INSERT INTO workspace (herdr_id, folder, label, opened_at) VALUES ('w1', '/x', 'X', 2)",
        "UNIQUE constraint failed: workspace.herdr_id",
    );
}

#[test]
fn pane_cannot_be_in_two_buckets() {
    assert_rejected(
        "INSERT INTO member (bucket_id, pane_id, agent, joined_at)
         VALUES (2, 'w1:p1', 'claude', 2)",
        "UNIQUE constraint failed: member.pane_id",
    );
}

#[test]
fn member_cannot_change_bucket() {
    assert_rejected(
        "UPDATE member SET bucket_id = 2 WHERE id = 1",
        "a member cannot change bucket",
    );
}

#[test]
fn member_cannot_be_removed() {
    assert_rejected(
        "DELETE FROM member WHERE id = 1",
        "a member cannot be removed",
    );
}

#[test]
fn decision_needs_a_reason() {
    assert_rejected(
        r#"INSERT INTO entry (bucket_id, kind, title, statement, scope, created_at)
           VALUES (1, 'decision', 't', 's', '["*"]', 12)"#,
        "CHECK constraint failed: kind <> 'decision'",
    );
}

#[test]
fn scope_cannot_be_empty() {
    assert_rejected(
        "INSERT INTO entry (bucket_id, kind, title, statement, scope, created_at)
         VALUES (1, 'finding', 't', 's', '[]', 12)",
        "CHECK constraint failed: json_valid(scope)",
    );
}

#[test]
fn doc_needs_a_path() {
    assert_rejected(
        r#"INSERT INTO entry (bucket_id, kind, title, statement, scope, created_at)
           VALUES (1, 'doc', 't', 's', '["*"]', 12)"#,
        "CHECK constraint failed: (kind = 'doc')",
    );
}

#[test]
fn claim_needs_the_time_at_which_it_is_over_and_no_other_kind_has_one() {
    assert_rejected(
        r#"INSERT INTO entry (bucket_id, kind, title, statement, scope, created_at)
           VALUES (1, 'claim', 't', 's', '["src/*"]', 12)"#,
        "CHECK constraint failed: (kind = 'claim')",
    );
    assert_rejected(
        r#"INSERT INTO entry (bucket_id, kind, title, statement, scope, created_at, expires_at)
           VALUES (1, 'finding', 't', 's', '["*"]', 12, 99)"#,
        "CHECK constraint failed: (kind = 'claim')",
    );
}

#[test]
fn claim_is_live_until_its_time_is_over() {
    let db = seeded();
    // The first is over since 1970, the second is not before the year 2100.
    db.execute_batch(
        r#"INSERT INTO entry (bucket_id, kind, title, statement, scope, created_at, expires_at)
           VALUES (1, 'claim', 'over', 's', '["src/*"]', 12, 13),
                  (1, 'claim', 'live', 's', '["src/*"]', 12, 4102444800000)"#,
    )
    .unwrap();

    assert_eq!(
        integer(&db, "SELECT count(*) FROM live_entry WHERE title = 'over'"),
        0
    );
    assert_eq!(
        integer(&db, "SELECT count(*) FROM live_entry WHERE title = 'live'"),
        1
    );
}

#[test]
fn time_at_which_a_claim_is_over_cannot_be_edited() {
    assert_rejected(
        r#"INSERT INTO entry (bucket_id, kind, title, statement, scope, created_at, expires_at)
           VALUES (1, 'claim', 'over', 's', '["src/*"]', 12, 13);
           UPDATE entry SET expires_at = 4102444800000 WHERE title = 'over'"#,
        "entry content cannot change",
    );
}

#[test]
fn entry_text_cannot_be_edited() {
    assert_rejected(
        "UPDATE entry SET statement = 'changed' WHERE id = 1",
        "entry content cannot change",
    );
}

#[test]
fn root_of_an_entry_cannot_be_edited() {
    assert_rejected(
        "UPDATE entry SET root = '/elsewhere' WHERE id = 1",
        "entry content cannot change",
    );
}

#[test]
fn entry_cannot_replace_an_entry_of_another_bucket() {
    assert_rejected(
        r#"INSERT INTO entry (bucket_id, kind, title, statement, scope, replaces, created_at)
           VALUES (2, 'finding', 't', 's', '["*"]', 1, 12)"#,
        "replaced entry is not in this bucket",
    );
}

#[test]
fn delivery_cannot_be_changed() {
    assert_rejected(
        "INSERT INTO delivery (member_id, entry_id, form, at) VALUES (2, 1, 'pushed', 20);
         UPDATE delivery SET at = 30;",
        "delivery is append-only",
    );
}

#[test]
fn delivery_cannot_be_removed() {
    assert_rejected(
        "INSERT INTO delivery (member_id, entry_id, form, at) VALUES (2, 1, 'pushed', 20);
         DELETE FROM delivery;",
        "delivery is append-only",
    );
}

#[test]
fn replacement_closes_the_old_entry() {
    let db = seeded();
    db.execute(REPLACEMENT, []).unwrap();
    assert_eq!(integer(&db, "SELECT closed_at FROM entry WHERE id = 1"), 40);
}

#[test]
fn replaced_entry_is_not_live() {
    let db = seeded();
    db.execute(REPLACEMENT, []).unwrap();
    assert_eq!(
        integer(&db, "SELECT count(*) FROM live_entry WHERE id = 1"),
        0
    );
}

/// FNV-1a hash of `schema.sql` as it was frozen.
const FROZEN_SCHEMA: u64 = 0xa374_b862_0189_6f94;

#[test]
fn schema_of_version_1_is_frozen() {
    let schema = include_bytes!("../schema.sql");
    let hash = schema.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });

    assert_eq!(
        hash, FROZEN_SCHEMA,
        "schema.sql was changed, and the schema of version 1 is frozen. If the layout changed: \
         keep version 1 as it was, give the new layout a new version in `open.rs`, and upgrade \
         files of the older version in `Database::open`. Only if nothing but a comment changed, \
         put the new hash {hash:#018x} here."
    );
}
