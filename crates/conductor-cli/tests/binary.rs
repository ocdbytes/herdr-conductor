//! Runs the `herdr-conductor` binary as an agent hook would.
//!
//! A hook must never disturb the agent: whatever goes wrong, the command
//! exits with code 0 and prints nothing.

use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use conductor_core::entry::{EntryKind, NewEntry, Scope};
use conductor_core::id::SessionId;
use conductor_core::install::Report;
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_db::{Database, database_path, state_dir};
use conductor_fixtures::db::{add_member, rows};
use conductor_fixtures::herdr::{MockSocket, serve};
use conductor_fixtures::temp::TempDir;

const INPUT: &str = r#"{"session_id":"session-1","cwd":"/repo","hook_event_name":"SessionStart"}"#;

const PANE: &str = concat!(
    r#"{"id":"herdr-conductor","result":{"type":"pane_info","pane":"#,
    r#"{"pane_id":"w1:p1","terminal_id":"term_1","workspace_id":"w1"}}}"#,
    "\n"
);
const WORKSPACE: &str = concat!(
    r#"{"id":"herdr-conductor","result":{"type":"workspace_info","workspace":"#,
    r#"{"workspace_id":"w1","label":"my project"}}}"#,
    "\n"
);
const PANE_LIST: &str = concat!(
    r#"{"id":"herdr-conductor","result":{"type":"pane_list","panes":["#,
    r#"{"pane_id":"w1:p1","terminal_id":"term_1","workspace_id":"w1"}]}}"#,
    "\n"
);
const WORKSPACE_LIST: &str = concat!(
    r#"{"id":"herdr-conductor","result":{"type":"workspace_list","workspaces":["#,
    r#"{"workspace_id":"w1","label":"my project"}]}}"#,
    "\n"
);

/// Runs `herdr-conductor` with only `variables` in its environment.
fn herdr_conductor(arguments: &[&str], variables: &[(&str, &OsStr)], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_herdr-conductor"))
        .args(arguments)
        .env_clear()
        .envs(variables.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// Runs `herdr-conductor hook start --agent claude` in the pane `w1:p1`.
fn hook_start(socket: &Path, home: &Path, input: &str) -> Output {
    herdr_conductor(
        &["hook", "start", "--agent", "claude"],
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.as_os_str()),
            ("HERDR_PANE_ID", OsStr::new("w1:p1")),
            ("HOME", home.as_os_str()),
        ],
        input,
    )
}

/// Runs `herdr-conductor hook tool --agent claude` in the pane `w1:p1`.
fn hook_tool(socket: &Path, home: &Path, input: &str) -> Output {
    herdr_conductor(
        &["hook", "tool", "--agent", "claude"],
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.as_os_str()),
            ("HERDR_PANE_ID", OsStr::new("w1:p1")),
            ("HOME", home.as_os_str()),
        ],
        input,
    )
}

/// Returns the database file and the error log for `socket` and `home`.
fn files(socket: &Path, home: &Path) -> (PathBuf, PathBuf) {
    let database = database_path(&state_dir(None, home), socket);
    let log = database.with_extension("log");
    (database, log)
}

#[track_caller]
fn assert_silent_success(output: &Output) {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn first_agent_joins_and_the_hook_prints_the_text_for_it() {
    let home = TempDir::new().unwrap();
    let (socket, requests) = serve(&[PANE, WORKSPACE, PANE_LIST, WORKSPACE_LIST]).unwrap();

    let output = hook_start(socket.path(), home.path(), INPUT);

    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    // The text is inside JSON, in the form that the agent reads.
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.starts_with(concat!(
            r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","#,
            r#""additionalContext":"[conductor] You are w1:p1 (claude) "#,
            r#"in the bucket \"main\", with no"#
        )),
        "{text}"
    );
    assert!(
        text.contains("herdr-conductor get <id>` prints one in full"),
        "{text}"
    );
    assert!(text.ends_with(r#"Open entries: none yet.\n"}}"#), "{text}");
    assert_eq!(requests.join().unwrap().unwrap().len(), 4);
    let (database, log) = files(socket.path(), home.path());
    assert!(database.exists(), "no database at {}", database.display());
    assert!(!log.exists(), "{}", std::fs::read_to_string(&log).unwrap());
}

#[test]
fn hook_of_an_agent_that_a_codex_agent_started_changes_nothing() {
    let home = TempDir::new().unwrap();
    let (socket, requests) = serve(&[PANE, WORKSPACE, PANE_LIST, WORKSPACE_LIST]).unwrap();

    // `CODEX_THREAD_ID` shows that a Codex agent started the process.
    let output = herdr_conductor(
        &["hook", "start", "--agent", "claude"],
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.path().as_os_str()),
            ("HERDR_PANE_ID", OsStr::new("w1:p1")),
            ("HOME", home.path().as_os_str()),
            ("CODEX_THREAD_ID", OsStr::new("outer-session")),
        ],
        INPUT,
    );

    assert_silent_success(&output);
    assert_eq!(requests.join().unwrap().unwrap().len(), 4);
    let (database, log) = files(socket.path(), home.path());
    assert!(!log.exists(), "{}", std::fs::read_to_string(&log).unwrap());
    // The agent did not join, so the workspace has no bucket.
    assert_eq!(
        Database::open(database).unwrap().buckets().unwrap().len(),
        0
    );
}

#[test]
fn herdr_that_does_not_answer_is_logged_and_the_hook_prints_nothing() {
    let home = TempDir::new().unwrap();
    // No socket was ever at this path. A listener that the test closes is
    // not enough: a process that another test starts at that moment can
    // hold the socket open for a while.
    let socket = home.path().join("herdr.sock");

    let output = hook_start(&socket, home.path(), INPUT);

    assert_silent_success(&output);
    let log_file = files(&socket, home.path()).1;
    let log = std::fs::read_to_string(&log_file).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(
        log.contains(" hook start: cannot ask Herdr: cannot connect"),
        "{log}"
    );
    // Only the user can read the log, as for the database.
    let mode = std::fs::metadata(&log_file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn bad_hook_input_is_logged_and_the_hook_prints_nothing() {
    let home = TempDir::new().unwrap();
    let (socket, _listener) = MockSocket::bind().unwrap();

    let output = hook_start(socket.path(), home.path(), "not json");

    assert_silent_success(&output);
    let log = std::fs::read_to_string(files(socket.path(), home.path()).1).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(
        log.contains(" hook start: cannot read the hook input"),
        "{log}"
    );
}

#[test]
fn bad_hook_arguments_are_logged_and_the_hook_prints_nothing() {
    let home = TempDir::new().unwrap();
    let (socket, _listener) = MockSocket::bind().unwrap();

    let output = herdr_conductor(
        &["hook", "start", "--agent", "gemini"],
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.path().as_os_str()),
            ("HERDR_PANE_ID", OsStr::new("w1:p1")),
            ("HOME", home.path().as_os_str()),
        ],
        INPUT,
    );

    assert_silent_success(&output);
    let log = std::fs::read_to_string(files(socket.path(), home.path()).1).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("unknown agent kind `gemini`"), "{log}");
}

#[test]
fn agent_outside_herdr_does_nothing() {
    let home = TempDir::new().unwrap();

    let output = herdr_conductor(
        &["hook", "start", "--agent", "claude"],
        &[("HOME", home.path().as_os_str())],
        INPUT,
    );

    assert_silent_success(&output);
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn wrong_command_that_is_no_hook_is_a_usage_error() {
    let output = herdr_conductor(&["nope"], &[], "");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage:"));
}

/// Runs `herdr-conductor reconcile` as Herdr does: without a pane ID.
fn reconcile(socket: &Path, home: &Path) -> Output {
    herdr_conductor(
        &["reconcile"],
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.as_os_str()),
            ("HOME", home.as_os_str()),
        ],
        "",
    )
}

#[test]
fn reconcile_asks_herdr_and_prints_nothing() {
    let home = TempDir::new().unwrap();
    let (socket, requests) = serve(&[PANE_LIST, WORKSPACE_LIST]).unwrap();

    let output = reconcile(socket.path(), home.path());

    assert_silent_success(&output);
    let requests = requests.join().unwrap().unwrap();
    assert!(
        requests[0].contains(r#""method":"pane.list""#),
        "{requests:?}"
    );
    assert!(
        requests[1].contains(r#""method":"workspace.list""#),
        "{requests:?}"
    );
    let (database, _log) = files(socket.path(), home.path());
    assert!(database.exists(), "no database at {}", database.display());
}

#[test]
fn reconcile_fails_with_a_message_when_herdr_does_not_answer() {
    let home = TempDir::new().unwrap();
    // No socket was ever at this path.
    let socket = home.path().join("herdr.sock");

    let output = reconcile(&socket, home.path());

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.starts_with("herdr-conductor reconcile: cannot ask Herdr: cannot connect"),
        "{message}"
    );
}

#[test]
fn reconcile_outside_herdr_fails_with_a_message() {
    let home = TempDir::new().unwrap();

    let output = herdr_conductor(&["reconcile"], &[("HOME", home.path().as_os_str())], "");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("the variables that Herdr sets are missing"),
        "{output:?}"
    );
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

/// Creates the database with a member `session-1` in the pane `w1:p1`.
fn database_with_a_member(socket: &Path, home: &Path) {
    let (file, _log) = files(socket, home);
    let mut database = Database::open(file).unwrap();
    add_member(&mut database, "w1", "backend", "w1:p1", "session-1").unwrap();
}

/// Runs `herdr-conductor` as the shell tool of an agent does.
fn as_agent(
    arguments: &[&str],
    socket: &Path,
    home: &Path,
    session_variable: &str,
    session: &str,
) -> Output {
    herdr_conductor(
        arguments,
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.as_os_str()),
            ("HERDR_PANE_ID", OsStr::new("w9:p9")),
            ("HOME", home.as_os_str()),
            (session_variable, OsStr::new(session)),
        ],
        "",
    )
}

/// Runs `herdr-conductor write` for a finding, as [`as_agent`] does.
fn write(socket: &Path, home: &Path, session_variable: &str, session: &str) -> Output {
    as_agent(
        &[
            "write",
            "finding",
            "--title",
            "the tests need a flag",
            "--scope",
            "*",
            "cargo test --features slow",
        ],
        socket,
        home,
        session_variable,
        session,
    )
}

#[test]
fn write_stores_the_entry_and_prints_its_id() {
    let home = TempDir::new().unwrap();
    // The command only uses the path of the socket, to find the database.
    let socket = home.path().join("herdr.sock");
    database_with_a_member(&socket, home.path());

    for (variable, id) in [("CLAUDE_CODE_SESSION_ID", 1), ("CODEX_THREAD_ID", 2)] {
        let output = write(&socket, home.path(), variable, "session-1");

        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("stored entry {id}\n")
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn write_by_an_agent_that_is_no_member_fails_with_one_line() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");
    database_with_a_member(&socket, home.path());

    let output = write(&socket, home.path(), "CLAUDE_CODE_SESSION_ID", "another");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "herdr-conductor write: this agent is not in a bucket\n"
    );
}

#[test]
fn write_outside_herdr_fails_with_one_line() {
    let home = TempDir::new().unwrap();

    let output = herdr_conductor(
        &["write", "finding", "--title", "t", "--scope", "*", "text"],
        &[("HOME", home.path().as_os_str())],
        "",
    );

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "herdr-conductor write: the variables that Herdr sets are missing\n"
    );
}

#[test]
fn write_with_a_kind_that_does_not_exist_is_a_usage_error() {
    let output = herdr_conductor(
        &["write", "note", "--title", "t", "--scope", "*", "text"],
        &[],
        "",
    );

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.contains("unknown entry kind `note`; the kinds are"),
        "{message}"
    );
}

#[test]
fn get_prints_the_list_of_the_entries_and_one_entry_in_full() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");
    database_with_a_member(&socket, home.path());
    write(&socket, home.path(), "CLAUDE_CODE_SESSION_ID", "session-1");

    for variable in ["CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID"] {
        let list = as_agent(&["get"], &socket, home.path(), variable, "session-1");
        let entry = as_agent(&["get", "1"], &socket, home.path(), variable, "session-1");

        assert!(list.status.success(), "{list:?}");
        assert_eq!(
            String::from_utf8_lossy(&list.stdout),
            "   1  finding   the tests need a flag  *\n"
        );
        assert!(entry.status.success(), "{entry:?}");
        assert_eq!(
            String::from_utf8_lossy(&entry.stdout),
            "entry 1: finding\ntitle: the tests need a flag\nscope: *\nby: w1:p1 (claude)\n\n\
             cargo test --features slow\n"
        );
        assert!(list.stderr.is_empty() && entry.stderr.is_empty());
    }
}

#[test]
fn get_that_cannot_answer_fails_with_one_line() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");
    database_with_a_member(&socket, home.path());
    let variable = "CLAUDE_CODE_SESSION_ID";

    let stranger = as_agent(&["get"], &socket, home.path(), variable, "another");
    let missing = as_agent(&["get", "7"], &socket, home.path(), variable, "session-1");

    for (output, line) in [
        (
            stranger,
            "herdr-conductor get: this agent is not in a bucket\n",
        ),
        (
            missing,
            "herdr-conductor get: entry 7 is not in the bucket of this agent\n",
        ),
    ] {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), line);
    }
}

#[test]
fn get_with_an_id_that_is_not_a_number_is_a_usage_error() {
    let output = herdr_conductor(&["get", "first"], &[], "");

    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}

/// Returns the pre-tool hook input of `session-1` for `tool` on `file`.
fn tool_input(tool: &str, file: &Path) -> String {
    format!(
        r#"{{"session_id":"session-1","cwd":"/repo","hook_event_name":"PreToolUse",
            "tool_name":"{tool}","tool_input":{{"file_path":"{}"}}}}"#,
        file.display()
    )
}

#[test]
fn tool_hook_prints_the_entries_that_cover_the_file() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");
    database_with_a_member(&socket, home.path());
    let (file, _log) = files(&socket, home.path());
    let mut database = Database::open(file).unwrap();
    add_member(&mut database, "w1", "backend", "w1:p2", "session-2").unwrap();
    let author = SessionId::new("session-2").unwrap();
    let finding = NewEntry::new(
        EntryKind::Finding,
        "the tests need a flag",
        "cargo test --features slow",
        Scope::new(["src/*"]).unwrap(),
        None,
        None,
    )
    .unwrap();
    database
        .write_entry(
            &Caller::new(Some(&author), None),
            &finding,
            None,
            Timestamp::from_unix_millis(5),
        )
        .unwrap();
    drop(database);
    let repo = home.path().join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();

    let read = hook_tool(
        &socket,
        home.path(),
        &tool_input("Read", &repo.join("src/a.rs")),
    );
    let edit = hook_tool(
        &socket,
        home.path(),
        &tool_input("Edit", &repo.join("src/a.rs")),
    );

    assert!(read.status.success() && read.stderr.is_empty(), "{read:?}");
    let answer = String::from_utf8_lossy(&read.stdout);
    // The member has had no session start, so the text of one comes first.
    assert!(
        answer.starts_with(concat!(
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","#,
            r#""additionalContext":"[conductor] You are w1:p1 (claude) "#
        )),
        "{answer}"
    );
    assert!(
        answer.contains("[conductor] Entries of your bucket cover src/a.rs. "),
        "{answer}"
    );
    assert!(
        answer.contains(r"entry 1: finding\ntitle: the tests need a flag\n"),
        "{answer}"
    );
    // The agent has read the entry, so its change runs.
    assert_silent_success(&edit);
}

#[test]
fn tool_hook_for_an_agent_that_is_no_member_prints_nothing() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");
    let input = r#"{"session_id":"session-1","cwd":"/repo","tool_name":"Bash",
                    "tool_input":{"command":"cargo test"}}"#;

    let output = hook_tool(&socket, home.path(), input);

    assert_silent_success(&output);
    let (_database, log) = files(&socket, home.path());
    assert!(!log.exists(), "{}", std::fs::read_to_string(&log).unwrap());
}

#[test]
fn bad_input_of_the_tool_hook_is_logged_and_the_hook_prints_nothing() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");

    let output = hook_tool(&socket, home.path(), "not json");

    assert_silent_success(&output);
    let log = std::fs::read_to_string(files(&socket, home.path()).1).unwrap();
    assert!(
        log.contains(" hook tool: cannot read the hook input: "),
        "{log}"
    );
}

/// Runs `herdr-conductor hook stop --agent claude` in the pane `w1:p1`.
fn hook_stop(socket: &Path, home: &Path, input: &str) -> Output {
    herdr_conductor(
        &["hook", "stop", "--agent", "claude"],
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.as_os_str()),
            ("HERDR_PANE_ID", OsStr::new("w1:p1")),
            ("HOME", home.as_os_str()),
        ],
        input,
    )
}

#[test]
fn stop_hook_stores_the_final_message_and_prints_nothing() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");
    database_with_a_member(&socket, home.path());
    let input = r#"{"session_id":"session-1","cwd":"/repo","hook_event_name":"Stop",
        "stop_hook_active":false,"last_assistant_message":"Done."}"#;

    let output = hook_stop(&socket, home.path(), input);

    assert_silent_success(&output);
    let (database, log) = files(&socket, home.path());
    assert_eq!(
        rows(&database, "SELECT member_id, message FROM turn").unwrap(),
        ["1|Done."]
    );
    assert!(!log.exists(), "{}", std::fs::read_to_string(&log).unwrap());
}

#[test]
fn bad_input_of_the_stop_hook_is_logged_and_the_hook_prints_nothing() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");

    let output = hook_stop(&socket, home.path(), "not json");

    assert_silent_success(&output);
    let log = std::fs::read_to_string(files(&socket, home.path()).1).unwrap();
    assert!(
        log.contains(" hook stop: cannot read the hook input: "),
        "{log}"
    );
}

// The install commands, in a home folder that the test makes.

/// Runs `herdr-conductor` with `arguments` for a user whose home folder is `home`.
fn in_home(home: &Path, arguments: &[&str]) -> Output {
    herdr_conductor(arguments, &[("HOME", home.as_os_str())], "")
}

/// Makes the settings folder of Claude Code in `home`, with a setting of
/// the user.
fn claude_settings(home: &Path) -> PathBuf {
    let file = home.join(".claude/settings.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{\n  \"model\": \"opus\"\n}\n").unwrap();
    file
}

#[test]
fn install_shows_the_changes_and_makes_none_without_a_yes() {
    let home = TempDir::new().unwrap();
    let settings = claude_settings(home.path());

    let dry_run = in_home(home.path(), &["install", "--dry-run"]);
    // The test gives no terminal, so nobody can be asked.
    let unanswered = in_home(home.path(), &["install"]);

    assert!(dry_run.status.success(), "{dry_run:?}");
    let shown = String::from_utf8_lossy(&dry_run.stdout);
    assert!(
        shown.contains("/.local/bin/herdr-conductor\n  + a copy of "),
        "{shown}"
    );
    assert!(
        shown.contains("/.local/bin/herdr-conductor hook start --agent claude\n"),
        "{shown}"
    );
    assert!(shown.contains("Codex: no settings folder at "), "{shown}");
    assert!(!unanswered.status.success(), "{unanswered:?}");
    let asked = String::from_utf8_lossy(&unanswered.stdout);
    assert!(
        asked.contains("Run the command with --yes to make these changes."),
        "{asked}"
    );
    assert!(asked.ends_with("Nothing was changed.\n"), "{asked}");
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        "{\n  \"model\": \"opus\"\n}\n"
    );
    assert!(!home.path().join(".local").exists());
}

#[test]
fn install_with_report_prints_records_and_asks_nobody() {
    let home = TempDir::new().unwrap();
    let settings = claude_settings(home.path());
    let report_of = |output: &Output| -> Report {
        assert!(output.status.success(), "{output:?}");
        String::from_utf8_lossy(&output.stdout).parse().unwrap()
    };

    let planned = report_of(&in_home(home.path(), &["install", "--report", "--no-key"]));

    assert!(!planned.is_done());
    assert_eq!(planned.parts()[1].name(), "Claude Code");
    assert_eq!(planned.parts()[1].files()[0].summary(), "add 3 hooks");
    // Without --yes, nothing is changed.
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        "{\n  \"model\": \"opus\"\n}\n"
    );
    assert!(!home.path().join(".local").exists());

    let arguments = ["install", "--yes", "--report", "--no-key"];
    let done = report_of(&in_home(home.path(), &arguments));

    assert!(done.is_done());
    assert_eq!(done.parts()[1].files()[0].summary(), "3 hooks added");
    assert!(home.path().join(".local/bin/herdr-conductor").exists());
    // Then there is nothing left to change.
    assert!(report_of(&in_home(home.path(), &arguments)).is_empty());
}

#[test]
fn install_with_yes_is_undone_by_uninstall_with_yes() {
    let home = TempDir::new().unwrap();
    let settings = claude_settings(home.path());
    let copy = home.path().join(".local/bin/herdr-conductor");
    // Herdr has a configuration folder, and a program that takes every key.
    let herdr_config = home.path().join(".config/herdr/config.toml");
    std::fs::create_dir_all(herdr_config.parent().unwrap()).unwrap();
    let herdr = home.path().join("herdr");
    std::fs::write(&herdr, "#!/bin/sh\necho 'config: ok'\n").unwrap();
    std::fs::set_permissions(&herdr, std::fs::Permissions::from_mode(0o755)).unwrap();
    let variables = [
        ("HOME", home.path().as_os_str()),
        ("HERDR_BIN_PATH", herdr.as_os_str()),
    ];

    let install = herdr_conductor(&["install", "--yes"], &variables, "");

    assert!(install.status.success(), "{install:?}");
    let said = String::from_utf8_lossy(&install.stdout);
    assert!(said.contains("Done.\nThe file from before is "), "{said}");
    // Without a terminal, the text has no colours.
    assert!(said.contains("\n  + [[keys.command]]\n"), "{said}");
    assert!(
        std::fs::read_to_string(&herdr_config)
            .unwrap()
            .contains("key = \"prefix+shift+c\"\n"),
    );
    assert!(
        std::fs::read_to_string(&settings)
            .unwrap()
            .contains("/.local/bin/herdr-conductor hook stop --agent claude"),
    );
    // The copy is the program itself: it finds nothing left to change.
    let from_copy = Command::new(&copy)
        .args(["install", "--dry-run"])
        .env_clear()
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&from_copy.stdout).lines().next(),
        Some("Nothing to change: herdr-conductor is installed.")
    );
    // The program in the build folder is the same, so nothing is replaced.
    assert_silent_success(&in_home(home.path(), &["refresh"]));

    let uninstall = in_home(home.path(), &["uninstall", "--yes"]);

    assert!(uninstall.status.success(), "{uninstall:?}");
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        "{\n  \"model\": \"opus\"\n}\n"
    );
    assert_eq!(std::fs::read_to_string(&herdr_config).unwrap(), "");
    // The copy counts as a herdr-conductor program, so it was removed.
    assert!(!copy.exists());
}

#[test]
fn install_that_cannot_change_a_file_fails_with_a_message() {
    let home = TempDir::new().unwrap();
    let settings = claude_settings(home.path());
    std::fs::write(&settings, "{ not json").unwrap();

    let output = in_home(home.path(), &["install", "--yes"]);

    assert!(!output.status.success(), "{output:?}");
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.starts_with("herdr-conductor install: cannot change the settings in "),
        "{message}"
    );
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{ not json");
    assert!(!home.path().join(".local").exists());
}

#[test]
fn program_file_has_the_marker_that_the_install_looks_for() {
    let marker = conductor_cli::install::PROGRAM_MARKER;
    let file = std::fs::read(env!("CARGO_BIN_EXE_herdr-conductor")).unwrap();

    // An optimised build is not tested here; `--version` prints the marker,
    // which keeps it in the file of every build.
    assert!(
        file.windows(marker.len())
            .any(|part| part == marker.as_bytes())
    );
    let version = herdr_conductor(&["--version"], &[], "");
    assert_eq!(
        String::from_utf8_lossy(&version.stdout),
        format!("herdr-conductor {}\n{marker}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn report_prints_the_numbers_of_the_buckets_of_the_session() {
    let home = TempDir::new().unwrap();
    let socket = home.path().join("herdr.sock");
    database_with_a_member(&socket, home.path());
    write(&socket, home.path(), "CLAUDE_CODE_SESSION_ID", "session-1");

    // The command needs no agent: only the variables that name the session.
    let output = herdr_conductor(
        &["report"],
        &[
            ("HERDR_ENV", OsStr::new("1")),
            ("HERDR_SOCKET_PATH", socket.as_os_str()),
            ("HOME", home.path().as_os_str()),
        ],
        "",
    );

    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Bucket backend (workspace my project)\n  agents   1\n  turns    0, of which 0 wrote an \
         entry\n  entries  1: 1 finding\n\n  No other agent is in the bucket to get these \
         entries.\n"
    );
}

#[test]
fn report_outside_herdr_fails_with_one_line() {
    let output = herdr_conductor(&["report"], &[], "");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "herdr-conductor report: the variables that Herdr sets are missing\n"
    );
}
