//! Checks what the program knows about the Codex CLI: how it reads the hook
//! input of Codex, and how it writes the answer.
//!
//! The `RECORDED_` inputs are what Codex CLI 0.167.0 sent to its hooks in
//! `codex exec` runs on 2026-12-09 (`docs/probes.md`, sections 19 and 20).
//! Only the folder is changed, to `/repo`.

use std::path::{Path, PathBuf};

use conductor_core::agent::{AgentKind, Harness};
use conductor_core::hook::{Access, HookInputError, OutputLimit, Source};

const RECORDED_SESSION_START: &str = concat!(
    r#"{"session_id":"01a2584f-144a-70c0-bba1-ab2d8feb6421","transcript_path":null,"#,
    r#""cwd":"/repo","hook_event_name":"SessionStart","model":"gpt-6.1-sol","#,
    r#""permission_mode":"bypassPermissions","source":"startup"}"#
);

const RECORDED_BASH: &str = concat!(
    r#"{"session_id":"01a2584f-144a-70c0-bba1-ab2d8feb6421","#,
    r#""turn_id":"01a2584f-1985-7110-b506-e89d6c46d481","transcript_path":null,"#,
    r#""cwd":"/repo","hook_event_name":"PreToolUse","model":"gpt-6.1-sol","#,
    r#""permission_mode":"bypassPermissions","tool_name":"Bash","#,
    r#""tool_input":{"command":"ls docs"},"#,
    r#""tool_use_id":"exec-e93f34c3-27d5-414d-97d8-bd8f692a5dd4"}"#
);

const RECORDED_APPLY_PATCH: &str = concat!(
    r#"{"session_id":"01a2584f-144a-70c0-bba1-ab2d8feb6421","#,
    r#""turn_id":"01a2584f-1985-7110-b506-e89d6c46d481","transcript_path":null,"#,
    r#""cwd":"/repo","hook_event_name":"PreToolUse","model":"gpt-6.1-sol","#,
    r#""permission_mode":"bypassPermissions","tool_name":"apply_patch","#,
    r#""tool_input":{"command":"*** Begin Patch\n*** Add File: /repo/target/live/note.txt\n"#,
    r#"+hello\n*** End Patch"},"#,
    r#""tool_use_id":"exec-042eab0c-cbe7-46c2-aa6c-bec151e5b89f"}"#
);

/// One patch that changes two files, adds one, moves one and deletes one,
/// with paths relative to the working directory.
const RECORDED_PATCH_OF_FIVE_FILES: &str = concat!(
    r#"{"session_id":"01a2585a-b6ea-7200-97ff-3e53ca13aaac","#,
    r#""turn_id":"01a2585a-bbe4-71f2-b25c-3b52bba94d83","transcript_path":null,"#,
    r#""cwd":"/repo","hook_event_name":"PreToolUse","model":"gpt-6.1-sol","#,
    r#""permission_mode":"bypassPermissions","tool_name":"apply_patch","#,
    r#""tool_input":{"command":"*** Begin Patch\n*** Update File: target/live/demo/a.txt\n"#,
    r#"@@\n-one\n+two\n*** Update File: target/live/demo/b.txt\n@@\n-alpha\n+beta\n"#,
    r#"*** Add File: target/live/demo/c.txt\n+new\n*** Update File: target/live/demo/d.txt\n"#,
    r#"*** Move to: target/live/demo/e.txt\n@@\n-old name\n+new name\n"#,
    r#"*** Delete File: target/live/demo/f.txt\n*** End Patch"},"#,
    r#""tool_use_id":"exec-287fc7a5-c0c4-4a7b-a5aa-e11f008a571a"}"#
);

const RECORDED_STOP: &str = concat!(
    r#"{"session_id":"01a2584f-144a-70c0-bba1-ab2d8feb6421","#,
    r#""turn_id":"01a2584f-1985-7110-b506-e89d6c46d481","transcript_path":null,"#,
    r#""cwd":"/repo","hook_event_name":"Stop","model":"gpt-6.1-sol","#,
    r#""permission_mode":"bypassPermissions","stop_hook_active":false,"#,
    r#""last_assistant_message":"MARIGOLD\n\nSkipped further checks; no known risk."}"#
);

fn codex() -> &'static dyn Harness {
    AgentKind::Codex.harness()
}

#[test]
fn recorded_session_start_is_read() {
    let input = codex().session_start(RECORDED_SESSION_START).unwrap();

    assert_eq!(
        input.session_id.as_str(),
        "01a2584f-144a-70c0-bba1-ab2d8feb6421"
    );
    assert_eq!(input.cwd, Path::new("/repo"));
    assert_eq!(input.source, Source::Startup);
    assert!(!input.subagent);
}

/// Returns the files that the tool of `input` changes.
fn changed(input: &str) -> Vec<PathBuf> {
    let tool_use = codex().tool_use(input).unwrap();
    assert_eq!(
        tool_use.session_id.as_str().len(),
        36,
        "the session ID is read"
    );
    tool_use
        .accesses
        .iter()
        .map(|access| match access {
            Access::Change(file) => file.clone(),
            other => panic!("apply_patch reads no file: {other:?}"),
        })
        .collect()
}

#[test]
fn recorded_patch_changes_the_file_that_it_adds() {
    assert_eq!(
        changed(RECORDED_APPLY_PATCH),
        [Path::new("/repo/target/live/note.txt")]
    );
}

#[test]
fn recorded_patch_of_several_files_changes_each_of_them() {
    // A relative path is relative to the working directory. A file that is
    // moved counts with its old and its new name.
    let files = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"]
        .map(|name| Path::new("/repo/target/live/demo").join(name));

    assert_eq!(changed(RECORDED_PATCH_OF_FIVE_FILES), files);
}

#[test]
fn file_of_a_patch_counts_once_and_content_is_no_file() {
    let patch = concat!(
        r#"*** Begin Patch\n*** Update File: src/a.rs\n@@\n-old\n"#,
        // Content that looks like a marker has a `+` in front of it.
        r#"+*** Add File: not/a/file.rs\n*** Update File: src/a.rs\n@@\n-x\n+y\n*** End Patch"#
    );
    let input = format!(
        r#"{{"session_id":"01a2584f-144a-70c0-bba1-ab2d8feb6421","cwd":"/repo",
            "tool_name":"apply_patch","tool_input":{{"command":"{patch}"}}}}"#
    );

    assert_eq!(changed(&input), [Path::new("/repo/src/a.rs")]);
}

#[test]
fn other_tools_are_not_known_to_read_or_change_a_file() {
    // Codex reads files with shell commands.
    // A tool name of another agent means nothing here.
    let write = r#"{"session_id":"01a2584f-144a-70c0-bba1-ab2d8feb6421","cwd":"/repo",
                    "tool_name":"Write","tool_input":{"file_path":"/repo/a.rs"}}"#;
    let no_patch = r#"{"session_id":"01a2584f-144a-70c0-bba1-ab2d8feb6421","cwd":"/repo",
                       "tool_name":"apply_patch","tool_input":{}}"#;

    for input in [RECORDED_BASH, write, no_patch] {
        let tool_use = codex().tool_use(input).unwrap();
        assert_eq!(tool_use.accesses, [], "{input}");
        assert_eq!(tool_use.agent_id.as_deref(), None, "{input}");
    }
}

#[test]
fn tool_use_with_the_id_of_a_subagent_has_that_id() {
    let input = r#"{"session_id":"s1","cwd":"/repo","agent_id":"agent-7","tool_name":"Bash"}"#;

    assert_eq!(
        codex().tool_use(input).unwrap().agent_id.as_deref(),
        Some("agent-7")
    );
}

#[test]
fn tool_input_without_a_session_is_refused() {
    let error = codex()
        .tool_use(r#"{"cwd":"/repo","tool_name":"Bash"}"#)
        .unwrap_err();

    assert!(matches!(error, HookInputError::Json(_)), "{error:?}");
}

#[test]
fn recorded_turn_end_is_read_with_the_final_message() {
    let turn = codex().turn_end(RECORDED_STOP).unwrap();

    assert_eq!(
        turn.session_id.as_str(),
        "01a2584f-144a-70c0-bba1-ab2d8feb6421"
    );
    assert_eq!(
        turn.message,
        "MARIGOLD\n\nSkipped further checks; no known risk."
    );
}

#[test]
fn start_that_replaces_the_session_of_the_pane() {
    let replaces = |source| codex().replaces_session(source);

    assert!(replaces(Source::Resume) && replaces(Source::Clear) && replaces(Source::Compact));
    // Codex reports `startup` for a new conversation in a running agent.
    assert!(replaces(Source::Startup));
    assert!(!replaces(Source::Fork) && !replaces(Source::Other));
}

#[test]
fn output_limit_and_variables() {
    assert_eq!(codex().name(), "Codex");
    // Counted in bytes: this character takes four.
    assert_eq!(codex().hook_output_limit(), OutputLimit::bytes(10_000));
    assert_eq!(codex().hook_output_limit().size_of("\u{1f642}"), 4);
    assert_eq!(codex().session_variable(), "CODEX_THREAD_ID");
    // Codex does not give the variable to its own hooks.
    assert_eq!(
        codex().inherited_session_variable(),
        Some("CODEX_THREAD_ID")
    );
}
