//! Checks the program that starts an agent, and the reading of its result.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use conductor_benchmark_harness::agent::{Launch, Report, Side, instructions_file};
use conductor_core::agent::AgentKind;
use conductor_fixtures::temp::TempDir;

/// Writes the program for an agent of `kind` and returns its text.
fn script(kind: AgentKind, plugin: bool) -> String {
    let work = TempDir::new().unwrap();
    let launch = Launch::new(
        kind,
        "b",
        Path::new("/work/repo-b"),
        "Add a retry.",
        "sonnet",
    );
    let launch = if plugin {
        launch.with_plugin(Path::new("/bin/herdr-conductor"), Path::new("/work/state"))
    } else {
        launch
    };

    let file = launch.script(work.path()).unwrap();

    assert_eq!(
        fs::read_to_string(work.path().join("b.prompt.txt")).unwrap(),
        "Add a retry."
    );
    fs::read_to_string(file)
        .unwrap()
        .replace(&work.path().display().to_string(), "<work>")
}

#[test]
fn claude_code_without_the_plugin_has_the_file_tools_and_no_hooks() {
    let script = script(AgentKind::Claude, false);

    assert!(script.contains("cd '/work/repo-b' || exit 1"), "{script}");
    assert!(
        script.contains("CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 claude -p"),
        "{script}"
    );
    assert!(
        script.contains(
            "--model 'sonnet' --allowedTools \"Read\" \"Edit\" \"Write\" \"Glob\" \"Grep\" \\"
        ),
        "{script}"
    );
    assert!(!script.contains("--settings"), "{script}");
    assert!(!script.contains("herdr-conductor"), "{script}");
    assert!(
        script.contains("> '<work>/b.result' 2> '<work>/b.stderr.txt'"),
        "{script}"
    );
    assert!(
        script.ends_with("echo \"exit $?\" > '<work>/b.done'\n"),
        "{script}"
    );
}

#[test]
fn claude_code_with_the_plugin_has_its_hooks_and_its_two_commands() {
    let work = TempDir::new().unwrap();
    let launch = Launch::new(
        AgentKind::Claude,
        "a",
        Path::new("/work/repo-a"),
        "Task.",
        "sonnet",
    )
    .with_plugin(Path::new("/bin/herdr-conductor"), Path::new("/work/state"));

    let script = fs::read_to_string(launch.script(work.path()).unwrap()).unwrap();

    let settings = work.path().join("a.settings.json");
    assert!(
        script.contains(&format!("--settings '{}'", settings.display())),
        "{script}"
    );
    assert!(
        script.contains(
            "\"Bash(/bin/herdr-conductor get:*)\" \"Bash(/bin/herdr-conductor write:*)\""
        ),
        "{script}"
    );
    let hooks = fs::read_to_string(settings).unwrap();
    for command in ["hook start", "hook tool", "hook stop"] {
        let line = format!("/bin/herdr-conductor {command} --agent claude");
        assert!(hooks.contains(&line), "{hooks}");
    }
}

#[test]
fn codex_gets_its_hooks_and_the_folder_of_the_database_for_one_run() {
    let without = script(AgentKind::Codex, false);
    let with = script(AgentKind::Codex, true);

    assert!(
        without.contains("codex exec -s workspace-write --skip-git-repo-check --ephemeral"),
        "{without}"
    );
    assert!(!without.contains("hooks."), "{without}");
    assert!(with.contains("--dangerously-bypass-hook-trust"), "{with}");
    assert!(
        with.contains("-c 'hooks.SessionStart=[{hooks=[{type=\"command\",command=\"/bin/herdr-conductor hook start --agent codex\",timeout=10}]}]'"),
        "{with}"
    );
    assert!(with.contains("-c 'hooks.PreToolUse=["), "{with}");
    assert!(with.contains("-c 'hooks.Stop=["), "{with}");
    assert!(
        with.contains("-c 'sandbox_workspace_write.writable_roots=[\"/work/state\"]'"),
        "{with}"
    );
    assert!(
        with.contains("--json \"$(cat '<work>/b.prompt.txt')\""),
        "{with}"
    );
}

#[test]
fn agent_with_a_shared_folder_may_read_and_write_it() {
    let work = TempDir::new().unwrap();
    let shared = Path::new("/work/shared");
    let launch = |kind| Launch::new(kind, "b", Path::new("/work/repo-b"), "Go.", "sonnet");

    let claude = launch(AgentKind::Claude).with_shared(shared);
    let text = fs::read_to_string(claude.script(work.path()).unwrap()).unwrap();
    assert!(
        text.contains("--model 'sonnet' --add-dir '/work/shared' --allowedTools \"Read\""),
        "{text}"
    );

    // Codex gets one list with the database and the shared folder.
    let codex = launch(AgentKind::Codex)
        .with_plugin(Path::new("/bin/herdr-conductor"), Path::new("/work/state"))
        .with_shared(shared);
    let text = fs::read_to_string(codex.script(work.path()).unwrap()).unwrap();
    assert!(
        text.contains(
            "-c 'sandbox_workspace_write.writable_roots=[\"/work/state\",\"/work/shared\"]'"
        ),
        "{text}"
    );
}

#[test]
fn claude_code_without_the_plugin_can_mark_its_session_start() {
    let work = TempDir::new().unwrap();
    let launch = Launch::new(
        AgentKind::Claude,
        "b",
        Path::new("/work/repo-b"),
        "Go.",
        "sonnet",
    )
    .with_start_marker();

    let text = fs::read_to_string(launch.script(work.path()).unwrap()).unwrap();

    let settings = work.path().join("b.settings.json");
    assert!(
        text.contains(&format!("--settings '{}' ", settings.display())),
        "{text}"
    );
    let hooks = fs::read_to_string(settings).unwrap();
    let marker = work.path().join("b.started");
    assert!(hooks.contains("\"SessionStart\""), "{hooks}");
    assert!(
        hooks.contains(&format!("touch '{}'", marker.display())),
        "{hooks}"
    );
    assert!(!hooks.contains("herdr-conductor"), "{hooks}");
}

#[test]
fn side_tells_what_the_agents_have() {
    let has = Side::ALL.map(|side| (side.name(), side.has_file(), side.has_plugin()));

    assert_eq!(
        has,
        [
            ("nothing", false, false),
            ("file", true, false),
            ("conductor", false, true),
            ("both", true, true),
        ]
    );
    assert_eq!(instructions_file(AgentKind::Claude), "CLAUDE.md");
    assert_eq!(instructions_file(AgentKind::Codex), "AGENTS.md");
}

#[test]
fn report_of_claude_code_has_its_cost_its_turns_and_its_tokens() {
    // The fields that the harness reads, with the values of a real run.
    let result = concat!(
        r#"{"type":"system","subtype":"init"}"#,
        "\n",
        r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":11797,"#,
        r#""num_turns":6,"result":"I wrapped the call.","total_cost_usd":0.1143775,"#,
        r#""usage":{"input_tokens":10,"cache_creation_input_tokens":22031,"#,
        r#""cache_read_input_tokens":142335,"output_tokens":1200},"permission_denials":[]}"#,
        "\n",
    );

    let report = Report::of_claude(result);

    assert_eq!(report.error(), None);
    assert_eq!(report.message(), "I wrapped the call.");
    assert_eq!(report.turns(), 6.0);
    assert_eq!(report.output_tokens(), 1200.0);
    assert_eq!(report.cached_tokens(), 142_335.0);
    assert!((report.cost() - 0.114_377_5).abs() < 1e-9);
}

#[test]
fn run_of_claude_code_that_failed_or_printed_nothing_has_an_error() {
    let failed = Report::of_claude(
        r#"{"type":"result","is_error":true,"result":"Credit balance is too low"}"#,
    );
    let nothing = Report::of_claude("");

    assert_eq!(failed.error(), Some("\"Credit balance is too low\""));
    assert_eq!(nothing.error(), Some("Claude Code printed no result"));
    assert_eq!(nothing.cost(), 0.0);
}

#[test]
fn report_of_claude_code_has_its_tool_calls_and_what_they_gave_back() {
    let events = concat!(
        r#"{"type":"assistant","timestamp":"2026-12-09T12:00:03.500Z","message":{"content":["#,
        r#"{"type":"tool_use","name":"Read","input":{"file_path":"/work/repo-b/CLAUDE.md"}}]}}"#,
        "\n",
        r#"{"type":"user","timestamp":"2026-12-09T12:00:03.600Z","message":{"content":["#,
        r#"{"type":"tool_result","content":"Use `with_backoff(call)`."}]}}"#,
        "\n",
        r#"{"type":"assistant","timestamp":"2026-12-09T12:00:09.000Z","message":{"content":["#,
        r#"{"type":"tool_use","name":"Bash","input":{"command":"~/bin/herdr-conductor get 1"}},"#,
        r#"{"type":"tool_use","name":"Grep","input":{"pattern":"retry"}}]}}"#,
        "\n",
        r#"{"type":"result","is_error":false,"result":"Done."}"#,
        "\n",
    );
    // 12:00:00 of some day, in UTC.
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(20 * 86_400 + 12 * 3600);

    let report = Report::of_claude(events);

    assert_eq!(
        report.tool_calls(start, Path::new("/work")),
        [
            "4 Read repo-b/CLAUDE.md",
            "9 Bash herdr-conductor get 1",
            "9 Grep retry"
        ]
    );
    assert!(report.got_from_a_tool("with_backoff("));
    assert!(!report.got_from_a_tool("retry_call("));
}

#[test]
fn report_of_codex_has_its_commands_without_times() {
    let events = concat!(
        r#"{"type":"item.completed","item":{"type":"command_execution","#,
        r#""command":"cat /work/shared/NOTES.md","aggregated_output":"TtlCache(clock)"}}"#,
        "\n",
        r#"{"type":"item.completed","item":{"type":"command_execution","#,
        r#""command":"cat ~/.codex/config.toml","aggregated_output":""}}"#,
        "\n",
        r#"{"type":"item.completed","item":{"type":"file_change","changes":["#,
        r#"{"path":"/work/repo-b/fx/rates.py","kind":"update"}]}}"#,
        "\n",
        r#"{"type":"turn.completed","usage":{"output_tokens":40,"cached_input_tokens":900}}"#,
        "\n",
    );

    let report = Report::of_codex(events);

    assert_eq!(
        report.tool_calls(SystemTime::UNIX_EPOCH, Path::new("/work")),
        [
            "? shell cat shared/NOTES.md",
            "? shell cat config.toml",
            "? patch repo-b/fx/rates.py"
        ]
    );
    assert!(report.got_from_a_tool("TtlCache("));
    assert_eq!(report.output_tokens(), 40.0);
}

#[test]
fn run_of_codex_that_did_not_complete_its_turn_has_an_error() {
    let events =
        "{\"type\":\"thread.started\"}\n{\"type\":\"error\",\"message\":\"stream closed\"}\n";

    let report = Report::of_codex(events);

    assert_eq!(
        report.error(),
        Some("Codex did not complete its turn: {\"type\":\"error\",\"message\":\"stream closed\"}")
    );
}

#[test]
fn report_of_a_run_that_did_not_end_names_the_reason() {
    let report = Report::failed("the agent did not end in time");

    assert_eq!(report.error(), Some("the agent did not end in time"));
    assert_eq!(report.turns(), 0.0);
}
