//! Measures how long one call of the pre-tool hook takes, for buckets of
//! different sizes. The hook runs before every tool call of every agent.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use conductor_core::entry::{EntryKind, NewEntry, Scope};
use conductor_core::repository::Repository;
use conductor_db::{Database, database_path, state_dir};
use conductor_fixtures::db::{add_member, write_entry};
use conductor_fixtures::temp::TempDir;

use crate::error::Error;

/// Most calls that the member may need until it has been given everything.
const MAX_FIRST_CALLS: usize = 500;

/// The sizes of the buckets that are measured, in entries.
const SIZES: [usize; 3] = [10, 100, 1000];

/// A database with one bucket, in a home folder of its own.
struct Session<'a> {
    program: &'a Path,
    home: TempDir,
    socket: PathBuf,
    /// The repository that the entries and the changed file are in.
    repo: PathBuf,
}

impl<'a> Session<'a> {
    /// Creates a bucket with the members `a` and `b`. The member `a` has
    /// written `entries` entries: every second one is for the whole bucket,
    /// the others are for one folder each.
    fn with_entries(program: &'a Path, entries: usize) -> Result<Self, Error> {
        let scratch = Path::new("a temporary folder");
        let home = TempDir::new().map_err(Error::file("create", scratch))?;
        let socket = home.path().join("herdr.sock");
        let repo = home.path().join("repo");
        let marker = repo.join(".git");
        fs::create_dir_all(&marker).map_err(Error::file("create", &marker))?;

        let file = database_path(&state_dir(None, home.path()), &socket);
        let mut database = Database::open(&file)?;
        let fixture = |error| Error::file("fill", &file)(error);
        add_member(&mut database, "w1", "backend", "w1:p1", "a").map_err(fixture)?;
        add_member(&mut database, "w1", "backend", "w1:p2", "b").map_err(fixture)?;
        for number in 0..entries {
            let scope = if number % 2 == 0 {
                Scope::whole_bucket()
            } else {
                // invariant: a folder of the repository is a valid scope.
                Repository::new(&repo)
                    .scope([format!("src/dir{number}/*")], &repo)
                    .expect("a path inside the repository")
            };
            // invariant: the texts of the measurement are valid.
            let finding = NewEntry::new(
                EntryKind::Finding,
                &format!("finding number {number} of the measurement"),
                "A statement of the usual length: what was found, and where it matters.",
                scope,
                None,
                None,
            )
            .expect("a valid entry");
            write_entry(&mut database, "a", &finding, None, 10).map_err(fixture)?;
        }
        Ok(Self {
            program,
            home,
            socket,
            repo,
        })
    }

    /// Runs the hook for a change of `file` by the member `b`. Returns the
    /// time that the process took, and whether it printed something.
    fn tool_hook(&self, file: &Path) -> Result<(Duration, bool), Error> {
        let input = format!(
            r#"{{"session_id":"b","cwd":"{}","hook_event_name":"PreToolUse",
                "tool_name":"Edit","tool_input":{{"file_path":"{}"}}}}"#,
            self.repo.display(),
            file.display()
        );
        let variables = [
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", self.socket.as_os_str()),
            ("HERDR_PANE_ID", OsStr::new("w1:p2")),
            ("HOME", self.home.path().as_os_str()),
        ];
        let arguments = ["hook", "tool", "--agent", "claude"];
        let (time, printed) = timed(self.program, &arguments, &variables, &input)?;
        Ok((time, !printed.is_empty()))
    }
}

/// Runs `program` with only `variables` in its environment. Returns the time
/// from its start to its end, and what it printed.
fn timed(
    program: &Path,
    arguments: &[&str],
    variables: &[(&str, &OsStr)],
    input: &str,
) -> Result<(Duration, Vec<u8>), Error> {
    let failed = |source| Error::Spawn {
        program: program.display().to_string(),
        source,
    };
    let start = Instant::now();
    let mut child = Command::new(program)
        .args(arguments)
        .env_clear()
        .envs(variables.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).map_err(failed)?;
    }
    let output = child.wait_with_output().map_err(failed)?;
    Ok((start.elapsed(), output.stdout))
}

/// Returns one line of the table for `times`: the median, the 95th
/// percentile and the longest time, in milliseconds.
fn line(call: &str, mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let millis = |index: usize| {
        let index = index.min(times.len().saturating_sub(1));
        times.get(index).map_or(0.0, Duration::as_secs_f64) * 1000.0
    };
    format!(
        "{call:<46}{:>8.1}{:>8.1}{:>8.1}",
        millis(times.len() / 2),
        millis(times.len() * 95 / 100),
        millis(times.len().saturating_sub(1))
    )
}

/// Measures the pre-tool hook of the `herdr-conductor` at `program`, with
/// `calls` calls for each line. `print` gets the lines of a table.
///
/// The bucket has two members. One has written the entries; the hook runs
/// for the other one, for a change of a file that one entry covers.
///
/// # Errors
///
/// Returns an [`Error`] if a scratch database cannot be made, if the program
/// cannot be started, or if the hook never has nothing new for the member.
pub fn run(program: &Path, calls: usize) -> Result<(), Error> {
    println!(
        "{:<46}{:>8}{:>8}{:>8}",
        "CALL (times in ms)", "MEDIAN", "P95", "MAX"
    );

    // The start of the process alone, as the lower limit.
    timed(program, &["--version"], &[], "")?;
    let starts = (0..calls)
        .map(|_| timed(program, &["--version"], &[], "").map(|(time, _)| time))
        .collect::<Result<Vec<_>, _>>()?;
    println!("{}", line("start of the program (--version)", starts));

    for entries in SIZES {
        let session = Session::with_entries(program, entries)?;
        let file = session.repo.join("src/dir1/lib.rs");

        // The first calls give the member the session-start text, the
        // titles and the entry of the file, until nothing is new.
        let mut first = Vec::new();
        loop {
            let (time, printed) = session.tool_hook(&file)?;
            if !printed {
                break;
            }
            first.push(time);
            if first.len() >= MAX_FIRST_CALLS {
                return Err(Error::Setup(
                    "the hook never has nothing new for the member".to_owned(),
                ));
            }
        }
        let given = first.len();
        let label = format!("{entries} entries: calls that give them ({given})");
        println!("{}", line(&label, first));

        // The usual call: nothing is new for the member.
        let usual = (0..calls)
            .map(|_| session.tool_hook(&file).map(|(time, _)| time))
            .collect::<Result<Vec<_>, _>>()?;
        let label = format!("{entries} entries: a call with nothing new");
        println!("{}", line(&label, usual));
    }
    Ok(())
}
