//! Measurements of herdr-conductor.
//!
//! | Measurement | Module | Needs |
//! |---|---|---|
//! | The time of one call of the pre-tool hook | [`hook_cost`] | nothing else |
//! | Real agents with nothing, an instructions file, herdr-conductor, or both | [`cases`] | `herdr`, `claude`, `python3`, and `codex` for one case; model tokens |
//!
//! The program `herdr-conductor-benchmark` runs them. Both use the
//! `herdr-conductor` program that is next to it, so the whole workspace has
//! to be built in one profile:
//!
//! ```sh
//! cargo build --release
//! target/release/herdr-conductor-benchmark hook-cost
//! target/release/herdr-conductor-benchmark agents pairs --rounds 5
//! ```
//!
//! `docs/benchmark.md` has the method and the results.

pub mod agent;
pub mod cases;
pub mod error;
pub mod herdr;
pub mod hook_cost;
pub mod pair;
pub mod setup;
pub mod single;
pub mod tasks;

use std::env;
use std::path::{Path, PathBuf};

pub use crate::error::Error;

/// Returns the `herdr-conductor` program that is next to this program.
///
/// # Errors
///
/// Returns an [`Error`] if the path of this program is not known, or if
/// there is no such file.
pub fn conductor_program() -> Result<PathBuf, Error> {
    let program = env::current_exe()
        .map_err(Error::file("find", Path::new("this program")))?
        .with_file_name("herdr-conductor");
    if program.is_file() {
        Ok(program)
    } else {
        Err(Error::Setup(format!(
            "{} is missing: build the whole workspace in the profile of this program",
            program.display()
        )))
    }
}
