//! Where the database file of a Herdr session is.

use std::env;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Name of the folder for the databases, inside the user's state folder.
const STATE_DIR_NAME: &str = "herdr-conductor";

/// Returns the folder that holds the databases: `herdr-conductor` inside the
/// user's state folder.
///
/// The state folder is `xdg_state_home` (the value of `XDG_STATE_HOME`) if it
/// is an absolute path, and `.local/state` in `home` otherwise, as the
/// [XDG Base Directory Specification][xdg] says. The folder is not created.
///
/// [xdg]: https://specifications.freedesktop.org/basedir-spec/latest/
pub fn state_dir(xdg_state_home: Option<&Path>, home: &Path) -> PathBuf {
    let state_home = match xdg_state_home {
        Some(path) if path.is_absolute() => path.to_path_buf(),
        _ => home.join(".local").join("state"),
    };
    state_home.join(STATE_DIR_NAME)
}

/// Returns the database file in `state_dir` for the Herdr session whose server
/// listens on `socket`, the value of `HERDR_SOCKET_PATH` in its panes.
///
/// The file name is a hash of `socket` as it is written: two spellings of one
/// path give two files.
pub fn database_path(state_dir: &Path, socket: &Path) -> PathBuf {
    let hash = fnv1a_64(socket.as_os_str().as_bytes());
    state_dir.join(format!("{hash:016x}.db"))
}

/// Returns the database file for the Herdr session whose server listens on
/// `socket`, in the folder that the environment names: [`state_dir`] of
/// `XDG_STATE_HOME` and `HOME`. Returns `None` if `HOME` is not set.
pub fn session_database_path(socket: &Path) -> Option<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME")?);
    let state_home = env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    Some(database_path(
        &state_dir(state_home.as_deref(), &home),
        socket,
    ))
}

/// Returns the 64-bit FNV-1a hash of `bytes`. Must stay stable: it names files.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes.iter().fold(OFFSET_BASIS, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(PRIME)
    })
}
