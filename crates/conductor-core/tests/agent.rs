//! Checks the names of the agent kinds, and the hook input and answers that
//! every kind reads and writes the same way.

use conductor_core::agent::AgentKind;
use conductor_core::hook::{HookInputError, Source, ToolAnswer};

#[test]
fn name_is_parsed_and_printed_the_same_way() {
    for kind in AgentKind::ALL {
        assert_eq!(kind.as_str().parse::<AgentKind>(), Ok(kind));
        assert_eq!(kind.to_string(), kind.as_str());
    }
    assert_eq!("claude".parse(), Ok(AgentKind::Claude));
    assert_eq!("codex".parse(), Ok(AgentKind::Codex));
}

#[test]
fn unknown_name_is_refused_with_the_known_names() {
    let error = "gemini".parse::<AgentKind>().unwrap_err();

    assert_eq!(
        error.to_string(),
        "unknown agent kind `gemini`; the kinds are `claude` and `codex`"
    );
}

#[test]
fn every_kind_has_an_agent_with_its_name() {
    assert_eq!(AgentKind::ALL, [AgentKind::Claude, AgentKind::Codex]);
    assert_eq!(AgentKind::Claude.harness().name(), "Claude Code");
    assert_eq!(AgentKind::all_names(), "Claude Code and Codex");
}

#[test]
fn source_of_a_session_start_is_read_by_its_name() {
    for kind in AgentKind::ALL {
        let source = |field: &str| {
            let input = format!(r#"{{"session_id":"s1","cwd":"/repo"{field}}}"#);
            kind.harness().session_start(&input).unwrap().source()
        };

        assert_eq!(source(r#","source":"startup""#), Source::Startup, "{kind}");
        assert_eq!(source(r#","source":"resume""#), Source::Resume, "{kind}");
        assert_eq!(source(r#","source":"clear""#), Source::Clear, "{kind}");
        assert_eq!(source(r#","source":"compact""#), Source::Compact, "{kind}");
        assert_eq!(source(r#","source":"fork""#), Source::Fork, "{kind}");
        assert_eq!(source(r#","source":"later-name""#), Source::Other, "{kind}");
        assert_eq!(source(""), Source::Other, "{kind}");
    }
}

#[test]
fn session_start_that_cannot_be_used_is_refused() {
    for kind in AgentKind::ALL {
        let error = |input| kind.harness().session_start(input).unwrap_err();

        let not_json = error("not json");
        let no_session = error(r#"{"cwd":"/repo"}"#);
        let empty_session = error(r#"{"session_id":"","cwd":"/repo"}"#);

        assert!(
            matches!(not_json, HookInputError::Json(_)),
            "{kind}: {not_json:?}"
        );
        assert!(
            matches!(no_session, HookInputError::Json(_)),
            "{kind}: {no_session:?}"
        );
        assert!(
            matches!(empty_session, HookInputError::SessionId(_)),
            "{kind}: {empty_session:?}"
        );
    }
}

#[test]
fn text_of_a_session_start_is_printed_as_json() {
    for kind in AgentKind::ALL {
        // Plain text that starts with a bracket would fail in Codex.
        let answer = kind
            .harness()
            .start_answer("[conductor] You are w1:p1.\nOpen entries:\n");

        assert_eq!(
            answer,
            concat!(
                r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","#,
                r#""additionalContext":"[conductor] You are w1:p1.\nOpen entries:\n"}}"#
            ),
            "{kind}"
        );
    }
}

#[test]
fn tool_answer_is_the_json_that_the_agents_read() {
    for kind in AgentKind::ALL {
        let inform = kind
            .harness()
            .tool_answer(&ToolAnswer::Inform("line one\n\"two\""));
        let deny = kind
            .harness()
            .tool_answer(&ToolAnswer::Deny("read this first"));

        assert_eq!(
            inform,
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"line one\n\"two\""}}"#,
            "{kind}"
        );
        assert_eq!(
            deny,
            concat!(
                r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","#,
                r#""permissionDecisionReason":"read this first"}}"#
            ),
            "{kind}"
        );
    }
}

#[test]
fn turn_end_without_a_final_message_has_an_empty_one() {
    for kind in AgentKind::ALL {
        // Codex gives `null` if it has no message.
        for input in [
            r#"{"session_id":"s1","turn_id":"t1","last_assistant_message":null}"#,
            r#"{"session_id":"s1"}"#,
        ] {
            let turn = kind.harness().turn_end(input).unwrap();

            assert_eq!(turn.message(), "", "{kind}: {input}");
        }
    }
}

#[test]
fn turn_end_without_a_valid_session_id_is_refused() {
    for kind in AgentKind::ALL {
        let error = |input| kind.harness().turn_end(input).unwrap_err();

        let missing = error(r#"{"last_assistant_message":"Done."}"#);
        let empty = error(r#"{"session_id":"","last_assistant_message":"Done."}"#);

        assert!(
            matches!(missing, HookInputError::Json(_)),
            "{kind}: {missing:?}"
        );
        assert!(
            matches!(empty, HookInputError::SessionId(_)),
            "{kind}: {empty:?}"
        );
    }
}
