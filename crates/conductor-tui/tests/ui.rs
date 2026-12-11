//! Draws the plugin pane on a test screen and checks the text.

use std::path::{Path, PathBuf};

use conductor_core::agent::AgentKind;
use conductor_core::bucket::{ArchivedBucket, Bucket, BucketId};
use conductor_core::entry::{Entry, EntryId, EntryKind};
use conductor_core::hook::Source;
use conductor_core::id::{PaneId, SessionId, TerminalId};
use conductor_core::member::{Arrival, Member, MemberIds, NewMember};
use conductor_core::reconcile::{LivePane, Snapshot};
use conductor_core::time::Timestamp;
use conductor_core::turn::{Turn, TurnId};
use conductor_core::workspace::{NewWorkspace, OpenWorkspace};
use conductor_fixtures::db::{TempDatabase, add_member, two_buckets, write_finding};
use conductor_fixtures::herdr::{Call, MockClient, pane, workspace_id};
use conductor_herdr::{Agent, Pane, Workspace};
use conductor_tui::app::{App, Dialog};
use conductor_tui::contents::Contents;
use conductor_tui::toggle::TERMINAL_TITLE;
use conductor_tui::ui::draw;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

/// The time at which the tests draw.
const NOW: Timestamp = Timestamp::from_unix_millis(100 * 60_000);

/// Draws `contents` on a screen of 12 lines and returns its text.
fn screen(contents: &Result<Contents, String>) -> String {
    screen_at(contents, 12, &[]).0
}

/// Presses `keys`, draws on a screen of `height` lines, and returns its text
/// and the scroll position of the first screen after the drawing.
fn screen_at(contents: &Result<Contents, String>, height: u16, keys: &[KeyCode]) -> (String, u16) {
    let mut app = app_after(contents, keys);
    let screen = screen_of(contents, &mut app, 120, height);
    (screen, app.scroll())
}

/// Returns the position of `text` on `screen`.
#[track_caller]
fn position(screen: &str, text: &str) -> usize {
    screen
        .find(text)
        .unwrap_or_else(|| panic!("{text} is missing:\n{screen}"))
}

/// Returns an agent in `pane_id`. Its workspace is the part before the colon.
fn agent(pane_id: &str, kind: &str, status: &str, session: &str) -> Agent {
    Agent {
        kind: Some(kind.to_owned()),
        session_id: Some(SessionId::new(session).unwrap()),
        ..Agent::new(
            PaneId::new(pane_id).unwrap(),
            TerminalId::new("term_1").unwrap(),
            workspace_id(pane_id.split(':').next().unwrap()),
            status,
        )
    }
}

/// Returns `agent` with the terminal title `title`.
fn titled(agent: Agent, title: &str) -> Agent {
    Agent {
        title: Some(title.to_owned()),
        ..agent
    }
}

/// Returns `pane` with the working directory `cwd`.
fn in_folder(pane: Pane, cwd: &str) -> Pane {
    Pane {
        cwd: Some(cwd.into()),
        ..pane
    }
}

/// Returns `workspace` with the Git worktree `path`.
fn with_worktree(workspace: Workspace, path: &str) -> Workspace {
    Workspace {
        worktree_path: Some(path.into()),
        ..workspace
    }
}

/// Returns a member that joined 40 minutes before `NOW`. It has no terminal
/// ID if it has no pane ID.
fn member(pane_id: Option<&str>, kind: AgentKind, session: &str) -> Member {
    Member::new(
        MemberIds::new(
            pane_id.map(|id| PaneId::new(id).unwrap()),
            pane_id.map(|_| TerminalId::new("term_1").unwrap()),
            Some(SessionId::new(session).unwrap()),
        ),
        kind,
        Timestamp::from_unix_millis(60 * 60_000),
    )
}

/// Returns a bucket with the name `main`.
fn bucket(workspace: Option<&str>, members: Vec<Member>) -> Bucket {
    Bucket::new(
        BucketId::from_row_id(1),
        "main",
        workspace.map(workspace_id),
        members,
    )
}

#[test]
fn buckets_of_the_workspace_are_shown_with_their_members() {
    let contents = Contents::new(
        workspace_id("w1"),
        vec![
            agent("w1:p1", "claude", "working", "session-one"),
            agent("w1:p2", "codex", "idle", "session-two"),
            agent("w2:p1", "claude", "blocked", "session-three"),
        ],
        vec![pane("w1:p1", "term_1"), pane("w1:p2", "term_1")],
        vec![
            bucket(
                Some("w1"),
                vec![member(Some("w1:p1"), AgentKind::Claude, "session-one")],
            ),
            bucket(
                Some("w2"),
                vec![member(Some("w2:p1"), AgentKind::Claude, "session-three")],
            ),
        ],
    );

    let screen = screen(&Ok(contents));

    // The first line: the program, the workspace, the state of the hooks.
    let top = [
        "\" Conductor \u{2500}",
        "\u{2500} my project \u{2500}",
        "\u{2500} hooks installed \"",
    ];
    let positions: Vec<usize> = top.iter().map(|part| position(&screen, part)).collect();
    assert!(positions.is_sorted(), "{screen}");
    // A bucket has a line of its own, and its agents are under it. A rule
    // is between it and the agents that are in no bucket.
    let bucket = position(&screen, "\" main ");
    let facts = position(&screen, " 1 agent · no entries \"");
    let member = position(&screen, "\"   ● claude  -  working");
    let no_bucket = position(&screen, "\" not in a bucket");
    let other = position(&screen, "\"   ● codex   -  idle");
    assert!(
        bucket < facts && facts < member && member < no_bucket && no_bucket < other,
        "{screen}"
    );
    let rule = "\u{2500}".repeat(118);
    assert!(screen[member..no_bucket].contains(&rule), "{screen}");
    // The pane of an agent is at the end of its row.
    position(&screen, "w1:p1 \"");
    position(&screen, "w1:p2 \"");
    assert_eq!(screen.matches(" main ").count(), 1, "{screen}");
    for hidden in ["w2:p1", "blocked", "session-three"] {
        assert!(!screen.contains(hidden), "{hidden} is shown:\n{screen}");
    }
}

#[test]
fn member_without_a_pane_or_without_an_agent_is_marked() {
    let contents = Contents::new(
        workspace_id("w1"),
        Vec::new(),
        vec![pane("w1:p1", "term_1")],
        vec![bucket(
            Some("w1"),
            vec![
                member(None, AgentKind::Codex, "session-one"),
                // The agent has exited; its pane is open.
                member(Some("w1:p1"), AgentKind::Claude, "session-two"),
            ],
        )],
    );

    let screen = screen(&Ok(contents));

    position(&screen, "● codex   -  no pane");
    position(&screen, "● claude  -  no agent");
    assert!(!screen.contains("not in a bucket"), "{screen}");
}

#[test]
fn bucket_of_another_workspace_is_shown_when_its_member_is_in_this_one() {
    // The member's pane was moved to `w1`; the bucket's workspace is closed.
    let contents = Contents::new(
        workspace_id("w1"),
        vec![agent("w1:p3", "claude", "idle", "session-one")],
        vec![pane("w1:p3", "term_1")],
        vec![bucket(
            None,
            vec![member(Some("w1:p3"), AgentKind::Claude, "session-one")],
        )],
    );

    let screen = screen(&Ok(contents));

    position(&screen, "\" main ");
    position(&screen, " 1 agent · no entries · from another workspace \"");
    position(&screen, "● claude  -  idle");
    position(&screen, "w1:p3 \"");
    assert!(!screen.contains("not in a bucket"), "{screen}");
}

#[test]
fn bucket_without_members_says_so() {
    let contents = Contents::new(
        workspace_id("w1"),
        Vec::new(),
        Vec::new(),
        vec![bucket(Some("w1"), Vec::new())],
    );

    let screen = screen(&Ok(contents));

    assert!(
        position(&screen, " no agents · no entries \"") < position(&screen, "\"   no agents yet"),
        "{screen}"
    );
}

#[test]
fn workspace_without_buckets_and_agents_says_so() {
    let contents = Contents::new(
        workspace_id("w1"),
        Vec::new(),
        vec![pane("w1:p1", "term_1")],
        Vec::new(),
    );

    let contents = Ok(contents);
    let mut app = App::new();
    app.set_install_needed(true);

    // The steps of the set-up: the install is the one to do now.
    let first = screen_of(&contents, &mut app, 80, 20);

    let lines = [
        "\" Set up ",
        "\" 1  Install the agent hooks ",
        " i install \"",
        "\"    Claude Code and Codex get 3 hooks each. Nothing is written before you",
        "\" 2  Start an agent in this workspace ",
        "\"    The first agent of a new workspace joins a bucket called main by itself.",
        "\" 3  Add your other agents ",
        " a add \"",
        "\" n new bucket  i install  ? keys  q quit ",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&first, line)).collect();
    assert!(positions.is_sorted(), "{first}");

    // With the hooks installed, the install is done.
    app.set_install_needed(false);
    let second = screen_of(&contents, &mut app, 80, 20);

    position(&second, "\" 1  Install the agent hooks ");
    position(&second, " done \"");
    assert!(!second.contains("i install \""), "{second}");
}

#[test]
fn workspace_with_an_archived_bucket_has_no_steps_of_the_set_up() {
    // No agent joins a bucket by itself while an archived one waits.
    let archived = ArchivedBucket::new(
        BucketId::from_row_id(9),
        "main",
        2,
        Timestamp::from_unix_millis(0),
    );
    let contents = Contents {
        archived: vec![archived],
        ..Contents::new(workspace_id("w1"), Vec::new(), Vec::new(), Vec::new())
    };

    let screen = screen(&Ok(contents));

    position(&screen, "No buckets and no agents in this workspace.");
    position(&screen, " o re-attach \"");
    assert!(!screen.contains("Set up"), "{screen}");
}

#[test]
fn error_is_shown() {
    let screen = screen(&Err(
        "cannot connect to the Herdr socket /x: gone".to_owned()
    ));

    // What happened, and what to try.
    let lines = [
        "\" Cannot read the buckets ",
        "\" cannot connect to the Herdr socket /x: gone ",
        "\" Try ",
        "\" 1  Wait. The pane reads again every second. ",
        "\" 2  Close this pane and open it again. ",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&screen, line)).collect();
    assert!(positions.is_sorted(), "{screen}");
    position(&screen, "\u{2500} my project \u{2500}");
    position(&screen, "\u{2500} no data \"");
}

#[test]
fn contents_are_read_from_herdr_and_the_database() {
    let mut db = TempDatabase::new().unwrap();
    let (workspace, pane_id) = (workspace_id("w1"), PaneId::new("w1:p1").unwrap());
    let (terminal, session) = (
        TerminalId::new("term_1").unwrap(),
        SessionId::new("session-one").unwrap(),
    );
    db.database_mut()
        .start_session(
            &NewWorkspace::new(&workspace, "/repo", "my project"),
            &Arrival::new(
                NewMember::new(&pane_id, &terminal, Some(&session), AgentKind::Claude),
                Source::Startup,
            ),
            &Snapshot::new(&[LivePane::new(&pane_id, &terminal)], &[&workspace]),
            Timestamp::from_unix_millis(10),
        )
        .unwrap();
    let herdr = MockClient::new()
        .with_workspace(Workspace::new(workspace.clone(), "my project"))
        .with_agent(agent("w1:p1", "claude", "working", "session-one"))
        .with_pane(pane("w1:p1", "term_1"));

    let contents = Contents::read(&herdr, db.database(), &workspace, None);

    assert_eq!(
        herdr.calls(),
        [
            Call::AgentList,
            Call::PaneList(Some(workspace.clone())),
            Call::WorkspaceGet(workspace.clone())
        ]
    );
    let screen = screen(&contents);
    assert!(
        position(&screen, "\" main ") < position(&screen, "● claude  -  working"),
        "{screen}"
    );
}

#[test]
fn workspace_name_is_the_name_that_herdr_reports_or_else_the_id() {
    let db = TempDatabase::new().unwrap();
    let workspace = workspace_id("w1");
    let name = |label: &str| {
        let herdr = MockClient::new().with_workspace(Workspace::new(workspace.clone(), label));
        Contents::read(&herdr, db.database(), &workspace, None)
            .unwrap()
            .name
    };

    assert_eq!(name("my project"), "my project");
    assert_eq!(name(""), "w1");
}

/// Returns a bucket with ten members, which takes eleven lines.
fn long_list() -> Result<Contents, String> {
    let panes = [
        "w1:p1", "w1:p2", "w1:p3", "w1:p4", "w1:p5", "w1:p6", "w1:p7", "w1:p8", "w1:p9", "w1:p10",
    ];
    let members = panes
        .iter()
        .map(|pane| member(Some(pane), AgentKind::Claude, "session"))
        .collect();
    Ok(Contents::new(
        workspace_id("w1"),
        Vec::new(),
        panes.iter().map(|id| pane(id, "term_1")).collect(),
        vec![bucket(Some("w1"), members)],
    ))
}

// A screen of 8 lines has 4 lines for the first screen, and one of 12 has 8.

#[test]
fn long_list_starts_at_its_top_and_names_the_scroll_keys() {
    let (screen, used) = screen_at(&long_list(), 8, &[]);

    assert_eq!(used, 0);
    position(&screen, " 10 agents · no entries \"");
    position(&screen, "w1:p3 ");
    assert!(!screen.contains("w1:p4 "), "{screen}");
    position(&screen, " enter open  t turns  n new  ? keys  q quit ");
    position(&screen, "PgUp/PgDn  1-4 of 11");
}

#[test]
fn scroll_past_the_end_stops_at_the_last_line() {
    let (screen, used) = screen_at(&long_list(), 8, &[KeyCode::PageDown; 3]);

    // Eleven lines, four of them shown: the last position is 7.
    assert_eq!(used, 7);
    position(&screen, "w1:p7 ");
    position(&screen, "w1:p10");
    assert!(!screen.contains("w1:p6 "), "{screen}");
    assert!(!screen.contains("10 agents"), "{screen}");
    position(&screen, "8-11 of 11");
}

#[test]
fn list_that_fits_does_not_scroll() {
    let (screen, used) = screen_at(&long_list(), 20, &[KeyCode::PageDown]);

    assert_eq!(used, 0);
    position(&screen, " 10 agents · no entries \"");
    position(&screen, "w1:p10");
    assert!(!screen.contains("PgUp"), "{screen}");
}

#[test]
fn failed_read_keeps_the_scroll_and_names_only_the_key_to_quit() {
    let contents = long_list();
    let mut app = app_after(&contents, &[KeyCode::PageDown]);
    screen_of(&contents, &mut app, 120, 12);
    assert_eq!(app.scroll(), 3);

    let failed = Err("Herdr did not answer in time".to_owned());
    let screen = screen_of(&failed, &mut app, 120, 12);

    position(&screen, "Herdr did not answer in time");
    position(&screen, "\" q quit ");
    assert!(!screen.contains("new bucket"), "{screen}");
    // The list is where it was when the read works again.
    assert_eq!(app.scroll(), 3);
    let again = screen_of(&contents, &mut app, 120, 12);
    position(&again, "4-11 of 11");
}

#[test]
fn box_is_not_drawn_while_the_read_fails() {
    let contents = bucket_with(vec![entry(6, EntryKind::Finding, "tests need a flag")]);
    let mut app = app_after(&contents, &[KeyCode::Char('n')]);
    assert!(app.dialog().is_some());

    let failed = Err("Herdr did not answer in time".to_owned());
    let screen = screen_of(&failed, &mut app, 100, 12);

    assert!(!screen.contains("New bucket"), "{screen}");
    position(&screen, "Herdr did not answer in time");
}

// The entries of a bucket.

/// Returns an open entry for the whole bucket, written 12 minutes before `NOW`.
fn entry(id: i64, kind: EntryKind, title: &str) -> Entry {
    Entry::new(
        EntryId::from_row_id(id),
        kind,
        title,
        "the statement",
        vec!["*".to_owned()],
        Timestamp::from_unix_millis(88 * 60_000),
    )
}

/// Returns the contents of a workspace whose only bucket has `entries`.
fn bucket_with(entries: Vec<Entry>) -> Result<Contents, String> {
    let contents = Contents::new(
        workspace_id("w1"),
        Vec::new(),
        Vec::new(),
        vec![bucket(Some("w1"), Vec::new())],
    );
    Ok(contents.with_entries(BucketId::from_row_id(1), entries))
}

/// Presses `keys` in a pane that shows `contents`, and returns its state.
fn app_after(contents: &Result<Contents, String>, keys: &[KeyCode]) -> App {
    let mut app = App::new();
    let herdr = MockClient::new();
    let mut db = TempDatabase::new().unwrap();
    for key in keys {
        app.handle(
            &Event::Key(KeyEvent::new(*key, KeyModifiers::NONE)),
            contents.as_ref().ok(),
            &herdr,
            db.database_mut(),
            NOW,
        );
    }
    app
}

/// Draws `contents` as the program does and returns the text of the screen.
fn screen_of(
    contents: &Result<Contents, String>,
    app: &mut App,
    width: u16,
    height: u16,
) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| draw(frame, "my project", contents, app, NOW))
        .unwrap();
    terminal.backend().to_string()
}

#[test]
fn line_of_a_bucket_has_the_number_of_its_open_entries() {
    let finding = || entry(1, EntryKind::Finding, "tests need a flag");

    position(
        &screen(&bucket_with(vec![])),
        " no agents \u{b7} no entries \"",
    );
    position(
        &screen(&bucket_with(vec![finding()])),
        " no agents \u{b7} 1 entry \"",
    );
    position(
        &screen(&bucket_with(vec![finding(), finding()])),
        " no agents \u{b7} 2 entries \"",
    );
}

#[test]
fn entries_of_a_bucket_are_listed_on_their_own_screen() {
    let decision = Entry::new(
        EntryId::from_row_id(3),
        EntryKind::Decision,
        "parse() returns Result",
        "the statement",
        vec!["src/parser/*".to_owned(), "docs/grammar.md".to_owned()],
        NOW,
    );
    let contents = bucket_with(vec![
        decision,
        entry(6, EntryKind::Finding, "tests need a flag"),
    ]);
    let mut app = app_after(&contents, &[KeyCode::Enter]);

    let screen = screen_of(&contents, &mut app, 100, 12);

    position(&screen, "\u{2500} my project \u{203a} main \u{2500}");
    // The tab of the entries has their number; the turns are not read yet.
    let tabs = position(&screen, "\" Entries 2   Turns ");
    // An entry has two lines: its kind, its title and its age, and under
    // them its ID, its scope and who wrote it.
    let lines = [
        "\" decision  parse() returns Result",
        " now \"",
        "\"           #3 \u{b7} src/parser/*, docs/grammar.md \u{b7} you",
        "\" finding   tests need a flag",
        " 12m \"",
        "\"           #6 \u{b7} whole bucket \u{b7} you",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&screen, line)).collect();
    assert!(tabs < positions[0] && positions.is_sorted(), "{screen}");
    position(
        &screen,
        " enter read  n new doc  r replace  tab turns  esc back  ? keys ",
    );
    assert!(!screen.contains("no agents"), "{screen}");
}

#[test]
fn bucket_without_entries_says_so_on_its_screen() {
    let contents = bucket_with(vec![]);
    let mut app = app_after(&contents, &[KeyCode::Enter]);

    let screen = screen_of(&contents, &mut app, 100, 12);

    position(&screen, "\u{2500} my project \u{203a} main \u{2500}");
    position(&screen, " Entries 0 ");
    position(&screen, " This bucket has no entries.");
}

#[test]
fn long_list_of_entries_keeps_the_cursor_in_view() {
    let entries = (1..=12)
        .map(|id| entry(id, EntryKind::Finding, &format!("note {id:02}")))
        .collect();
    let contents = bucket_with(entries);
    // Enter opens the screen; six times Down puts the cursor on entry 7.
    let mut keys = vec![KeyCode::Enter];
    keys.extend([KeyCode::Down; 6]);
    let mut app = app_after(&contents, &keys);

    // A screen of 10 lines has 4 lines for the entries, which is two entries.
    let screen = screen_of(&contents, &mut app, 100, 10);

    position(&screen, "note 07");
    position(&screen, "note 06");
    assert!(!screen.contains("note 05"), "{screen}");
    assert!(!screen.contains("note 08"), "{screen}");
    position(&screen, "6-7 of 12");
}

#[test]
fn entry_is_shown_in_full_in_a_box() {
    let decision = Entry {
        reason: Some("callers need the error position".to_owned()),
        author: Some(member(Some("w1:p1"), AgentKind::Claude, "session")),
        ..Entry::new(
            EntryId::from_row_id(3),
            EntryKind::Decision,
            "parse() returns Result",
            "fn parse(s: &str) -> Result<Ast, ParseError>\nIt never panics.",
            vec!["src/parser/*".to_owned(), "docs/grammar.md".to_owned()],
            Timestamp::from_unix_millis(88 * 60_000),
        )
    };
    let contents = bucket_with(vec![decision]);
    let mut app = app_after(&contents, &[KeyCode::Enter, KeyCode::Enter]);

    let screen = screen_of(&contents, &mut app, 100, 18);

    let lines = [
        "\u{2500} decision #3 \u{2500}",
        "\u{2502}  parse() returns Result ",
        "\u{2502}  fn parse(s: &str) -> Result<Ast, ParseError>",
        "\u{2502}  It never panics.",
        "\u{2502}  Reason    callers need the error position",
        "\u{2502}  Scope     src/parser/*, docs/grammar.md",
        "\u{2502}  By        claude w1:p1 \u{b7} 12 min ago",
        "\u{2502}  Read by   no agent yet",
        "\u{2502}  esc close",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&screen, line)).collect();
    assert!(positions.is_sorted(), "{screen}");
    // The text fits, so the box names no keys for scrolling.
    assert!(!screen.contains("scroll"), "{screen}");
}

#[test]
fn doc_entry_is_shown_with_the_path_of_its_document() {
    let doc = Entry {
        doc_path: Some("/repo/docs/plan.md".to_owned()),
        ..entry(2, EntryKind::Doc, "migration plan")
    };
    let contents = bucket_with(vec![doc]);
    let mut app = app_after(&contents, &[KeyCode::Enter, KeyCode::Enter]);

    let screen = screen_of(&contents, &mut app, 100, 16);

    position(&screen, "\u{2500} doc #2 \u{2500}");
    position(&screen, "Document  /repo/docs/plan.md");
}

#[test]
fn box_names_who_wrote_the_entry_and_how_long_ago() {
    let minutes = |minutes: i64| Timestamp::from_unix_millis(minutes * 60_000);
    let written = |at, author: Option<Member>| Entry {
        author,
        ..Entry::new(
            EntryId::from_row_id(1),
            EntryKind::Finding,
            "t",
            "s",
            vec!["*".to_owned()],
            at,
        )
    };
    // The tests draw at minute 100.
    let cases = [
        (written(minutes(100), None), "By        you \u{b7} just now"),
        (
            written(minutes(41), Some(member(None, AgentKind::Codex, "s"))),
            "By        codex no pane \u{b7} 59 min ago",
        ),
        (
            written(
                minutes(-80),
                Some(member(Some("w1:p2"), AgentKind::Codex, "s")),
            ),
            "By        codex w1:p2 \u{b7} 3 h ago",
        ),
        (
            written(minutes(100 - 2 * 1440), None),
            "By        you \u{b7} 2 d ago",
        ),
        // A clock that went back does not give a negative age.
        (written(minutes(105), None), "By        you \u{b7} just now"),
    ];

    for (entry, line) in cases {
        let contents = bucket_with(vec![entry]);
        let mut app = app_after(&contents, &[KeyCode::Enter, KeyCode::Enter]);

        position(&screen_of(&contents, &mut app, 100, 16), line);
    }
}

#[test]
fn long_text_is_wrapped_at_spaces_and_scrolls_in_the_box() {
    let statement = format!(
        "one two three four five six seven eight nine ten eleven twelve thirteen fourteen \
         fifteen sixteen seventeen eighteen nineteen twenty\n{} tail",
        "x".repeat(40)
    );
    let long = Entry::new(
        EntryId::from_row_id(1),
        EntryKind::Finding,
        "t",
        statement,
        vec!["*".to_owned()],
        NOW,
    );
    let contents = bucket_with(vec![long]);

    // 44 columns give the box lines of 36 characters, and 12 lines give it
    // 4 lines for the text, which has 12: the title, an empty line, 6 lines
    // of the statement, an empty line, the scope, the author and who the
    // entry reached.
    let draw_after = |keys: &[KeyCode]| {
        let keys = [&[KeyCode::Enter, KeyCode::Enter], keys].concat();
        let mut app = app_after(&contents, &keys);
        let screen = screen_of(&contents, &mut app, 44, 12);
        (screen, app)
    };
    let (top, _) = draw_after(&[]);

    position(&top, "\u{2502}  t ");
    position(&top, "\u{2502}  one two three four five six seven ");
    assert!(!top.contains("thirteen"), "{top}");
    position(&top, "\u{2191}\u{2193} scroll   esc close");
    position(&top, "1-4 of 12");

    let (second, _) = draw_after(&[KeyCode::Down]);

    position(&second, "\u{2502}  thirteen fourteen fifteen sixteen ");
    assert!(!second.contains("seventeen"), "{second}");
    position(&second, "2-5 of 12");

    let (middle, _) = draw_after(&[KeyCode::Down; 5]);

    let lines = [
        "\u{2502}  seventeen eighteen nineteen twenty ",
        // A word that is longer than a line is cut.
        "\u{2502}  xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx  \u{2502}",
        "\u{2502}  xxxx tail ",
        "6-9 of 12",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&middle, line)).collect();
    assert!(positions.is_sorted(), "{middle}");

    // Page Down goes past the end, and drawing brings it back.
    let (end, app) = draw_after(&[KeyCode::PageDown]);

    let lines = [
        "\u{2502}  Scope     whole bucket ",
        "\u{2502}  By        you \u{b7} just now ",
        "\u{2502}  Read by   no agent yet ",
        "9-12 of 12",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&end, line)).collect();
    assert!(positions.is_sorted(), "{end}");
    assert!(
        matches!(app.dialog(), Some(Dialog::Entry { scroll: 8, .. })),
        "{:?}",
        app.dialog()
    );
}

#[test]
fn screen_of_a_bucket_that_the_pane_does_not_show_is_the_first_screen() {
    let contents = bucket_with(vec![entry(1, EntryKind::Finding, "note")]);
    let mut app = app_after(&contents, &[KeyCode::Enter]);
    // The pane was moved to a workspace without that bucket.
    let elsewhere = Ok(Contents::new(
        workspace_id("w1"),
        vec![agent("w1:p1", "claude", "idle", "session-one")],
        vec![pane("w1:p1", "term_1")],
        Vec::new(),
    ));

    let screen = screen_of(&elsewhere, &mut app, 100, 12);

    position(&screen, "not in a bucket");
    assert!(!screen.contains('\u{203a}'), "{screen}");
}

// The turns of a bucket.

/// Returns a turn of the Claude Code member in `w1:p1` that ended
/// `minutes_ago` minutes before `NOW`.
fn turn(message: &str, minutes_ago: i64, entries: Vec<Entry>) -> Turn {
    Turn::new(
        TurnId::from_row_id(1),
        member(Some("w1:p1"), AgentKind::Claude, "session"),
        Some(message.to_owned()),
        Timestamp::from_unix_millis((100 - minutes_ago) * 60_000),
        entries,
    )
}

/// Returns the contents of a workspace whose only bucket has `turns`.
fn bucket_with_turns(turns: Vec<Turn>) -> Result<Contents, String> {
    let contents = Contents::new(
        workspace_id("w1"),
        Vec::new(),
        Vec::new(),
        vec![bucket(Some("w1"), Vec::new())],
    );
    Ok(Contents {
        turns: Some((BucketId::from_row_id(1), turns)),
        ..contents
    })
}

#[test]
fn bucket_names_the_key_for_its_turns() {
    let screen = screen(&bucket_with_turns(vec![]));

    position(&screen, " enter open  t turns ");
}

#[test]
fn turns_of_a_bucket_are_listed_on_their_own_screen() {
    let other = Turn::new(
        TurnId::from_row_id(2),
        member(Some("w1:p12"), AgentKind::Codex, "session-2"),
        Some(String::new()),
        Timestamp::from_unix_millis(40 * 60_000),
        Vec::new(),
    );
    let contents = bucket_with_turns(vec![
        turn(
            "\nThe finding is recorded.\nNothing else changed.",
            2,
            vec![entry(6, EntryKind::Finding, "tests need a flag")],
        ),
        other,
    ]);
    let mut app = app_after(&contents, &[KeyCode::Char('t')]);

    let screen = screen_of(&contents, &mut app, 100, 12);

    position(&screen, "\u{2500} my project \u{203a} main \u{2500}");
    let tabs = position(&screen, "\" Entries 0   Turns 2 ");
    // A turn has three lines: its agent, what it wrote and its age, and
    // under them the first two lines of its message that have text.
    let lines = [
        "\" claude  w1:p1  1 entry ",
        " 2m \"",
        "\"         The finding is recorded.",
        "\"         Nothing else changed.",
        "\" codex   w1:p12  no entry ",
        " 1h \"",
        "\"         (no message)",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&screen, line)).collect();
    assert!(tabs < positions[0] && positions.is_sorted(), "{screen}");
    position(
        &screen,
        " enter read  d remove message  tab members  esc back  ? keys ",
    );
    assert!(!screen.contains("no agents"), "{screen}");
}

#[test]
fn bucket_without_turns_says_so_on_its_screen() {
    let contents = bucket_with_turns(vec![]);
    let mut app = app_after(&contents, &[KeyCode::Char('t')]);

    let screen = screen_of(&contents, &mut app, 100, 12);

    position(&screen, "\u{2500} my project \u{203a} main \u{2500}");
    position(&screen, " Turns 0 ");
    position(&screen, " This bucket has no turns yet.");
}

#[test]
fn turn_is_shown_in_a_box_with_its_message_and_its_entries() {
    let contents = bucket_with_turns(vec![turn(
        "The finding is recorded.\n\nNothing else changed.\n",
        2,
        vec![
            entry(6, EntryKind::Finding, "tests need a flag"),
            entry(7, EntryKind::Decision, "parse() returns Result"),
        ],
    )]);
    let mut app = app_after(&contents, &[KeyCode::Char('t'), KeyCode::Enter]);

    let screen = screen_of(&contents, &mut app, 100, 16);

    let lines = [
        "\u{2500} Turn \u{b7} claude w1:p1 \u{b7} 2 min ago \u{2500}",
        "\u{2502}  The finding is recorded.",
        "\u{2502}  Nothing else changed.",
        "\u{2502}  Wrote in this turn ",
        "\u{2502}  finding   tests need a flag \u{b7} #6 ",
        "\u{2502}  decision  parse() returns Result \u{b7} #7 ",
        "\u{2502}  d remove message   esc close",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&screen, line)).collect();
    assert!(positions.is_sorted(), "{screen}");
}

#[test]
fn turn_without_a_message_and_without_entries_says_so_in_its_box() {
    let contents = bucket_with_turns(vec![turn("", 2, Vec::new())]);
    let mut app = app_after(&contents, &[KeyCode::Char('t'), KeyCode::Enter]);

    let screen = screen_of(&contents, &mut app, 100, 16);

    let message = position(&screen, "(no message)");
    let entries = position(&screen, "No entry was written in this turn.");
    assert!(message < entries, "{screen}");
}

// The members of a bucket.

#[test]
fn members_of_a_bucket_are_listed_on_their_own_screen() {
    // The pane of the second member is closed.
    let first = member(Some("w1:p1"), AgentKind::Claude, "session-one");
    let second = member(None, AgentKind::Codex, "session-two");
    let written = Entry {
        author: Some(first.clone()),
        ..entry(1, EntryKind::Finding, "tests need a flag")
    };
    let by_the_user = entry(2, EntryKind::Open, "who owns the retry policy?");
    let contents = Contents::new(
        workspace_id("w1"),
        vec![titled(
            agent("w1:p1", "claude", "working", "session-one"),
            "parser",
        )],
        vec![pane("w1:p1", "term_1")],
        vec![bucket(Some("w1"), vec![first, second])],
    )
    .with_entries(BucketId::from_row_id(1), vec![written, by_the_user]);
    let contents = Ok(contents);
    let mut app = app_after(&contents, &[KeyCode::Enter, KeyCode::Tab, KeyCode::Tab]);

    let screen = screen_of(&contents, &mut app, 100, 12);

    position(&screen, "\u{2500} my project \u{203a} main \u{2500}");
    let tabs = position(&screen, "\" Entries 2   Turns   Members 2 ");
    // A member has two lines: the agent as on the first screen, and under
    // it the open entries that it wrote and when it joined.
    let lines = [
        "\"   \u{25cf} claude  parser  working",
        " w1:p1 \"",
        "\"     wrote 1 entry \u{b7} joined 40 min ago",
        "\"   \u{25cf} codex   -       no pane",
        "\"     wrote no entries \u{b7} joined 40 min ago",
    ];
    let positions: Vec<usize> = lines.iter().map(|line| position(&screen, line)).collect();
    assert!(tabs < positions[0] && positions.is_sorted(), "{screen}");
    position(
        &screen,
        " \u{2191}\u{2193} move  a add agent  tab entries  esc back  ? keys ",
    );
}

#[test]
fn bucket_without_members_says_so_on_its_screen() {
    let contents = bucket_with(vec![]);
    let mut app = app_after(&contents, &[KeyCode::Enter, KeyCode::Tab, KeyCode::Tab]);

    let screen = screen_of(&contents, &mut app, 100, 12);

    position(&screen, " Members 0 ");
    position(&screen, " This bucket has no agents.");
}

// Another workspace in the same folder.

/// Returns the contents of a workspace with one bucket, and with `others`
/// open in its folder.
fn with_same_folder(others: &[(&str, &str)]) -> Result<Contents, String> {
    let others = others
        .iter()
        .map(|(id, label)| OpenWorkspace::new(workspace_id(id), *label))
        .collect();
    let contents = Contents::new(
        workspace_id("w1"),
        Vec::new(),
        Vec::new(),
        vec![bucket(Some("w1"), Vec::new())],
    );
    Ok(Contents {
        same_folder: others,
        ..contents
    })
}

#[test]
fn workspace_in_the_same_folder_is_named_above_the_buckets() {
    let alone = screen(&with_same_folder(&[]));
    let one = screen(&with_same_folder(&[("w2", "frontend work")]));

    assert!(!alone.contains("same folder"), "{alone}");
    let note = position(
        &one,
        " i  Workspace frontend work (w2) is open in the same folder. Its buckets are separate.",
    );
    assert!(note < position(&one, "\" main "), "{one}");
}

#[test]
fn several_workspaces_in_the_same_folder_are_named_in_one_line() {
    // The last one has no name in Herdr.
    let others = [("w2", "frontend work"), ("w3", "docs"), ("w4", "")];

    let screen = screen(&with_same_folder(&others));

    position(
        &screen,
        " i  Workspaces frontend work (w2), docs (w3) and w4 are open in the same folder. Their buckets",
    );
}

#[test]
fn notes_of_the_first_screen_are_not_on_the_list_of_one_bucket() {
    let contents = with_same_folder(&[("w2", "frontend work")]);
    let mut app = App::new();
    app.set_install_needed(true);

    let first = screen_of(&contents, &mut app, 120, 12);
    let mut app = app_after(&contents, &[KeyCode::Enter]);
    app.set_install_needed(true);
    let entries = screen_of(&contents, &mut app, 120, 12);

    // Both notes have a line of their own.
    assert!(
        position(&first, "The hooks of the agents are not installed")
            < position(&first, "is open in the same folder"),
        "{first}"
    );
    assert!(!entries.contains("are not installed"), "{entries}");
    assert!(!entries.contains("same folder"), "{entries}");
}

#[test]
fn workspaces_in_the_same_folder_are_read_from_the_database() {
    // Both workspaces of the fixture are in `/repo`.
    let db = two_buckets().unwrap();
    let herdr = MockClient::new().with_workspace(Workspace::new(workspace_id("w1"), "my project"));

    let contents = Contents::read(&herdr, db.database(), &workspace_id("w1"), None).unwrap();

    assert_eq!(
        contents.same_folder,
        [OpenWorkspace::new(workspace_id("w2"), "my project")]
    );
}

// Archived buckets of the folder.

/// Returns the contents of a workspace with one bucket, and with the
/// archived buckets `archived`: the name, the number of entries, and the
/// minutes since the workspace was closed.
fn with_archived(archived: &[(&str, usize, i64)]) -> Result<Contents, String> {
    let archived = (10..)
        .zip(archived)
        .map(|(id, (name, entries, minutes))| {
            let closed_at = Timestamp::from_unix_millis(NOW.as_unix_millis() - minutes * 60_000);
            ArchivedBucket::new(BucketId::from_row_id(id), *name, *entries, closed_at)
        })
        .collect();
    let contents = Contents::new(
        workspace_id("w1"),
        Vec::new(),
        Vec::new(),
        vec![bucket(Some("w1"), Vec::new())],
    );
    Ok(Contents {
        archived,
        ..contents
    })
}

#[test]
fn archived_bucket_of_the_folder_is_offered_above_the_buckets() {
    let none = screen(&with_archived(&[]));
    let one = screen(&with_archived(&[("backend", 3, 40)]));
    let two = screen(&with_archived(&[("backend", 3, 40), ("frontend", 1, 70)]));

    assert!(!none.contains("archived"), "{none}");
    let note = position(
        &one,
        " !  The archived bucket backend of this folder can be re-attached.",
    );
    assert!(note < position(&one, "\" main "), "{one}");
    // The key for it is at the end of the line.
    position(&one, " o re-attach \"");
    position(
        &two,
        " !  2 archived buckets of this folder can be re-attached.",
    );
}

#[test]
fn box_lists_the_archived_buckets_with_their_entries_and_the_age_of_the_close() {
    let contents = with_archived(&[("backend", 3, 40), ("frontend", 1, 70)]);

    let (screen, _) = screen_at(&contents, 14, &[KeyCode::Char('o'), KeyCode::Down]);

    position(&screen, "\u{2500} Archived buckets of this folder \u{2500}");
    position(
        &screen,
        "\u{2502}  backend   3 entries \u{b7} closed 40 min ago ",
    );
    position(
        &screen,
        "\u{2502}  frontend  1 entry \u{b7} closed 1 h ago ",
    );
    position(&screen, "enter re-attach   d dismiss   esc cancel");
}

#[test]
fn archived_buckets_are_read_for_the_folder_of_the_workspace() {
    // The workspace `w2` was in `/repo`. It is closed, and its bucket has a
    // finding.
    let mut db = TempDatabase::new().unwrap();
    add_member(db.database_mut(), "w2", "old", "w2:p1", "old-session").unwrap();
    write_finding(db.database_mut(), "old-session", "*", None).unwrap();
    let open = workspace_id("w1");
    db.database_mut()
        .reconcile(
            &Snapshot::new(&[], &[&open]),
            Timestamp::from_unix_millis(5),
        )
        .unwrap();
    let names = |herdr: MockClient| -> Vec<String> {
        let contents = Contents::read(&herdr, db.database(), &open, None).unwrap();
        let archived = contents.archived.iter();
        archived.map(|bucket| bucket.name.to_owned()).collect()
    };
    let workspace = || Workspace::new(open.clone(), "my project");
    let herdr = |workspace: Workspace, cwd: &str| {
        MockClient::new()
            .with_workspace(workspace)
            .with_pane(in_folder(pane("w1:p1", "term_1"), cwd))
    };

    // Without a worktree, the folder is the working directory of a pane.
    assert_eq!(names(herdr(workspace(), "/repo")), ["old"]);
    assert!(names(herdr(workspace(), "/other")).is_empty());
    let worktree = with_worktree(workspace(), "/repo");
    assert_eq!(names(herdr(worktree, "/other")), ["old"]);
    // The pane of the UI is in the folder of the plugin, so it does not
    // count.
    let ui_pane = Pane {
        terminal_title: Some(TERMINAL_TITLE.to_owned()),
        ..in_folder(pane("w1:p1", "term_1"), "/repo")
    };
    let ui_first = MockClient::new()
        .with_workspace(workspace())
        .with_pane(ui_pane)
        .with_pane(in_folder(pane("w1:p2", "term_1"), "/other"));
    assert!(names(ui_first).is_empty());
    // A workspace without a folder has no archived bucket.
    let no_folder = MockClient::new().with_workspace(workspace());
    assert!(names(no_folder).is_empty());
}

// The form for a `doc` entry.

#[test]
fn form_for_a_doc_entry_shows_its_fields_and_marks_the_one_that_takes_the_keys() {
    let contents = bucket_with(Vec::new());
    let keys = [
        KeyCode::Enter,
        KeyCode::Char('n'),
        KeyCode::Char('a'),
        KeyCode::Tab,
        KeyCode::Char('b'),
    ];

    let (screen, _) = screen_at(&contents, 14, &keys);

    position(&screen, "\u{2500} New doc entry in main \u{2500}");
    position(&screen, "\u{2502}    Document   a ");
    position(&screen, "\u{2502}  > Title      b ");
    // An empty field says what it is for.
    position(&screen, "\u{2502}    Statement  what the document says ");
    position(&screen, "\u{2502}    Scope      * ");
    position(&screen, "tab next field   enter store   esc cancel");
}

#[test]
fn value_that_is_longer_than_its_field_shows_its_end() {
    let contents = bucket_with(Vec::new());
    let mut keys = vec![KeyCode::Enter, KeyCode::Char('n')];
    keys.extend("0123456789".repeat(6).chars().map(KeyCode::Char));

    let (screen, _) = screen_at(&contents, 14, &keys);

    // 44 columns: the mark of the cut and the last 43 characters.
    let end = format!("\u{2026}789{}", "0123456789".repeat(4));
    position(&screen, &format!("> Document   {end} "));
}

#[test]
fn folder_of_the_workspace_is_that_of_its_worktree_or_else_of_a_pane() {
    let db = TempDatabase::new().unwrap();
    let open = workspace_id("w1");
    let folder = |herdr: MockClient| {
        let contents = Contents::read(&herdr, db.database(), &open, None).unwrap();
        contents.folder.as_deref().map(Path::to_path_buf)
    };
    let workspace = || Workspace::new(open.clone(), "my project");
    let with_pane = |workspace: Workspace| {
        MockClient::new()
            .with_workspace(workspace)
            .with_pane(in_folder(pane("w1:p1", "term_1"), "/repo/sub"))
    };

    assert_eq!(
        folder(with_pane(workspace())),
        Some(PathBuf::from("/repo/sub"))
    );
    assert_eq!(
        folder(with_pane(with_worktree(workspace(), "/repo"))),
        Some(PathBuf::from("/repo"))
    );
    assert_eq!(folder(MockClient::new().with_workspace(workspace())), None);
}

// Messages that were removed, and the box that asks before something that
// cannot be undone.

/// Returns a turn of one hour ago whose message was removed.
fn turn_without_message(entries: Vec<Entry>) -> Turn {
    Turn::new(
        TurnId::from_row_id(3),
        member(Some("w1:p1"), AgentKind::Claude, "session"),
        None,
        Timestamp::from_unix_millis(40 * 60_000),
        entries,
    )
}

#[test]
fn turn_whose_message_was_removed_says_so_in_the_list_and_in_its_box() {
    let entries = vec![entry(6, EntryKind::Finding, "tests need a flag")];
    let contents = bucket_with_turns(vec![turn_without_message(entries)]);

    let (list, _) = screen_at(&contents, 12, &[KeyCode::Char('t')]);
    let (in_box, _) = screen_at(&contents, 16, &[KeyCode::Char('t'), KeyCode::Enter]);

    position(&list, "\" claude  w1:p1  1 entry ");
    position(&list, "\"         (message removed)");
    let message = position(&in_box, "\u{2502}  (message removed)");
    assert!(
        message < position(&in_box, "Wrote in this turn"),
        "{in_box}"
    );
    // A message that is gone cannot be removed.
    position(&in_box, "\u{2502}  esc close ");
}

#[test]
fn d_on_a_turn_asks_before_its_message_is_removed() {
    let contents = bucket_with_turns(vec![turn("The key is sk-123.", 2, Vec::new())]);

    let (screen, _) = screen_at(&contents, 14, &[KeyCode::Char('t'), KeyCode::Char('d')]);

    position(
        &screen,
        "\u{2500} Remove the final message of this turn? \u{2500}",
    );
    position(&screen, "The turn and its entries stay.");
    position(&screen, "This cannot be undone.");
    position(&screen, "y remove   esc cancel");
}

#[test]
fn d_in_the_box_of_the_archived_buckets_asks_before_one_is_dismissed() {
    let contents = with_archived(&[("backend", 3, 40), ("frontend", 1, 70)]);

    let (list, _) = screen_at(&contents, 14, &[KeyCode::Char('o')]);
    let keys = [KeyCode::Char('o'), KeyCode::Down, KeyCode::Char('d')];
    let (question, _) = screen_at(&contents, 14, &keys);

    position(&list, "enter re-attach   d dismiss   esc cancel");
    position(
        &question,
        "\u{2500} Dismiss the archived bucket frontend? \u{2500}",
    );
    position(&question, "It is not offered again.");
    position(&question, "This cannot be undone.");
    position(&question, "y dismiss   esc cancel");
}

// The name of the session of an agent.

/// Returns the contents of a workspace whose bucket has a member in `w1:p1`
/// and a member without a pane. The agent in `w1:p1` has the title `name`,
/// and an agent in no bucket has the title `codex`.
fn with_names(name: &str) -> Result<Contents, String> {
    Ok(Contents::new(
        workspace_id("w1"),
        vec![
            titled(agent("w1:p1", "claude", "working", "session-one"), name),
            titled(agent("w1:p2", "codex", "idle", "session-two"), "codex"),
        ],
        vec![pane("w1:p1", "term_1"), pane("w1:p2", "term_1")],
        vec![bucket(
            Some("w1"),
            vec![
                member(Some("w1:p1"), AgentKind::Claude, "session-one"),
                member(None, AgentKind::Claude, "session-three"),
            ],
        )],
    ))
}

#[test]
fn name_of_the_session_of_an_agent_has_a_column_as_wide_as_the_longest_name() {
    let screen = screen(&with_names("parser-rewrite"));

    position(&screen, "\"   ● claude  parser-rewrite  working");
    position(&screen, "\"   ● claude  -               no pane");
    position(&screen, "\"   ● codex   codex           idle");
}

#[test]
fn name_that_is_longer_than_its_column_is_cut_off_at_its_end() {
    let long = "a-name-that-is-longer-than-the-column-for-names";

    let screen = screen(&with_names(long));

    // 32 columns: 31 characters and the mark of the cut.
    let start: String = long.chars().take(31).collect();
    position(&screen, &format!("\"   ● claude  {start}\u{2026}  working"));
    assert!(!screen.contains(long), "{screen}");
}

// A narrow pane.

#[test]
fn narrow_pane_leaves_out_the_pane_and_then_the_word_of_the_status() {
    let contents = with_names("parser-rewrite");
    let mut app = App::new();

    // A row with the pane needs 50 columns.
    let wide = screen_of(&contents, &mut app, 50, 12);
    position(&wide, "\u{25cf} claude  parser-rewrite  working");
    position(&wide, " w1:p1 \"");
    let narrow = screen_of(&contents, &mut app, 49, 12);
    position(&narrow, "\u{25cf} claude  parser-rewrite  working");
    assert!(!narrow.contains("w1:p1"), "{narrow}");

    // A row with the word of the status needs 40 columns.
    let narrower = screen_of(&contents, &mut app, 39, 12);
    position(&narrower, "\u{25cf} claude  parser-rewrite");
    assert!(!narrower.contains("working"), "{narrower}");
}

#[test]
fn narrow_pane_names_the_keys_that_matter_most() {
    let contents = with_names("parser-rewrite");
    let mut app = App::new();

    let wide = screen_of(&contents, &mut app, 80, 12);
    position(
        &wide,
        "\" \u{2191}\u{2193} move  enter open  t turns  n new  ? keys  q quit ",
    );

    // The keys for a new bucket and for the turns go first.
    let narrow = screen_of(&contents, &mut app, 44, 12);
    position(
        &narrow,
        "\" \u{2191}\u{2193} move  enter open  ? keys  q quit ",
    );
    // Then the arrows, then the key to quit.
    let narrower = screen_of(&contents, &mut app, 34, 12);
    position(&narrower, "\" enter open  ? keys  q quit ");
    let narrowest = screen_of(&contents, &mut app, 24, 12);
    position(&narrowest, "\" enter open  ? keys ");
    assert!(!narrowest.contains("quit"), "{narrowest}");
}

#[test]
fn first_line_cuts_the_workspace_before_the_bucket() {
    let contents = bucket_with(vec![entry(1, EntryKind::Finding, "note")]);
    let mut app = app_after(&contents, &[KeyCode::Enter]);

    let wide = screen_of(&contents, &mut app, 60, 12);
    position(&wide, "\u{2500} my project \u{203a} main \u{2500}");
    position(&wide, "\u{2500} hooks installed \"");

    // Fewer words about the hooks, and the start of the workspace.
    let narrow = screen_of(&contents, &mut app, 36, 12);
    position(
        &narrow,
        "\" Conductor  my pr\u{2026} \u{203a} main  hooks on \"",
    );
    // Then the bucket alone.
    let narrower = screen_of(&contents, &mut app, 28, 12);
    position(&narrower, "\" Conductor  main \u{2500} hooks on \"");
}

#[test]
fn notice_in_a_narrow_pane_is_cut_off_and_keeps_its_key() {
    let contents = with_archived(&[("backend", 3, 40)]);
    let mut app = App::new();

    let screen = screen_of(&contents, &mut app, 44, 12);

    position(
        &screen,
        "\" !  The archived bucket backen\u{2026} o re-attach \"",
    );
}

#[test]
fn long_message_of_a_turn_ends_with_the_sign_that_it_goes_on() {
    let message = "The first line.\nThe second line.\nThe third line.";
    let contents = bucket_with_turns(vec![turn(message, 2, Vec::new())]);

    let (screen, _) = screen_at(&contents, 12, &[KeyCode::Char('t')]);

    position(&screen, "\"         The first line.");
    position(&screen, "\"         The second line. \u{2026}");
    assert!(!screen.contains("The third line."), "{screen}");
}

#[test]
fn box_with_all_keys_has_two_keys_on_a_line_if_there_is_room() {
    let contents = bucket_with(vec![]);
    let mut app = app_after(&contents, &[KeyCode::Char('?')]);

    let wide = screen_of(&contents, &mut app, 100, 24);
    position(&wide, " Keys ");
    // The keys and what they do are in columns.
    position(
        &wide,
        " enter      open the entries           t          open the turns",
    );
    position(
        &wide,
        " o          re-attach a bucket         i          install the agent hooks",
    );
    position(&wide, " PgUp PgDn  scroll");

    let narrow = screen_of(&contents, &mut app, 50, 30);
    position(&narrow, " enter      open the entries");
    assert!(
        position(&narrow, "open the entries") < position(&narrow, "open the turns"),
        "{narrow}"
    );
    assert!(
        !narrow.contains("open the entries           t "),
        "{narrow}"
    );
}
