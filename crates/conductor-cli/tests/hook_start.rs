//! Runs the session-start hook against a mock of the Herdr client and a
//! database in a temporary folder.

use std::path::Path;

use conductor_cli::hook::{self, Error, Invocation, Start};
use conductor_core::agent::AgentKind;
use conductor_core::id::SessionId;
use conductor_core::member::Identity;
use conductor_core::time::Timestamp;
use conductor_db::Membership;
use conductor_fixtures::db::{TempDatabase, finding, write_entry};
use conductor_fixtures::herdr::{Call, MockClient, pane, pane_id, workspace_id};
use conductor_herdr::{Pane, Workspace};

const NOW: Timestamp = Timestamp::from_unix_millis(1_000);

/// Hook input as an agent writes it, with the working directory `/repo`.
const INPUT: &str = r#"{"session_id":"session-1","cwd":"/repo","hook_event_name":"SessionStart",
                        "source":"startup"}"#;

/// The path of the `herdr-conductor` program that the hook names in its text.
const PROGRAM: &str = "/opt/herdr-conductor/bin/herdr-conductor";

/// Runs the hook for a Claude Code agent with `pane` as its `HERDR_PANE_ID`.
fn run(
    db: &mut TempDatabase,
    herdr: &MockClient,
    pane: &str,
    input: &str,
    now: Timestamp,
) -> Result<Start, Error> {
    let pane = pane_id(pane);
    let invocation = Invocation::new(&pane, AgentKind::Claude, Path::new(PROGRAM));
    hook::start(input, &invocation, herdr, db.database_mut(), now)
}

/// Runs the hook with `INPUT` at `NOW` and returns the membership.
fn start(db: &mut TempDatabase, herdr: &MockClient, pane: &str) -> Result<Membership, Error> {
    run(db, herdr, pane, INPUT, NOW).map(|start| start.membership())
}

#[test]
fn first_agent_joins_with_what_herdr_reports() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));

    assert_eq!(start(&mut db, &herdr, "w1:p1").unwrap(), Membership::Joined);

    assert_eq!(
        herdr.calls(),
        [
            Call::PaneGet(pane_id("w1:p1")),
            Call::WorkspaceGet(workspace_id("w1")),
            Call::PaneList(None),
            Call::WorkspaceList
        ]
    );
    assert_eq!(
        db.rows("SELECT herdr_id, folder, label FROM workspace")
            .unwrap(),
        ["w1|/repo|my project"]
    );
    assert_eq!(
        db.rows("SELECT pane_id, terminal_id, session_id, agent FROM member")
            .unwrap(),
        ["w1:p1|term_1|session-1|claude"]
    );
}

#[test]
fn moved_pane_joins_in_the_workspace_it_is_in_now() {
    let mut db = TempDatabase::new().unwrap();
    // The environment of the agent still has the old ID `w1:p1`.
    let herdr = MockClient::new()
        .with_pane(pane("w2:p1", "term_1"))
        .with_old_pane_id(pane_id("w1:p1"), pane_id("w2:p1"))
        .with_workspace(Workspace::new(workspace_id("w2"), "second"));

    assert_eq!(start(&mut db, &herdr, "w1:p1").unwrap(), Membership::Joined);

    assert_eq!(
        herdr.calls(),
        [
            Call::PaneGet(pane_id("w1:p1")),
            Call::WorkspaceGet(workspace_id("w2")),
            Call::PaneList(None),
            Call::WorkspaceList
        ]
    );
    assert_eq!(db.rows("SELECT herdr_id FROM workspace").unwrap(), ["w2"]);
    assert_eq!(db.rows("SELECT pane_id FROM member").unwrap(), ["w2:p1"]);
}

#[test]
fn worktree_folder_is_stored_in_place_of_the_working_directory() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace {
            worktree_path: Some("/repo/.worktrees/fix-login".into()),
            ..Workspace::new(workspace_id("w1"), "fix-login")
        });

    start(&mut db, &herdr, "w1:p1").unwrap();

    assert_eq!(
        db.rows("SELECT folder FROM workspace").unwrap(),
        ["/repo/.worktrees/fix-login"]
    );
}

#[test]
fn second_agent_of_the_workspace_does_not_join() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_pane(pane("w1:p2", "term_2"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    start(&mut db, &herdr, "w1:p1").unwrap();

    let membership = start_with(
        &mut db,
        &herdr,
        "w1:p2",
        r#"{"session_id":"session-2","cwd":"/repo","source":"startup"}"#,
    )
    .unwrap();

    assert_eq!(membership, Membership::NotMember);
}

#[test]
fn member_that_starts_a_new_session_keeps_its_row_with_the_new_session_id() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    start(&mut db, &herdr, "w1:p1").unwrap();

    let membership = start_with(
        &mut db,
        &herdr,
        "w1:p1",
        r#"{"session_id":"session-2","cwd":"/repo","source":"clear"}"#,
    )
    .unwrap();

    assert_eq!(membership, Membership::Known(Identity::NewSession));
    assert_eq!(
        db.rows("SELECT pane_id, terminal_id, session_id, context_at FROM member")
            .unwrap(),
        ["w1:p1|term_1|session-2|2000"]
    );
}

#[test]
fn bad_input_is_an_error_before_herdr_is_asked() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new();

    let error = run(&mut db, &herdr, "w1:p1", "not json", NOW).unwrap_err();

    assert!(matches!(error, Error::Input(_)), "{error:?}");
    assert_eq!(herdr.calls(), []);
}

#[test]
fn pane_that_herdr_does_not_know_is_an_error() {
    let mut db = TempDatabase::new().unwrap();

    let error = start(&mut db, &MockClient::new(), "w1:p1").unwrap_err();

    assert!(
        matches!(&error, Error::Herdr(conductor_herdr::Error::Api { code, .. })
            if code == "pane_not_found"),
        "{error:?}"
    );
}

/// Runs the hook with the hook input `input`, at time 2000.
fn start_with(
    db: &mut TempDatabase,
    herdr: &MockClient,
    pane: &str,
    input: &str,
) -> Result<Membership, Error> {
    run(db, herdr, pane, input, Timestamp::from_unix_millis(2_000)).map(|start| start.membership())
}

const MEMBER: &str = "SELECT pane_id, terminal_id, session_id, context_at FROM member";

#[test]
fn agent_that_a_member_runs_in_its_shell_tool_does_not_change_the_member() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    start(&mut db, &herdr, "w1:p1").unwrap();

    // Herdr still has the session of the member for the pane.
    let herdr = MockClient::new()
        .with_pane(Pane {
            agent_session: Some(SessionId::new("session-1").unwrap()),
            ..pane("w1:p1", "term_1")
        })
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    let membership = start_with(
        &mut db,
        &herdr,
        "w1:p1",
        r#"{"session_id":"nested","cwd":"/repo","source":"startup"}"#,
    )
    .unwrap();

    assert_eq!(membership, Membership::SideSession);
    assert_eq!(db.rows(MEMBER).unwrap(), ["w1:p1|term_1|session-1|1000"]);
}

#[test]
fn member_whose_conversation_is_resumed_in_another_pane_is_found_there() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_pane(pane("w1:p4", "term_4"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    start(&mut db, &herdr, "w1:p1").unwrap();

    let membership = start_with(
        &mut db,
        &herdr,
        "w1:p4",
        r#"{"session_id":"session-1","cwd":"/repo","source":"resume"}"#,
    )
    .unwrap();

    assert_eq!(membership, Membership::Known(Identity::Resumed));
    assert_eq!(db.rows(MEMBER).unwrap(), ["w1:p4|term_4|session-1|2000"]);
}

#[test]
fn hook_inside_a_subagent_changes_nothing() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));

    let membership = start_with(
        &mut db,
        &herdr,
        "w1:p1",
        r#"{"session_id":"session-1","cwd":"/repo","source":"startup","agent_id":"a1"}"#,
    )
    .unwrap();

    assert_eq!(membership, Membership::SideSession);
    assert_eq!(db.rows("SELECT id FROM member").unwrap().len(), 0);
}

#[test]
fn agent_that_a_codex_agent_started_changes_nothing() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));

    // The process has inherited `CODEX_THREAD_ID` from the Codex agent.
    let outer = SessionId::new("outer").unwrap();
    let pane = pane_id("w1:p1");
    let invocation = Invocation::new(&pane, AgentKind::Codex, Path::new(PROGRAM))
        .with_outer_session(Some(&outer));
    let start = hook::start(INPUT, &invocation, &herdr, db.database_mut(), NOW).unwrap();
    let membership = start.membership();

    assert_eq!(membership, Membership::SideSession);
    assert_eq!(db.rows("SELECT id FROM member").unwrap().len(), 0);
}

#[test]
fn new_conversation_after_a_herdr_restart_keeps_the_member() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    start(&mut db, &herdr, "w1:p1").unwrap();

    // After a restart of Herdr the pane has a new terminal.
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_9"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    let membership = start_with(
        &mut db,
        &herdr,
        "w1:p1",
        r#"{"session_id":"session-2","cwd":"/repo","source":"startup"}"#,
    )
    .unwrap();

    assert_eq!(membership, Membership::Known(Identity::NewSession));
    assert_eq!(db.rows(MEMBER).unwrap(), ["w1:p1|term_9|session-2|2000"]);
}

// The text for a member.

const DELIVERIES: &str = "SELECT member_id, entry_id, form, at FROM delivery ORDER BY entry_id";

/// A workspace with two panes, whose member is `session-1` in `w1:p1`.
fn bucket_with_a_member() -> (TempDatabase, MockClient) {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_pane(pane("w1:p2", "term_2"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));
    assert_eq!(start(&mut db, &herdr, "w1:p1").unwrap(), Membership::Joined);
    (db, herdr)
}

/// Writes a finding with the title `title` at time 1500, as the member.
fn write(db: &mut TempDatabase, title: &str) {
    write_entry(db.database_mut(), "session-1", &finding(title), None, 1_500).unwrap();
}

#[test]
fn first_agent_gets_the_text_for_its_new_bucket() {
    let mut db = TempDatabase::new().unwrap();
    let herdr = MockClient::new()
        .with_pane(pane("w1:p1", "term_1"))
        .with_workspace(Workspace::new(workspace_id("w1"), "my project"));

    let start = run(&mut db, &herdr, "w1:p1", INPUT, NOW).unwrap();

    assert_eq!(start.membership(), Membership::Joined);
    let text = start.text().unwrap();
    assert!(
        text.starts_with(
            "[conductor] You are w1:p1 (claude) in the bucket \"main\", with no other agent yet. "
        ),
        "{text}"
    );
    // What the hook prints has the text in the form that the agent reads.
    let answer = start.answer().unwrap();
    assert!(
        answer.starts_with(concat!(
            r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","#,
            r#""additionalContext":"[conductor] You are "#
        )),
        "{answer}"
    );
    assert!(answer.ends_with(r#"\n"}}"#), "{answer}");
    assert!(
        text.contains("`/opt/herdr-conductor/bin/herdr-conductor get <id>`"),
        "{text}"
    );
    assert!(
        text.contains("`/opt/herdr-conductor/bin/herdr-conductor write <kind> "),
        "{text}"
    );
    assert!(text.ends_with("\nOpen entries: none yet.\n"), "{text}");
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn member_that_starts_a_session_gets_the_titles_and_they_are_recorded() {
    let (mut db, herdr) = bucket_with_a_member();
    write(&mut db, "tests need a flag");
    write(&mut db, "the build needs node 22");

    // After `/clear` the agent has lost what it wrote.
    let start = start_text(
        &mut db,
        &herdr,
        r#"{"session_id":"session-2","cwd":"/repo","source":"clear"}"#,
    );

    assert_eq!(start.membership(), Membership::Known(Identity::NewSession));
    let text = start.text().unwrap();
    assert!(
        text.ends_with(
            "\nOpen entries:\n   \
               2  finding   the build needs node 22  *\n   \
               1  finding   tests need a flag        *\n"
        ),
        "{text}"
    );
    assert_eq!(
        db.rows(DELIVERIES).unwrap(),
        ["1|1|title|2000", "1|2|title|2000"]
    );
}

/// Runs the hook for the pane `w1:p1` at time 2000 with the input `input`.
fn start_text(db: &mut TempDatabase, herdr: &MockClient, input: &str) -> Start {
    run(
        db,
        herdr,
        "w1:p1",
        input,
        Timestamp::from_unix_millis(2_000),
    )
    .unwrap()
}

#[test]
fn text_is_given_again_at_every_start_of_a_session() {
    let (mut db, herdr) = bucket_with_a_member();
    write(&mut db, "tests need a flag");

    // A compaction keeps the session, and a resume starts it again.
    for source in ["compact", "resume"] {
        let input = format!(r#"{{"session_id":"session-1","cwd":"/repo","source":"{source}"}}"#);
        let start = start_text(&mut db, &herdr, &input);

        assert_eq!(start.membership(), Membership::Known(Identity::SameSession));
        let text = start.text().unwrap();
        assert!(
            text.ends_with("  1  finding   tests need a flag  *\n"),
            "{text}"
        );
    }
    assert_eq!(
        db.rows(DELIVERIES).unwrap(),
        ["1|1|title|2000", "1|1|title|2000"]
    );
}

#[test]
fn agent_that_is_no_member_and_a_side_session_get_no_text() {
    let (mut db, herdr) = bucket_with_a_member();
    write(&mut db, "tests need a flag");

    let other = run(
        &mut db,
        &herdr,
        "w1:p2",
        r#"{"session_id":"session-9","cwd":"/repo","source":"startup"}"#,
        NOW,
    )
    .unwrap();
    let subagent = start_text(
        &mut db,
        &herdr,
        r#"{"session_id":"session-1","cwd":"/repo","source":"startup","agent_id":"a1"}"#,
    );

    assert_eq!(other.membership(), Membership::NotMember);
    assert_eq!((other.text(), other.answer()), (None, None));
    assert_eq!(subagent.membership(), Membership::SideSession);
    assert_eq!((subagent.text(), subagent.answer()), (None, None));
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), 0);
}

#[test]
fn list_that_is_too_long_is_cut_and_only_the_listed_titles_are_recorded() {
    let (mut db, herdr) = bucket_with_a_member();
    // 150 lines of 99 characters are over the 10,000 that Claude Code allows.
    for number in 1..=150 {
        write(&mut db, &format!("{number:03} {}", "x".repeat(76)));
    }

    let start = start_text(
        &mut db,
        &herdr,
        r#"{"session_id":"session-1","cwd":"/repo","source":"compact"}"#,
    );

    let text = start.text().unwrap();
    assert!(text.encode_utf16().count() <= 10_000, "{}", text.len());
    let listed = text
        .lines()
        .filter(|line| line.contains("  finding  "))
        .count();
    assert!(listed > 50 && listed < 150, "{listed} listed");
    let note = format!(
        "({} more are not listed here; `/opt/herdr-conductor/bin/herdr-conductor get` lists all.)\n",
        150 - listed
    );
    assert!(text.ends_with(&note), "{text}");
    assert_eq!(db.rows(DELIVERIES).unwrap().len(), listed);
}

#[test]
fn path_of_the_program_is_quoted_when_a_shell_would_split_it() {
    let (mut db, herdr) = bucket_with_a_member();
    let pane = pane_id("w1:p1");
    let program = Path::new("/Users/me/my tools/it's/herdr-conductor");
    let invocation = Invocation::new(&pane, AgentKind::Claude, program);

    let start = hook::start(INPUT, &invocation, &herdr, db.database_mut(), NOW).unwrap();

    let text = start.text().unwrap();
    assert!(
        text.contains(r"`'/Users/me/my tools/it'\''s/herdr-conductor' get`"),
        "{text}"
    );
}
