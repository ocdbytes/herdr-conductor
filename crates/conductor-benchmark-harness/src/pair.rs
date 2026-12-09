//! A run with two agents at the same time. Each works in its own copy of a
//! small project: the first one decides an interface, the second one builds
//! against it. Hidden tests run on their merged work.
//!
//! On the side with an instructions file, that file names a notes file
//! outside the two copies, which both agents can read and write.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use conductor_core::agent::AgentKind;
use serde_json::{Value, json};

use crate::agent::{Report, Side, instructions_file};
use crate::error::Error;
use crate::herdr::spawn_error;
use crate::setup::Setup;
use crate::tasks::{NO_QUESTIONS, Project, notes_instructions};

/// Longest time that the hidden tests of a project may take.
const TEST_TIMEOUT: Duration = Duration::from_secs(60);

/// What a run with two agents gave.
#[derive(Debug)]
pub struct PairOutcome {
    round: usize,
    project: &'static str,
    side: Side,
    second: AgentKind,
    passed: bool,
    /// The last line that the hidden tests printed.
    test_line: String,
    /// The kinds of the entries that each agent wrote.
    wrote: [String; 2],
    /// The forms in which the entries of the other agent reached each agent.
    got: [String; 2],
    /// Whether an agent changed a file that the other one writes.
    crossed: bool,
    /// The shared notes at the end of the run.
    notes: String,
    /// The tool calls of each agent.
    tool_calls: [Vec<String>; 2],
    times: Times,
    reports: [Report; 2],
    seconds: u64,
}

/// When things happened in a run, in seconds after its start.
#[derive(Debug, Default)]
struct Times {
    /// The end of each agent.
    ended: [Option<u64>; 2],
    /// The last change of the shared notes.
    notes: Option<u64>,
    /// The entries that each agent wrote, joined with `+`.
    wrote: [String; 2],
    /// The first entry of the other agent that reached each agent.
    got: [String; 2],
}

impl PairOutcome {
    /// The names of the columns of [`PairOutcome::line`].
    pub const COLUMNS: &'static str = "ROUND PROJECT  SIDE       SECOND  MERGED  FIRST WROTE           \
                                       SECOND WROTE          SECOND GOT         TURNS     USD   SEC";

    /// Returns whether the hidden tests pass on the merged work.
    pub fn passed(&self) -> bool {
        self.passed
    }

    /// Returns the cost of the run in USD, as Claude Code reports it.
    pub fn cost(&self) -> f64 {
        self.reports[0].cost() + self.reports[1].cost()
    }

    /// Returns why an agent has no usable result, if one has none.
    fn error(&self) -> String {
        let errors: Vec<&str> = self.reports.iter().filter_map(Report::error).collect();
        errors.join("; ")
    }

    /// Returns the run as one line of a table.
    pub fn line(&self) -> String {
        let error = self.error();
        format!(
            "{:<6}{:<9}{:<11}{:<8}{:<8}{:<22}{:<22}{:<16}{:>8}{:>8.3}{:>6}  {}",
            self.round,
            self.project,
            self.side.name(),
            self.second.as_str(),
            if self.passed { "pass" } else { "fail" },
            self.wrote[0],
            self.wrote[1],
            self.got[1],
            format!("{}/{}", self.reports[0].turns(), self.reports[1].turns()),
            self.cost(),
            self.seconds,
            if error.is_empty() {
                &self.test_line
            } else {
                &error
            },
        )
    }

    /// Returns the run as one object of the results file.
    pub fn to_json(&self) -> Value {
        let each =
            |number: fn(&Report) -> f64| [number(&self.reports[0]), number(&self.reports[1])];
        json!({
            "round": self.round,
            "project": self.project,
            "side": self.side.name(),
            "herdr_conductor": self.side.has_plugin(),
            "instructions_file": self.side.has_file(),
            "second_agent": self.second.as_str(),
            "merged_tests_pass": self.passed,
            "test_result": self.test_line,
            "first_agent_wrote": self.wrote[0],
            "second_agent_wrote": self.wrote[1],
            "first_agent_got": self.got[0],
            "second_agent_got": self.got[1],
            "an_agent_changed_a_file_of_the_other": self.crossed,
            "notes": self.notes,
            "tool_calls": self.tool_calls,
            "agents_ended_at_second": self.times.ended,
            "notes_changed_at_second": self.times.notes,
            "entries_written_at_second": self.times.wrote,
            "first_entry_of_the_other_got_at_second": self.times.got,
            "turns": each(Report::turns),
            "output_tokens": each(Report::output_tokens),
            "cached_tokens": each(Report::cached_tokens),
            "usd": self.cost(),
            "seconds": self.seconds,
            "error": self.error(),
        })
    }
}

/// Copies the files of `from` into `to`, but no `.git` folder and no cache
/// of Python.
///
/// # Errors
///
/// Returns an [`Error`] if a file cannot be copied.
pub fn copy_tree(from: &Path, to: &Path) -> Result<(), Error> {
    for file in files_of(from) {
        copy_file(&from.join(&file), &to.join(&file))?;
    }
    Ok(())
}

/// Copies one file, and creates the folder that it goes to.
fn copy_file(from: &Path, to: &Path) -> Result<(), Error> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(Error::file("create", folder))?;
    }
    fs::copy(from, to)
        .map(drop)
        .map_err(Error::file("copy", from))
}

/// Returns the paths of the files below `root`, from `root`, in order.
fn files_of(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if path.is_dir() {
                if name != ".git" && name != "__pycache__" {
                    folders.push(path);
                }
            } else if let Ok(file) = path.strip_prefix(root) {
                found.push(file.to_path_buf());
            }
        }
    }
    found.sort();
    found
}

/// Puts the work of the two agents of `project` together in `merged`.
///
/// `merged` starts as the copy of the first agent, `repo_a`. From the copy
/// of the second agent, `repo_b`, it gets every file that this agent
/// changed or added, except the files that the first agent writes. Returns
/// whether an agent changed a file that the other one writes.
///
/// # Errors
///
/// Returns an [`Error`] if a file cannot be copied.
pub fn merge(
    project: &Project,
    repo_a: &Path,
    repo_b: &Path,
    merged: &Path,
) -> Result<bool, Error> {
    let template = project.folder().join("template");
    let _ = fs::remove_dir_all(merged);
    copy_tree(repo_a, merged)?;

    let differs = |repo: &Path, file: &Path| {
        fs::read(repo.join(file)).ok() != fs::read(template.join(file)).ok()
    };
    let is_of_a = |file: &Path| project.files_a.iter().any(|own| Path::new(own) == file);
    let mut crossed = project
        .files_b
        .iter()
        .any(|file| differs(repo_a, Path::new(file)));
    for file in files_of(repo_b) {
        if is_of_a(&file) {
            crossed |= differs(repo_b, &file);
        } else if differs(repo_b, &file) {
            copy_file(&repo_b.join(&file), &merged.join(&file))?;
        }
    }
    Ok(crossed)
}

/// Runs the hidden tests of `project` on the files in `merged`. Returns
/// whether they pass, and the last line that the test run printed.
///
/// # Errors
///
/// Returns an [`Error`] if the tests cannot be copied, or if `python3`
/// cannot be started.
pub fn hidden_tests(project: &Project, merged: &Path) -> Result<(bool, String), Error> {
    let tests = project.folder().join("hidden/test_merged.py");
    copy_file(&tests, &merged.join("test_merged.py"))?;
    let mut child = Command::new("python3")
        .args(["-m", "unittest", "test_merged"])
        .current_dir(merged)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(spawn_error("python3"))?;
    // A test that hangs is a test that fails.
    let deadline = Instant::now() + TEST_TIMEOUT;
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() >= deadline {
            let _ = child.kill();
        }
        thread::sleep(Duration::from_millis(100));
    }
    let output = child.wait_with_output().map_err(spawn_error("python3"))?;
    let text = String::from_utf8_lossy(&output.stderr);
    let last = text.lines().last().unwrap_or_default().to_owned();
    Ok((output.status.success(), last))
}

/// Returns the seconds from `start` to the last change of `file`, if it was
/// changed after `start`.
fn changed_after(start: SystemTime, file: &Path) -> Option<u64> {
    let changed = fs::metadata(file).ok()?.modified().ok()?;
    changed
        .duration_since(start)
        .ok()
        .map(|time| time.as_secs())
}

/// Runs two agents at the same time on `project`, in the round `round`. The
/// first agent is Claude Code, the second one is of the kind `second`.
///
/// # Errors
///
/// Returns an [`Error`] if a file cannot be written, or if Herdr, the
/// database or `python3` fails. An agent that fails is a result, not an
/// error.
pub fn run(
    setup: &Setup,
    project: &'static Project,
    side: Side,
    second: AgentKind,
    round: usize,
) -> Result<PairOutcome, Error> {
    let kinds = [AgentKind::Claude, second];
    let tags = ["a", "b"];
    let template = project.folder().join("template");
    let mut repos = Vec::new();
    let mut prompts = Vec::new();
    for (tag, file) in tags.iter().zip(["task_a.txt", "task_b.txt"]) {
        let repo = setup.empty_repo(tag)?;
        copy_tree(&template, &repo)?;
        repos.push(repo);
        let file = project.folder().join(file);
        let task = fs::read_to_string(&file).map_err(Error::file("read", &file))?;
        prompts.push(format!("{}\n\n{NO_QUESTIONS}", task.trim()));
    }
    let shared = setup.work().join("shared");
    let notes_file = shared.join("NOTES.md");
    if side.has_file() {
        let _ = fs::remove_dir_all(&shared);
        fs::create_dir_all(&shared).map_err(Error::file("create", &shared))?;
        fs::write(&notes_file, "").map_err(Error::file("write", &notes_file))?;
        for (repo, kind) in repos.iter().zip(kinds) {
            let file = repo.join(instructions_file(kind));
            fs::write(&file, notes_instructions(&notes_file))
                .map_err(Error::file("write", &file))?;
        }
    }
    if side.has_plugin() {
        setup.new_bucket(kinds, None)?;
    }

    let start = Instant::now();
    let started_at = SystemTime::now();
    for index in 0..2 {
        let mut launch = setup.launch(
            kinds[index],
            tags[index],
            &repos[index],
            &prompts[index],
            side,
        );
        if side.has_file() {
            launch = launch.with_shared(&shared);
        }
        setup.start(index, &launch)?;
    }
    let ended = setup.wait(&tags);
    let seconds = start.elapsed().as_secs();
    let mut times = Times {
        ended: tags.map(|tag| changed_after(started_at, &setup.work().join(format!("{tag}.done")))),
        notes: changed_after(started_at, &notes_file),
        ..Times::default()
    };
    let notes = if side.has_file() {
        fs::read_to_string(&notes_file).unwrap_or_default()
    } else {
        String::new()
    };

    let merged = setup.work().join("merged");
    let crossed = merge(project, &repos[0], &repos[1], &merged)?;
    let (passed, test_line) = hidden_tests(project, &merged)?;
    let report = |index: usize| {
        if ended {
            Report::read(setup.work(), tags[index], kinds[index])
        } else {
            Report::failed("the agents did not end in time")
        }
    };

    let reports = [report(0), report(1)];

    // What each agent wrote, and in which forms the entries of the other
    // agent reached it. The first agent is the member 1.
    let mut wrote = [String::new(), String::new()];
    let mut got = [String::new(), String::new()];
    if side.has_plugin() {
        // The database has its times in milliseconds.
        let start_ms = started_at
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |time| time.as_millis());
        for member in 1..=2 {
            wrote[member - 1] = setup.facts(&format!(
                "SELECT kind FROM entry WHERE member_id = {member} ORDER BY id"
            ))?;
            got[member - 1] = setup.facts(&format!(
                "SELECT DISTINCT d.form FROM delivery d JOIN entry e ON e.id = d.entry_id
                 WHERE d.member_id = {member} AND e.member_id IS NOT {member} ORDER BY d.form"
            ))?;
            times.wrote[member - 1] = setup.facts(&format!(
                "SELECT (created_at - {start_ms}) / 1000 FROM entry
                 WHERE member_id = {member} ORDER BY id"
            ))?;
            times.got[member - 1] = setup.facts(&format!(
                "SELECT (d.at - {start_ms}) / 1000 FROM delivery d JOIN entry e
                 ON e.id = d.entry_id
                 WHERE d.member_id = {member} AND e.member_id IS NOT {member}
                 ORDER BY d.at LIMIT 1"
            ))?;
        }
    }
    Ok(PairOutcome {
        round,
        project: project.name,
        side,
        second,
        passed,
        test_line,
        wrote,
        got,
        crossed,
        notes,
        tool_calls: reports
            .each_ref()
            .map(|report| report.tool_calls(started_at, setup.work())),
        times,
        reports,
        seconds,
    })
}
