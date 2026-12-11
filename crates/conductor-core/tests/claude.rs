//! Checks what the program knows about Claude Code: how it reads the hook
//! input of Claude Code, and how it writes the answer.

use std::path::Path;

use conductor_core::agent::{AgentKind, Harness};
use conductor_core::hook::{Access, HookInputError, OutputLimit, Source};

fn claude() -> &'static dyn Harness {
    AgentKind::Claude.harness()
}

#[test]
fn session_start_of_claude_code_is_read() {
    // The fields that Claude Code 2.1 sent in the probes, with other values.
    let input = claude()
        .session_start(
            r#"{"session_id":"dd9b1ec0-63ca-4d14-b5c9-1a6f9802d466",
            "transcript_path":"/home/me/.claude/projects/x/dd9b1ec0.jsonl",
            "cwd":"/repo","hook_event_name":"SessionStart","source":"startup",
            "model":"claude-fable-5-2"}"#,
        )
        .unwrap();

    assert_eq!(
        input.session_id.as_str(),
        "dd9b1ec0-63ca-4d14-b5c9-1a6f9802d466"
    );
    assert_eq!(input.cwd, Path::new("/repo"));
}

#[test]
fn session_start_in_a_subagent_is_marked() {
    let is_subagent = |field: &str| {
        let input = format!(r#"{{"session_id":"s1","cwd":"/repo"{field}}}"#);
        claude().session_start(&input).unwrap().subagent
    };

    assert!(is_subagent(r#","agent_id":"agent-7""#));
    assert!(!is_subagent(r#","agent_id":"""#));
    assert!(!is_subagent(""));
}

/// Returns the hook input for `tool`; `tool_input` is the JSON of its input.
fn tool_input(tool: &str, tool_input: &str) -> String {
    format!(
        r#"{{"session_id":"session-1","transcript_path":"/home/me/x.jsonl","cwd":"/repo",
            "permission_mode":"default","hook_event_name":"PreToolUse",
            "tool_name":"{tool}","tool_input":{tool_input},"tool_use_id":"toolu_1"}}"#
    )
}

#[test]
fn tool_that_reads_or_changes_a_file_is_read_with_the_file() {
    let access = |tool: &str| {
        let input = tool_input(tool, r#"{"file_path":"/repo/src/lex.rs","content":"x"}"#);
        claude().tool_use(&input).unwrap().accesses.to_vec()
    };
    let file = Path::new("/repo/src/lex.rs").to_path_buf();

    assert_eq!(access("Read"), [Access::Read(file.clone())]);
    assert_eq!(access("Edit"), [Access::Change(file.clone())]);
    assert_eq!(access("Write"), [Access::Change(file)]);
}

#[test]
fn tool_that_names_no_file_has_no_access() {
    let bash = tool_input("Bash", r#"{"command":"cargo test"}"#);
    // `Grep` has a path, but in another field, and it changes nothing.
    let grep = tool_input("Grep", r#"{"pattern":"x","path":"/repo/src"}"#);
    // A tool of a server that this program does not know.
    let other = tool_input("mcp__files__write", r#"{"file_path":"/repo/a"}"#);
    let no_input = r#"{"session_id":"session-1","cwd":"/repo","tool_name":"Read"}"#;

    for input in [bash.as_str(), grep.as_str(), other.as_str(), no_input] {
        let tool_use = claude().tool_use(input).unwrap();
        assert_eq!(tool_use.accesses, [], "{input}");
        assert_eq!(tool_use.session_id.as_str(), "session-1");
    }
}

#[test]
fn relative_file_is_relative_to_the_working_directory() {
    let input = tool_input("Read", r#"{"file_path":"src/lex.rs"}"#);

    let tool_use = claude().tool_use(&input).unwrap();

    let file = Path::new("/repo/src/lex.rs").to_path_buf();
    assert_eq!(tool_use.accesses, [Access::Read(file)]);
}

#[test]
fn tool_use_in_a_subagent_has_the_id_of_the_subagent() {
    let main = tool_input("Read", r#"{"file_path":"/repo/a"}"#);
    let subagent = main.replacen('{', r#"{"agent_id":"agent-7","agent_type":"Explore","#, 1);
    let empty = main.replacen('{', r#"{"agent_id":"","#, 1);

    assert_eq!(claude().tool_use(&main).unwrap().agent_id.as_deref(), None);
    assert_eq!(
        claude().tool_use(&subagent).unwrap().agent_id.as_deref(),
        Some("agent-7")
    );
    assert_eq!(claude().tool_use(&empty).unwrap().agent_id.as_deref(), None);
}

#[test]
fn tool_input_without_a_session_is_refused() {
    let error = claude()
        .tool_use(r#"{"cwd":"/repo","tool_name":"Read"}"#)
        .unwrap_err();

    assert!(matches!(error, HookInputError::Json(_)), "{error:?}");
}

#[test]
fn turn_end_is_read_with_the_final_message() {
    // The fields that Claude Code sends for `Stop`, with other values.
    let turn = claude()
        .turn_end(
            r#"{"session_id":"session-1","transcript_path":"/home/me/x.jsonl","cwd":"/repo",
            "permission_mode":"default","hook_event_name":"Stop","stop_hook_active":false,
            "last_assistant_message":"Done.\n\n`parse()` returns a `Result` now."}"#,
        )
        .unwrap();

    assert_eq!(turn.session_id.as_str(), "session-1");
    assert_eq!(turn.message, "Done.\n\n`parse()` returns a `Result` now.");
}

#[test]
fn start_that_replaces_the_session_of_the_pane() {
    let replaces = |source| claude().replaces_session(source);

    assert!(replaces(Source::Resume) && replaces(Source::Clear) && replaces(Source::Compact));
    // These can come from a second agent process in the pane.
    assert!(!replaces(Source::Startup) && !replaces(Source::Fork) && !replaces(Source::Other));
}

#[test]
fn output_limit_and_variables() {
    assert_eq!(claude().name(), "Claude Code");
    // Counted in UTF-16 code units: this character takes two.
    assert_eq!(
        claude().hook_output_limit(),
        OutputLimit::utf16_units(10_000)
    );
    assert_eq!(claude().hook_output_limit().size_of("\u{1f642}"), 2);
    assert_eq!(claude().session_variable(), "CLAUDE_CODE_SESSION_ID");
    assert_eq!(claude().inherited_session_variable(), None);
}
