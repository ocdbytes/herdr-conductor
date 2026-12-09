//! Opens database files in a temporary folder.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::{fs, thread};

use conductor_db::{Database, Error};
use conductor_fixtures::temp::TempDir;
use rusqlite::Connection;

/// Returns one value from `file`, read with a connection of the test.
fn value<T: rusqlite::types::FromSql>(file: &Path, sql: &str) -> T {
    Connection::open(file)
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

const TABLES: &str = "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'entry'";

#[test]
fn new_file_gets_its_folder_and_the_schema() {
    let dir = TempDir::new().unwrap();
    let file = dir
        .path()
        .join("state")
        .join("herdr-conductor")
        .join("a.db");

    Database::open(&file).unwrap();

    assert_eq!(value::<i64>(&file, "PRAGMA user_version"), 1);
    assert_eq!(value::<String>(&file, "PRAGMA journal_mode"), "wal");
    assert_eq!(value::<i64>(&file, TABLES), 1);
}

/// Returns the permission bits of the file at `path`.
fn mode(path: &str) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn new_database_and_the_files_of_sqlite_next_to_it_are_for_their_user_only() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("a.db");

    // While the connection is open, the write-ahead log is there.
    let database = Database::open(&file).unwrap();

    for suffix in ["", "-wal", "-shm"] {
        let path = format!("{}{suffix}", file.display());
        assert_eq!(mode(&path), 0o600, "{path}");
    }
    drop(database);
}

#[test]
fn file_that_cannot_be_created_is_an_error_that_names_it() {
    let dir = TempDir::new().unwrap();
    // Nothing can be created in this folder.
    let folder = dir.path().join("read-only");
    fs::create_dir(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();

    let error = Database::open(folder.join("a.db")).unwrap_err();

    assert!(matches!(error, Error::CreateFile { .. }), "{error:?}");
    let message = error.to_string();
    assert!(
        message.starts_with("cannot create the database file ") && message.ends_with("a.db"),
        "{message}"
    );
}

#[test]
fn second_open_keeps_the_data() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("a.db");
    drop(Database::open(&file).unwrap());
    Connection::open(&file)
        .unwrap()
        .execute_batch(
            "INSERT INTO workspace (herdr_id, folder, label, opened_at) VALUES ('w1', '/r', 'R', 1)",
        )
        .unwrap();

    Database::open(&file).unwrap();

    assert_eq!(value::<i64>(&file, "SELECT count(*) FROM workspace"), 1);
}

#[test]
fn threads_can_open_one_new_file_at_the_same_time() {
    const THREADS: usize = 8;
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("shared.db");
    let start = Arc::new(Barrier::new(THREADS));

    let threads: Vec<_> = (0..THREADS)
        .map(|_| {
            let (file, start) = (file.clone(), Arc::clone(&start));
            thread::spawn(move || {
                start.wait();
                Database::open(&file).map(drop)
            })
        })
        .collect();

    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    assert_eq!(value::<i64>(&file, "PRAGMA user_version"), 1);
    assert_eq!(value::<i64>(&file, TABLES), 1);
}

#[test]
fn unknown_schema_version_is_refused() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("newer.db");
    Connection::open(&file)
        .unwrap()
        .execute_batch("PRAGMA user_version = 99")
        .unwrap();

    let error = Database::open(&file).unwrap_err();

    assert!(
        matches!(error, Error::UnknownSchemaVersion { found: 99, .. }),
        "{error:?}"
    );
    // The file was not changed.
    assert_eq!(value::<i64>(&file, TABLES), 0);
}

#[test]
fn file_that_is_no_database_is_an_error() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "this is not an SQLite file, it is plain text\n").unwrap();

    let error = Database::open(&file).unwrap_err();

    assert!(matches!(error, Error::Sqlite(_)), "{error:?}");
}
