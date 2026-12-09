//! Checks where the database file of a Herdr session is.

use std::path::Path;

use conductor_db::{database_path, state_dir};

#[test]
fn state_dir_is_in_xdg_state_home() {
    assert_eq!(
        state_dir(Some(Path::new("/data/state")), Path::new("/home/me")),
        Path::new("/data/state/herdr-conductor")
    );
}

#[test]
fn state_dir_is_in_the_home_folder_without_xdg_state_home() {
    let expected = Path::new("/home/me/.local/state/herdr-conductor");

    assert_eq!(state_dir(None, Path::new("/home/me")), expected);
    // The specification says to ignore a relative path.
    assert_eq!(
        state_dir(Some(Path::new("state")), Path::new("/home/me")),
        expected
    );
    assert_eq!(
        state_dir(Some(Path::new("")), Path::new("/home/me")),
        expected
    );
}

#[test]
fn file_name_is_the_fnv1a_hash_of_the_socket_path() {
    // `foobar` is a test vector of the FNV reference code. If this fails,
    // existing database files are no longer found.
    assert_eq!(
        database_path(Path::new("/state"), Path::new("foobar")),
        Path::new("/state/85944171f73967e8.db")
    );
}

#[test]
fn each_socket_has_its_own_file() {
    let state = Path::new("/state");
    let default = database_path(state, Path::new("/home/me/.config/herdr/herdr.sock"));
    let named = database_path(
        state,
        Path::new("/home/me/.config/herdr/sessions/work/herdr.sock"),
    );

    assert_ne!(default, named);
    assert_eq!(
        named,
        database_path(
            state,
            Path::new("/home/me/.config/herdr/sessions/work/herdr.sock")
        )
    );
}
