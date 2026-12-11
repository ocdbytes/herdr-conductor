//! Checks the rules that tell which stored member an agent is.
//!
//! The stored member is always the same: pane `w1:p1`, terminal `term_1`,
//! session `a`.

use conductor_core::agent::AgentKind;
use conductor_core::hook::Source;
use conductor_core::id::{PaneId, SessionId, TerminalId};
use conductor_core::member::{
    Allocation, Arrival, Caller, Context, Identity, MemberIds, NewMember,
};

fn session(id: &str) -> SessionId {
    SessionId::new(id).unwrap()
}

/// Returns a stored member. An empty text is a missing ID.
fn stored(pane: &str, terminal: &str, session_id: &str) -> MemberIds {
    MemberIds::new(
        (!pane.is_empty()).then(|| PaneId::new(pane).unwrap()),
        (!terminal.is_empty()).then(|| TerminalId::new(terminal).unwrap()),
        (!session_id.is_empty()).then(|| session(session_id)),
    )
}

fn member() -> [MemberIds; 1] {
    [stored("w1:p1", "term_1", "a")]
}

/// An agent that starts a session, and what is known about the start.
struct Start {
    pane: &'static str,
    terminal: &'static str,
    session: &'static str,
    kind: AgentKind,
    source: Source,
    subagent: bool,
    /// Session ID in the environment of the agent's process.
    outer: Option<&'static str>,
    /// Session that Herdr reports for the pane.
    herdr: Option<&'static str>,
}

/// A Claude Code agent that starts session `a` in the stored member's pane.
const START: Start = Start {
    pane: "w1:p1",
    terminal: "term_1",
    session: "a",
    kind: AgentKind::Claude,
    source: Source::Startup,
    subagent: false,
    outer: None,
    herdr: None,
};

fn allocate(start: &Start, members: &[MemberIds]) -> Allocation {
    let pane = PaneId::new(start.pane).unwrap();
    let terminal = TerminalId::new(start.terminal).unwrap();
    let session_id = session(start.session);
    let outer = start.outer.map(session);
    let herdr = start.herdr.map(session);
    Arrival {
        subagent: start.subagent,
        outer_session: outer.as_ref(),
        herdr_session: herdr.as_ref(),
        ..Arrival::new(
            NewMember::new(&pane, &terminal, Some(&session_id), start.kind),
            start.source,
        )
    }
    .allocate(members)
}

fn known(index: usize, identity: Identity) -> Allocation {
    Allocation::Known { index, identity }
}

// The conversation of the member starts again.

#[test]
fn compaction_keeps_the_session_and_the_terminal() {
    let start = Start {
        source: Source::Compact,
        herdr: Some("a"),
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::SameSession));
}

#[test]
fn herdr_restart_gives_the_resumed_agent_a_new_terminal() {
    let start = Start {
        terminal: "term_2",
        source: Source::Resume,
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::Resumed));
}

#[test]
fn conversation_resumed_in_another_pane_is_the_member() {
    let start = Start {
        pane: "w1:p4",
        terminal: "term_4",
        source: Source::Resume,
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::Resumed));
}

#[test]
fn pane_that_was_moved_and_then_restarted_is_found_by_its_session() {
    // The move changed the pane ID and the restart changed the terminal.
    let start = Start {
        pane: "w2:p1",
        terminal: "term_2",
        source: Source::Resume,
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::Resumed));
}

// The agent of the member's pane has another conversation.

#[test]
fn cleared_conversation_is_a_new_session_of_the_member() {
    // Herdr still reports the old session when the hook runs.
    let start = Start {
        session: "b",
        source: Source::Clear,
        herdr: Some("a"),
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::NewSession));
}

#[test]
fn new_agent_in_the_pane_after_an_exit_is_a_new_session_of_the_member() {
    // Herdr reports no session for a pane whose agent has exited.
    let start = Start {
        session: "b",
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::NewSession));
}

#[test]
fn moved_pane_keeps_its_terminal() {
    let start = Start {
        pane: "w2:p1",
        session: "b",
        source: Source::Clear,
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::NewSession));
}

#[test]
fn codex_starts_a_new_conversation_with_the_source_startup() {
    // For Codex, `startup` replaces the session of the pane.
    let start = Start {
        session: "b",
        kind: AgentKind::Codex,
        herdr: Some("a"),
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::NewSession));
}

// Side sessions change nothing.

#[test]
fn agent_that_the_member_runs_in_its_shell_tool_is_a_side_session() {
    // `claude -p` from the shell tool; Herdr still has the member's session.
    let start = Start {
        session: "nested",
        herdr: Some("a"),
        ..START
    };
    assert_eq!(allocate(&start, &member()), Allocation::Side);
}

#[test]
fn nested_agent_in_a_pane_without_a_member_is_a_side_session() {
    let start = Start {
        session: "nested",
        herdr: Some("outer"),
        ..START
    };
    assert_eq!(allocate(&start, &[]), Allocation::Side);
}

#[test]
fn agent_that_a_codex_agent_started_is_a_side_session() {
    let start = Start {
        session: "nested",
        kind: AgentKind::Codex,
        outer: Some("a"),
        ..START
    };
    assert_eq!(allocate(&start, &member()), Allocation::Side);
}

#[test]
fn codex_hook_with_its_own_session_in_the_environment_is_no_side_session() {
    let start = Start {
        kind: AgentKind::Codex,
        outer: Some("a"),
        source: Source::Resume,
        ..START
    };
    assert_eq!(allocate(&start, &member()), known(0, Identity::SameSession));
}

#[test]
fn subagent_is_a_side_session() {
    let start = Start {
        subagent: true,
        ..START
    };
    assert_eq!(allocate(&start, &member()), Allocation::Side);
}

#[test]
fn forked_session_is_a_side_session_while_the_first_one_runs() {
    let start = Start {
        session: "fork",
        source: Source::Fork,
        herdr: Some("a"),
        ..START
    };
    assert_eq!(allocate(&start, &member()), Allocation::Side);
}

// Only the pane ID is the same.

#[test]
fn pane_id_alone_does_not_make_an_agent_a_member() {
    // `locate` runs first and gives a member that it finds the new terminal
    // of its pane. So a member with another terminal is not in this pane.
    let start = Start {
        terminal: "term_2",
        session: "b",
        ..START
    };
    assert_eq!(allocate(&start, &member()), Allocation::Unknown);
}

// Several members.

#[test]
fn session_decides_before_the_terminal_and_the_pane() {
    // Session `a` is resumed in the pane of another member, whose agent exited.
    let members = [
        stored("w1:p2", "term_2", "z"),
        stored("w1:p1", "term_1", "a"),
    ];
    let start = Start {
        pane: "w1:p2",
        terminal: "term_2",
        source: Source::Resume,
        ..START
    };
    assert_eq!(allocate(&start, &members), known(1, Identity::Resumed));
}

// No member.

#[test]
fn agent_that_no_member_has_to_do_with_is_unknown() {
    let start = Start {
        pane: "w1:p2",
        terminal: "term_2",
        session: "b",
        ..START
    };
    assert_eq!(allocate(&start, &member()), Allocation::Unknown);
    assert_eq!(allocate(&start, &[]), Allocation::Unknown);
}

// An agent whose session is not known.

#[test]
fn agent_without_a_known_session_is_found_by_its_terminal_only() {
    let pane = PaneId::new("w1:p1").unwrap();
    let terminal = TerminalId::new("term_1").unwrap();
    let agent = NewMember::new(&pane, &terminal, None, AgentKind::Claude);
    let herdr_session = session("a");
    let arrival = Arrival {
        herdr_session: Some(&herdr_session),
        ..Arrival::new(agent, Source::Other)
    };

    // No session to compare, so no sign of a side session.
    assert!(!arrival.is_side_session());
    assert_eq!(arrival.allocate(&member()), known(0, Identity::NewSession));
    // A member without a stored session does not have "the same session".
    assert_eq!(
        arrival.allocate(&[stored("w1:p9", "term_9", "")]),
        Allocation::Unknown
    );
}

// The agent that runs a command, known from its environment only.

#[test]
fn caller_is_the_member_with_its_session_and_else_the_member_with_its_pane() {
    let members = [
        stored("w1:p1", "term_1", "a"),
        stored("w1:p2", "term_2", "b"),
    ];
    let (pane_one, pane_three) = (PaneId::new("w1:p1").unwrap(), PaneId::new("w1:p3").unwrap());
    let (b, unknown) = (session("b"), session("unknown"));

    // The session decides, also against the pane.
    assert_eq!(
        Caller::new(Some(&b), Some(&pane_one)).find(&members),
        Some(1)
    );
    // Unknown session, such as a second agent in the pane: the pane decides.
    assert_eq!(
        Caller::new(Some(&unknown), Some(&pane_one)).find(&members),
        Some(0)
    );
    assert_eq!(Caller::new(None, Some(&pane_one)).find(&members), Some(0));
    assert_eq!(
        Caller::new(Some(&unknown), Some(&pane_three)).find(&members),
        None
    );
    assert_eq!(Caller::new(None, None).find(&members), None);
}

#[test]
fn context_of_a_caller_is_the_conversation_of_the_member_or_a_named_side_context() {
    let member = stored("w1:p1", "term_1", "a");
    let pane = PaneId::new("w1:p1").unwrap();
    let (a, nested) = (session("a"), session("nested"));
    let side = |name: &str| Context::Side(name.to_owned());

    let main = Caller::new(Some(&a), Some(&pane));
    assert_eq!(main.context(&member), Context::Main);
    assert_eq!(main.context(&member).name(), None);
    let subagent = main.with_subagent(Some("agent-7"));
    assert_eq!(subagent.context(&member), side("agent-7"));
    assert_eq!(subagent.context(&member).name(), Some("agent-7"));
    let other = Caller::new(Some(&nested), Some(&pane));
    assert_eq!(other.context(&member), side("nested"));
    assert_eq!(
        other.with_subagent(Some("agent-7")).context(&member),
        side("nested/agent-7")
    );
    // An empty subagent ID is none.
    assert_eq!(main.with_subagent(Some("")).context(&member), Context::Main);
}

#[test]
fn caller_of_a_member_without_a_stored_session_is_the_member_itself() {
    // The user added the agent in the pane; Herdr did not know its session.
    let member = MemberIds::new(Some(PaneId::new("w1:p1").unwrap()), None, None);
    let pane = PaneId::new("w1:p1").unwrap();
    let a = session("a");

    assert_eq!(
        Caller::new(Some(&a), Some(&pane)).context(&member),
        Context::Main
    );
    assert_eq!(
        Caller::new(None, Some(&pane)).context(&member),
        Context::Main
    );
}
