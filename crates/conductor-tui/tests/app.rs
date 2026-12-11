//! Presses keys in the pane and checks its state, the database and the
//! screen.

use std::fs;
use std::path::Path;

use conductor_core::bucket::Bucket;
use conductor_core::entry::{EntryId, EntryKind, NewEntry, Scope};
use conductor_core::id::{PaneId, SessionId, TerminalId};
use conductor_core::install::{FileChange, KeyState, Part, PartState, Report};
use conductor_core::member::Caller;
use conductor_core::reconcile::Snapshot;
use conductor_core::time::Timestamp;
use conductor_fixtures::db::{TempDatabase, add_member, finding, write_finding};
use conductor_fixtures::herdr::{Call, MockClient, workspace_id};
use conductor_fixtures::temp::TempDir;
use conductor_herdr::{Agent, Pane, Workspace};
use conductor_tui::app::{Action, App, Dialog, DocField, Handled, MessageKind, Screen, Tab};
use conductor_tui::contents::Contents;
use conductor_tui::ui::draw;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;

/// An agent of the workspace `w1`, as Herdr reports it.
#[derive(Clone, Copy)]
struct Running {
    pane: &'static str,
    terminal: &'static str,
    kind: &'static str,
    session: Option<&'static str>,
}

const CLAUDE: Running = Running {
    pane: "w1:p1",
    terminal: "term_1",
    kind: "claude",
    session: Some("session-1"),
};
/// An agent whose session Herdr does not know.
const CODEX: Running = Running {
    pane: "w1:p2",
    terminal: "term_2",
    kind: "codex",
    session: None,
};

/// A pane of the workspace `w1`, with what its keys need.
struct Session {
    app: App,
    herdr: MockClient,
    agents: Vec<Agent>,
    panes: Vec<Pane>,
    db: TempDatabase,
    /// The folder of the workspace, if a test needs one on disk.
    repo: Option<TempDir>,
}

impl Session {
    /// Opens the pane in a workspace whose agents `running` are in `/repo`.
    fn new(running: &[Running]) -> Self {
        let mut herdr =
            MockClient::new().with_workspace(Workspace::new(workspace_id("w1"), "my project"));
        let mut agents = Vec::new();
        let mut panes = Vec::new();
        for running in running {
            let pane_id = PaneId::new(running.pane).unwrap();
            let terminal_id = TerminalId::new(running.terminal).unwrap();
            let pane = Pane {
                cwd: Some("/repo".into()),
                ..Pane::new(pane_id.clone(), terminal_id.clone(), workspace_id("w1"))
            };
            let agent = Agent {
                kind: Some(running.kind.to_owned()),
                session_id: running
                    .session
                    .map(|session| SessionId::new(session).unwrap()),
                ..Agent::new(pane_id, terminal_id, workspace_id("w1"), "idle")
            };
            herdr = herdr.with_pane(pane.clone());
            panes.push(pane);
            agents.push(agent);
        }
        Self {
            app: App::new(),
            herdr,
            agents,
            panes,
            db: TempDatabase::new().unwrap(),
            repo: None,
        }
    }

    /// Returns what the pane shows now.
    fn contents(&self) -> Contents {
        let mut contents = Contents::new(
            workspace_id("w1"),
            self.agents.clone(),
            self.panes.clone(),
            self.buckets(),
        );
        for bucket in self.buckets() {
            let entries = self.db.database().entries(bucket.id).unwrap();
            contents = contents.with_entries(bucket.id, entries);
        }
        // As the program does: only the turns of the bucket that is open.
        contents.turns = self
            .app
            .bucket_with_turns()
            .map(|bucket| (bucket, self.db.database().turns(bucket, 200).unwrap()));
        // The folder of the workspace is that of its panes.
        contents.archived = self.db.database().archived_buckets("/repo").unwrap();
        contents.folder = self.repo.as_ref().map(|repo| repo.path().to_path_buf());
        contents
    }

    /// Opens the pane with `CLAUDE` in no bucket. The closed workspace `w2`
    /// was in the same folder, and its bucket `old` has one finding.
    fn with_archived_bucket() -> Self {
        let mut session = Self::new(&[CLAUDE]);
        let database = session.db.database_mut();
        add_member(database, "w2", "old", "w2:p1", "old-session").unwrap();
        write_finding(database, "old-session", "*", None).unwrap();
        // Herdr has only `w1` now.
        let open = workspace_id("w1");
        database
            .reconcile(
                &Snapshot::new(&[], &[&open]),
                Timestamp::from_unix_millis(5),
            )
            .unwrap();
        session
    }

    /// Returns the cursor and the error in the box that lists the archived
    /// buckets.
    #[track_caller]
    fn reattach_box(&self) -> (usize, Option<&str>) {
        match self.app.dialog() {
            Some(Dialog::Reattach { cursor, error }) => (*cursor, error.as_deref()),
            other => panic!("the box for an archived bucket is not open: {other:?}"),
        }
    }

    /// Ends a turn of `CLAUDE` at time `now` with the final message
    /// `message`.
    fn end_turn(&mut self, message: &str, now: i64) {
        let session = SessionId::new(CLAUDE.session.unwrap()).unwrap();
        let stored = self
            .db
            .database_mut()
            .record_turn(
                &Caller::new(Some(&session), None),
                message,
                Timestamp::from_unix_millis(now),
            )
            .unwrap();
        assert!(stored);
    }

    /// Returns the position of the cursor on the screen with the turns.
    #[track_caller]
    fn turn_cursor(&self) -> usize {
        match self.app.screen() {
            Screen::Bucket {
                tab: Tab::Turns,
                cursor,
                ..
            } => cursor,
            other => panic!("the screen with the turns is not shown: {other:?}"),
        }
    }

    /// Opens the pane with `CLAUDE` in `backend` and one finding per title.
    fn with_entries(titles: &[&str]) -> Self {
        let mut session = Self::new(&[CLAUDE]);
        session.create("backend");
        session.key(KeyCode::Down);
        session.key(KeyCode::Char('a'));
        assert_eq!(session.key(KeyCode::Enter), Handled::Reload);
        session.key(KeyCode::Up);

        let author = SessionId::new(CLAUDE.session.unwrap()).unwrap();
        for title in titles {
            let finding = NewEntry::new(
                EntryKind::Finding,
                title,
                "the statement",
                Scope::whole_bucket(),
                None,
                None,
            )
            .unwrap();
            session
                .db
                .database_mut()
                .write_entry(
                    &Caller::new(Some(&author), None),
                    &finding,
                    None,
                    Timestamp::from_unix_millis(5),
                )
                .unwrap();
        }
        session
    }

    /// Returns the position of the cursor on the screen with the entries.
    #[track_caller]
    fn entry_cursor(&self) -> usize {
        match self.app.screen() {
            Screen::Bucket {
                tab: Tab::Entries,
                cursor,
                ..
            } => cursor,
            other => panic!("the screen with the entries is not shown: {other:?}"),
        }
    }

    /// Sends one event at time 10.
    fn send(&mut self, event: &Event) -> Handled {
        let contents = self.contents();
        self.app.handle(
            event,
            Some(&contents),
            &self.herdr,
            self.db.database_mut(),
            Timestamp::from_unix_millis(10),
        )
    }

    /// Presses a key at time 10 while Herdr or the database cannot be read.
    fn key_while_the_read_fails(&mut self, code: KeyCode) -> Handled {
        self.app.handle(
            &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
            None,
            &self.herdr,
            self.db.database_mut(),
            Timestamp::from_unix_millis(10),
        )
    }

    fn press(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Handled {
        self.send(&Event::Key(KeyEvent::new(code, modifiers)))
    }

    /// Presses a key without Ctrl, Alt or Shift.
    fn key(&mut self, code: KeyCode) -> Handled {
        self.press(code, KeyModifiers::NONE)
    }

    /// Types `text`, one key for each character.
    fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            assert_eq!(self.key(KeyCode::Char(character)), Handled::Redraw);
        }
    }

    /// Creates the bucket `name` with the keys of the pane.
    fn create(&mut self, name: &str) {
        self.key(KeyCode::Char('n'));
        self.type_text(name);
        assert_eq!(self.key(KeyCode::Enter), Handled::Reload);
    }

    /// Returns the name and the error in the box that asks for a name.
    #[track_caller]
    fn name_box(&self) -> (&str, Option<&str>) {
        match self.app.dialog() {
            Some(Dialog::Name { name, error, .. }) => (name, error.as_deref()),
            other => panic!("the box for a name is not open: {other:?}"),
        }
    }

    fn buckets(&self) -> Vec<Bucket> {
        self.db.database().buckets().unwrap()
    }

    fn bucket_names(&self) -> Vec<String> {
        self.buckets()
            .iter()
            .map(|bucket| bucket.name.to_owned())
            .collect()
    }

    /// Draws the pane on a screen of 100 columns and 16 lines.
    fn terminal(&mut self) -> Terminal<TestBackend> {
        let contents = Ok(self.contents());
        let mut terminal = Terminal::new(TestBackend::new(100, 16)).unwrap();
        terminal
            .draw(|frame| {
                draw(
                    frame,
                    "my project",
                    &contents,
                    &mut self.app,
                    Timestamp::from_unix_millis(10),
                );
            })
            .unwrap();
        terminal
    }

    /// Returns the text of the screen of the pane.
    fn screen(&mut self) -> String {
        self.terminal().backend().to_string()
    }

    /// Returns the text on the bar of the cursor, line by line, without the
    /// spaces at its ends.
    fn on_the_bar(&mut self) -> Vec<String> {
        let terminal = self.terminal();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .filter_map(|y| {
                let text: String = (0..buffer.area.width)
                    .filter(|x| buffer[(*x, y)].bg == Color::Indexed(24))
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                (!text.is_empty()).then(|| text.trim().to_owned())
            })
            .collect()
    }

    /// Returns the colour in which `text` is drawn on the screen.
    #[track_caller]
    fn color_of(&mut self, text: &str) -> Color {
        let terminal = self.terminal();
        let buffer = terminal.backend().buffer();
        for y in 0..buffer.area.height {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            if let Some(start) = row.find(text) {
                let column = u16::try_from(row[..start].chars().count()).unwrap();
                return buffer[(column, y)].fg;
            }
        }
        panic!("{text} is not on the screen");
    }
}

#[track_caller]
fn assert_shown(screen: &str, texts: &[&str]) {
    for text in texts {
        assert!(screen.contains(text), "{text} is missing:\n{screen}");
    }
}

const MEMBERS: &str = "SELECT bucket_id, pane_id, terminal_id, session_id, agent, joined_at
                       FROM member ORDER BY id";

// Keys while no box is open.

#[test]
fn q_and_ctrl_c_quit() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.key(KeyCode::Char('q')), Handled::Quit);
    assert_eq!(
        session.press(KeyCode::Char('c'), KeyModifiers::CONTROL),
        Handled::Quit
    );
}

#[test]
fn arrow_keys_move_the_cursor_and_page_keys_scroll() {
    let mut session = Session::new(&[CLAUDE, CODEX]);
    assert_eq!(session.app.cursor(), 0);

    assert_eq!(session.key(KeyCode::Down), Handled::Redraw);
    assert_eq!(session.app.cursor(), 1);
    assert!(session.app.follows_cursor());
    // The cursor stops at the last item and at the first.
    session.key(KeyCode::Down);
    assert_eq!(session.app.cursor(), 1);
    session.key(KeyCode::Up);
    session.key(KeyCode::Up);
    assert_eq!(session.app.cursor(), 0);

    assert_eq!(session.key(KeyCode::PageDown), Handled::Redraw);
    assert_eq!(session.app.scroll(), 10);
    session.key(KeyCode::PageUp);
    assert_eq!(session.app.scroll(), 0);
    assert_eq!(session.app.cursor(), 0);
}

#[test]
fn cursor_is_marked_and_the_last_line_names_the_keys_for_its_item() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    session.key(KeyCode::Char('x'));

    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            " backend ",
            "no agents · no entries",
            "   ● claude  -  idle",
            " enter open  t turns  n new  ? keys  q quit",
        ],
    );
    // The bar of the cursor is on the bucket.
    let bar = session.on_the_bar();
    assert_eq!(bar.len(), 1, "{bar:?}");
    assert!(bar[0].starts_with("backend "), "{bar:?}");

    session.key(KeyCode::Down);
    let screen = session.screen();
    assert_shown(&screen, &[" a add to a bucket  n new  ? keys  q quit"]);
    // Now it is on the agent that is in no bucket.
    let bar = session.on_the_bar();
    assert_eq!(bar.len(), 1, "{bar:?}");
    assert!(bar[0].starts_with("● claude  -  idle"), "{bar:?}");
}

#[test]
fn cursor_that_moves_out_of_view_scrolls_the_first_screen() {
    // Thirteen agents and the line above them are fourteen lines; the
    // screen has twelve for the list, so the last two agents are below it.
    let panes = [
        "w1:p1", "w1:p2", "w1:p3", "w1:p4", "w1:p5", "w1:p6", "w1:p7", "w1:p8", "w1:p9", "w1:p10",
        "w1:p11", "w1:p12", "w1:p13",
    ];
    let running: Vec<Running> = panes
        .iter()
        .map(|pane| Running { pane, ..CLAUDE })
        .collect();
    let mut session = Session::new(&running);
    let screen = session.screen();
    assert_shown(&screen, &["PgUp/PgDn  1-12 of 14"]);
    assert!(session.on_the_bar()[0].ends_with("w1:p1"));
    assert!(!screen.contains("w1:p13"), "{screen}");

    for _ in 0..12 {
        session.key(KeyCode::Down);
    }

    // The list moved by the two lines that bring the cursor into view.
    let screen = session.screen();
    assert_shown(&screen, &["PgUp/PgDn  3-14 of 14"]);
    assert!(session.on_the_bar()[0].ends_with("w1:p13"));
    assert_eq!(session.app.scroll(), 2);

    for _ in 0..12 {
        session.key(KeyCode::Up);
    }
    let screen = session.screen();
    assert_shown(&screen, &["1-12 of 14"]);
    assert!(session.on_the_bar()[0].ends_with("w1:p1"));
}

#[test]
fn other_key_and_other_event_do_nothing() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.key(KeyCode::Char('x')), Handled::Ignored);
    assert_eq!(session.send(&Event::FocusGained), Handled::Ignored);
    assert_eq!(session.herdr.calls(), []);
}

#[test]
fn new_size_of_the_terminal_draws_again() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.send(&Event::Resize(80, 24)), Handled::Redraw);
}

// The box for a new bucket.

#[test]
fn n_opens_the_box_and_typed_characters_fill_the_name() {
    let mut session = Session::new(&[CLAUDE]);
    assert_eq!(session.app.dialog(), None);

    assert_eq!(session.key(KeyCode::Char('n')), Handled::Redraw);
    assert_eq!(
        session.app.dialog(),
        Some(&Dialog::Name {
            rename: None,
            name: String::new(),
            error: None,
            agent: None
        })
    );

    session.type_text("api");
    assert_eq!(session.key(KeyCode::Backspace), Handled::Redraw);
    assert_eq!(session.name_box(), ("ap", None));
    assert_eq!(session.herdr.calls(), []);
    assert_eq!(session.buckets(), []);

    // The box has an empty line above the field, and the keys in its last
    // line.
    let screen = session.screen();
    let empty = format!("\u{2502}{}\u{2502}", " ".repeat(62));
    let parts = [
        "\u{250c}\u{2500} New bucket \u{2500}",
        empty.as_str(),
        "\u{2502}  Name  ap ",
        "\u{2502}  enter create   esc cancel ",
    ];
    let positions: Vec<usize> = parts
        .iter()
        .map(|part| {
            screen
                .find(part)
                .unwrap_or_else(|| panic!("{part} is missing:\n{screen}"))
        })
        .collect();
    assert!(positions.is_sorted(), "{screen}");
    // The border has the colour of a key, and the screen behind is grey.
    assert_eq!(session.color_of("\u{250c}"), Color::Indexed(75));
    assert_eq!(session.color_of("enter create"), Color::Indexed(75));
    assert_eq!(session.color_of("Conductor"), Color::Indexed(240));
}

#[test]
fn enter_creates_the_bucket_in_the_workspace_of_the_pane() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('n'));
    session.type_text("backend");

    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.app.message(), Some("Created the bucket backend."));
    assert_eq!(session.bucket_names(), ["backend"]);
    assert_eq!(
        session.buckets()[0].workspace.as_ref(),
        Some(&workspace_id("w1"))
    );
    // The folder is the working directory of the first pane.
    assert_eq!(
        session
            .db
            .rows("SELECT herdr_id, folder, label, opened_at FROM workspace")
            .unwrap(),
        ["w1|/repo|my project|10"]
    );
    assert_eq!(
        session.herdr.calls(),
        [
            Call::WorkspaceGet(workspace_id("w1")),
            Call::PaneList(Some(workspace_id("w1"))),
            Call::PaneList(None),
            Call::WorkspaceList
        ]
    );

    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            " backend ",
            "no agents · no entries",
            "no agents yet",
            "Created the bucket backend.",
        ],
    );
    assert!(!screen.contains("New bucket"), "{screen}");
}

#[test]
fn folder_of_a_workspace_with_a_git_worktree_is_that_of_the_worktree() {
    let mut session = Session::new(&[]);
    session.herdr = MockClient::new().with_workspace(Workspace {
        worktree_path: Some("/repo/.worktrees/fix-login".into()),
        ..Workspace::new(workspace_id("w1"), "fix-login")
    });

    session.create("backend");

    assert_eq!(
        session.db.rows("SELECT folder FROM workspace").unwrap(),
        ["/repo/.worktrees/fix-login"]
    );
}

#[test]
fn name_that_the_workspace_already_has_keeps_the_box_open_with_the_reason() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");

    session.key(KeyCode::Char('n'));
    session.type_text("backend");
    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(
        session.name_box(),
        (
            "backend",
            Some("Not created: this workspace already has a bucket named backend.")
        )
    );
    assert_eq!(session.bucket_names(), ["backend"]);
    // The reason is longer than the box is wide, so it takes two lines.
    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            "Not created: this workspace already has a bucket named",
            "│  backend. ",
        ],
    );
}

#[test]
fn name_without_text_is_refused_before_herdr_is_asked() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('n'));
    session.type_text("  ");

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(
        session.name_box(),
        ("  ", Some("Not created: the name is empty."))
    );
    assert_eq!(session.herdr.calls(), []);
    assert_eq!(session.buckets(), []);
}

#[test]
fn name_stops_at_its_longest_length() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('n'));

    session.type_text(&"a".repeat(45));

    assert_eq!(session.name_box().0.len(), 40);
}

#[test]
fn herdr_that_does_not_know_the_workspace_is_shown_as_the_reason() {
    let mut session = Session::new(&[]);
    session.herdr = MockClient::new();
    session.key(KeyCode::Char('n'));
    session.type_text("backend");

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    let (_, reason) = session.name_box();
    assert!(
        reason.is_some_and(|reason| reason.contains("workspace_not_found")),
        "{reason:?}"
    );
    assert_eq!(session.buckets(), []);
}

#[test]
fn workspace_without_a_folder_gets_no_bucket() {
    // No Git worktree, and no pane that reports a working directory.
    let mut session = Session::new(&[]);
    session.key(KeyCode::Char('n'));
    session.type_text("backend");

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(
        session.name_box().1,
        Some("Not created: Herdr reports no folder for the workspace.")
    );
    assert_eq!(session.buckets(), []);
}

#[test]
fn esc_closes_the_box_and_creates_nothing() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('n'));
    session.type_text("backend");

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.buckets(), []);
}

#[test]
fn letters_of_commands_are_letters_of_the_name_while_the_box_is_open() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('n'));

    session.type_text("qnard");

    assert_eq!(session.name_box(), ("qnard", None));
    assert_eq!(
        session.press(KeyCode::Char('c'), KeyModifiers::CONTROL),
        Handled::Quit
    );
}

#[test]
fn message_is_shown_until_the_next_key() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    assert!(session.app.message().is_some());
    // The message has a line of its own, above the keys.
    let screen = session.screen();
    let message = format!(" {}", session.app.message().unwrap());
    assert!(
        screen.find(&message).unwrap() < screen.find("? keys  q quit").unwrap(),
        "{screen}"
    );

    // What was done is green.
    assert_eq!(
        session.color_of("Created the bucket backend."),
        Color::Indexed(77)
    );

    // A key that does nothing else still removes the message.
    assert_eq!(session.key(KeyCode::Char('x')), Handled::Redraw);

    assert_eq!(session.app.message(), None);
    assert_shown(&session.screen(), &["? keys  q quit"]);
    // A hint about a key that did nothing has the colour of the text.
    session.key(KeyCode::Down);
    session.key(KeyCode::Enter);
    assert_eq!(session.color_of("Move to a bucket first."), Color::Reset);
}

// Rename.

#[test]
fn r_on_a_bucket_asks_for_its_new_name_and_enter_renames_it() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");

    assert_eq!(session.key(KeyCode::Char('r')), Handled::Redraw);
    assert_eq!(
        session.app.dialog(),
        Some(&Dialog::Name {
            rename: Some(session.buckets()[0].id),
            name: "backend".to_owned(),
            error: None,
            agent: None
        })
    );
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} Rename bucket \u{2500}",
            "Name  backend",
            "enter rename   esc cancel",
        ],
    );

    session.type_text("-api");
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(
        session.app.message(),
        Some("Renamed the bucket to backend-api.")
    );
    assert_eq!(session.bucket_names(), ["backend-api"]);
}

#[test]
fn rename_to_the_name_of_another_bucket_keeps_the_box_open_with_the_reason() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    session.create("frontend");

    // The cursor is on the first bucket.
    session.key(KeyCode::Char('r'));
    for _ in 0.."backend".len() {
        session.key(KeyCode::Backspace);
    }
    session.type_text("frontend");
    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(
        session.name_box().1,
        Some("Not renamed: this workspace already has a bucket named frontend.")
    );
    assert_eq!(session.bucket_names(), ["backend", "frontend"]);
}

#[test]
fn r_and_d_on_an_agent_say_to_move_to_a_bucket() {
    let mut session = Session::new(&[CLAUDE]);

    for key in ['r', 'd'] {
        assert_eq!(session.key(KeyCode::Char(key)), Handled::Redraw);
        assert_eq!(session.app.message(), Some("Move to a bucket first."));
        assert_eq!(session.app.dialog(), None);
    }
}

// Delete.

#[test]
fn d_asks_and_y_deletes_a_bucket_without_members() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");

    assert_eq!(session.key(KeyCode::Char('d')), Handled::Redraw);
    assert_eq!(
        session.app.dialog(),
        Some(&Dialog::Confirm {
            action: Action::DeleteBucket {
                bucket: session.buckets()[0].id,
                name: "backend".to_owned()
            }
        })
    );
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} Delete the bucket backend? \u{2500}",
            "This cannot be undone.",
            "y delete   esc cancel",
        ],
    );
    // The border and the question are red.
    assert_eq!(session.color_of("\u{250c}"), Color::Indexed(203));
    assert_eq!(session.color_of("Delete the bucket"), Color::Indexed(203));

    assert_eq!(session.key(KeyCode::Char('y')), Handled::Reload);

    assert_eq!(session.app.message(), Some("Deleted the bucket backend."));
    assert_eq!(session.app.message_kind(), MessageKind::Done);
    assert_eq!(session.buckets(), []);
}

#[test]
fn any_other_key_than_y_keeps_the_bucket() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    session.key(KeyCode::Char('d'));

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.bucket_names(), ["backend"]);
}

#[test]
fn bucket_with_a_member_is_not_deleted() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    session.key(KeyCode::Down);
    session.key(KeyCode::Char('a'));
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    // The bucket is the only item now.
    session.key(KeyCode::Char('d'));
    session.key(KeyCode::Char('y'));

    assert_eq!(
        session.app.message(),
        Some("Not deleted: the bucket backend has members or entries.")
    );
    // What was not done is red.
    assert_eq!(session.app.message_kind(), MessageKind::Failed);
    assert_eq!(session.color_of("Not deleted"), Color::Indexed(203));
    assert_eq!(session.bucket_names(), ["backend"]);
}

// Add an agent.

#[test]
fn a_on_an_agent_asks_for_the_bucket_and_enter_adds_the_agent_to_it() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    session.create("frontend");
    let calls_before = session.herdr.calls().len();
    // Two buckets, then the agent.
    session.key(KeyCode::Down);
    session.key(KeyCode::Down);

    assert_eq!(session.key(KeyCode::Char('a')), Handled::Redraw);
    match session.app.dialog() {
        Some(Dialog::Choose {
            agent,
            cursor: 0,
            error: None,
        }) => assert_eq!(agent.label, "w1:p1 (claude)"),
        other => panic!("the box for a bucket is not open: {other:?}"),
    }
    assert_eq!(session.key(KeyCode::Down), Handled::Redraw);
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} Add claude w1:p1 to \u{2500}",
            "backend       no agents \u{b7} no entries",
            "+ new bucket",
            "It gets the open entries at its next tool call.",
            "\u{2191}\u{2193} move   enter add   esc cancel",
        ],
    );
    // The bar is on the second bucket.
    assert_eq!(
        session.on_the_bar(),
        ["frontend      no agents \u{b7} no entries"]
    );

    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(
        session.app.message(),
        Some("Added w1:p1 (claude) to the bucket frontend.")
    );
    assert_eq!(
        session.db.rows(MEMBERS).unwrap(),
        ["2|w1:p1|term_1|session-1|claude|10"]
    );
    assert_eq!(
        session.herdr.calls()[calls_before..],
        [Call::PaneList(None), Call::WorkspaceList]
    );
    let screen = session.screen();
    assert_shown(&screen, &["   ● claude  -  idle"]);
    assert!(!screen.contains("Not in a bucket"), "{screen}");
}

#[test]
fn agent_whose_session_herdr_does_not_know_is_added_without_a_session() {
    let mut session = Session::new(&[CODEX]);
    session.create("backend");
    session.key(KeyCode::Down);
    session.key(KeyCode::Char('a'));

    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(
        session.db.rows(MEMBERS).unwrap(),
        ["1|w1:p2|term_2|NULL|codex|10"]
    );
}

#[test]
fn a_in_a_workspace_without_a_bucket_offers_a_new_bucket_for_the_agent() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.key(KeyCode::Char('a')), Handled::Redraw);

    // The only line of the box makes a bucket.
    assert_shown(
        &session.screen(),
        &["\u{2500} Add claude w1:p1 to \u{2500}"],
    );
    assert_eq!(session.on_the_bar(), ["+ new bucket"]);

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    match session.app.dialog() {
        Some(Dialog::Name {
            rename: None,
            agent: Some(agent),
            ..
        }) => assert_eq!(agent.label, "w1:p1 (claude)"),
        other => panic!("the box for the name is not open: {other:?}"),
    }
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} New bucket \u{2500}",
            "claude w1:p1 becomes its first member.",
        ],
    );
    session.type_text("backend");
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(
        session.app.message(),
        Some("Created the bucket backend. Added w1:p1 (claude) to the bucket backend.")
    );
    assert_eq!(session.app.message_kind(), MessageKind::Done);
    assert_eq!(session.bucket_names(), ["backend"]);
    assert_eq!(session.buckets()[0].members.len(), 1);
}

#[test]
fn new_bucket_is_the_line_after_the_buckets_in_the_box_for_an_agent() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    session.key(KeyCode::Down);
    session.key(KeyCode::Char('a'));

    // The cursor stops on the line after the last bucket.
    session.key(KeyCode::Down);
    session.key(KeyCode::Down);
    assert_eq!(session.on_the_bar(), ["+ new bucket"]);
    session.key(KeyCode::Enter);
    // A name that is taken keeps the box of the name open, and adds nobody.
    session.type_text("backend");
    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);
    assert!(matches!(
        session.app.dialog(),
        Some(Dialog::Name { error: Some(_), .. })
    ));
    assert!(session.buckets()[0].members.is_empty());

    session.type_text("2");
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(session.bucket_names(), ["backend", "backend2"]);
    assert_eq!(session.buckets()[1].members.len(), 1);
}

#[test]
fn a_on_a_bucket_says_to_move_to_an_agent() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");

    assert_eq!(session.key(KeyCode::Char('a')), Handled::Redraw);

    assert_eq!(
        session.app.message(),
        Some("Move to an agent that is in no bucket first.")
    );
}

#[test]
fn agent_of_another_kind_cannot_be_added() {
    let gemini = Running {
        kind: "gemini",
        ..CLAUDE
    };
    let mut session = Session::new(&[gemini]);
    session.create("backend");
    session.key(KeyCode::Down);

    assert_eq!(session.key(KeyCode::Char('a')), Handled::Redraw);

    assert_eq!(
        session.app.message(),
        Some("Only Claude Code and Codex agents can be added to a bucket.")
    );
    assert_eq!(session.app.dialog(), None);
}

#[test]
fn esc_closes_the_choice_and_adds_nothing() {
    let mut session = Session::new(&[CLAUDE]);
    session.create("backend");
    session.key(KeyCode::Down);
    session.key(KeyCode::Char('a'));

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.db.rows(MEMBERS).unwrap().len(), 0);
}

// The box with all keys.

#[test]
fn question_mark_lists_all_keys_in_a_box_on_every_screen() {
    let mut session = Session::with_entries(&["first"]);

    assert_eq!(session.key(KeyCode::Char('?')), Handled::Redraw);

    assert_eq!(session.app.dialog(), Some(&Dialog::Help { scroll: 0 }));
    assert_shown(
        &session.screen(),
        &[" Keys ", "re-attach a bucket", "esc close"],
    );
    // The list is longer than the screen, so it scrolls.
    assert_eq!(session.key(KeyCode::Down), Handled::Redraw);
    assert_eq!(session.app.dialog(), Some(&Dialog::Help { scroll: 1 }));
    // A key of the screen behind the box does nothing.
    assert_eq!(session.key(KeyCode::Char('n')), Handled::Ignored);
    assert_eq!(session.key(KeyCode::Char('?')), Handled::Redraw);
    assert!(session.app.dialog().is_none());

    // On the screens of a bucket too.
    session.key(KeyCode::Enter);
    session.key(KeyCode::Char('?'));
    assert!(matches!(session.app.dialog(), Some(Dialog::Help { .. })));
    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);
    assert!(session.app.dialog().is_none());
    assert!(matches!(
        session.app.screen(),
        Screen::Bucket {
            tab: Tab::Entries,
            ..
        }
    ));
}

// The colours.

#[test]
fn colours_tell_the_state_of_the_hooks_and_of_an_agent() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.color_of("Conductor"), Color::Indexed(75));
    assert_eq!(session.color_of("hooks installed"), Color::Indexed(77));
    // The dot has the colour of the status, and the kind that of the agent.
    assert_eq!(session.color_of("\u{25cf} claude"), Color::Indexed(245));
    assert_eq!(session.color_of("claude  -"), Color::Indexed(215));
    // A key is in the colour of the name of the program.
    assert_eq!(session.color_of("a add to a bucket"), Color::Indexed(75));
    assert_eq!(session.color_of("add to a bucket"), Color::Indexed(245));

    session.app.set_install_needed(true);
    assert_eq!(session.color_of("hooks not installed"), Color::Indexed(179));
    assert_eq!(session.color_of("!  The hooks"), Color::Indexed(179));
}

// The entries of a bucket.

#[test]
fn tab_goes_from_the_entries_to_the_turns_to_the_members_and_back() {
    let mut session = Session::with_entries(&["first"]);
    session.end_turn("The finding is recorded.", 8);
    let bucket = session.buckets()[0].id;
    session.key(KeyCode::Enter);
    // The number of the turns is known once they are read.
    assert_shown(&session.screen(), &[" Entries 1   Turns   Members 1 "]);

    // The turns have to be read.
    assert_eq!(session.key(KeyCode::Tab), Handled::Reload);

    assert_eq!(
        session.app.screen(),
        Screen::Bucket {
            bucket,
            tab: Tab::Turns,
            cursor: 0
        }
    );
    assert_shown(&session.screen(), &[" Entries 1   Turns 1   Members 1 "]);

    assert_eq!(session.key(KeyCode::Tab), Handled::Redraw);
    assert_eq!(
        session.app.screen(),
        Screen::Bucket {
            bucket,
            tab: Tab::Members,
            cursor: 0
        }
    );
    // Only the turns of an open tab are read.
    assert_eq!(session.app.bucket_with_turns(), None);

    assert_eq!(session.key(KeyCode::Tab), Handled::Redraw);
    assert_eq!(
        session.app.screen(),
        Screen::Bucket {
            bucket,
            tab: Tab::Entries,
            cursor: 0
        }
    );
}

#[test]
fn box_of_an_entry_names_the_agents_that_it_reached() {
    // Both agents are in the bucket, and the first one wrote an entry.
    let mut session = Session::new(&[CLAUDE, CODEX]);
    session.create("backend");
    for _ in 0..2 {
        session.key(KeyCode::Down);
        session.key(KeyCode::Char('a'));
        assert_eq!(session.key(KeyCode::Enter), Handled::Reload);
        session.key(KeyCode::Up);
    }
    let author = SessionId::new(CLAUDE.session.unwrap()).unwrap();
    let database = session.db.database_mut();
    database
        .write_entry(
            &Caller::new(Some(&author), None),
            &finding("first"),
            None,
            Timestamp::from_unix_millis(5),
        )
        .unwrap();
    // The second agent fetches it.
    let reader = PaneId::new(CODEX.pane).unwrap();
    database
        .fetch_entry(
            &Caller::new(None, Some(&reader)),
            EntryId::from_row_id(1),
            Timestamp::from_unix_millis(6),
        )
        .unwrap();

    session.key(KeyCode::Enter);
    session.key(KeyCode::Enter);

    assert_shown(
        &session.screen(),
        &[
            "By        claude w1:p1 \u{b7} just now",
            "Read by   codex w1:p2 \u{b7} fetched it",
        ],
    );
}

// The members of a bucket.

/// Opens the members of the only bucket of `session`.
fn open_members(session: &mut Session) {
    session.key(KeyCode::Enter);
    session.key(KeyCode::Tab);
    session.key(KeyCode::Tab);
    assert!(matches!(
        session.app.screen(),
        Screen::Bucket {
            tab: Tab::Members,
            ..
        }
    ));
}

#[test]
fn members_of_a_bucket_are_listed_with_what_they_wrote_and_when_they_joined() {
    // The agent joined at the time 1, and the screen is drawn at 10.
    let mut session = Session::with_entries(&["first", "second"]);
    open_members(&mut session);

    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            "   \u{25cf} claude  -  idle",
            "     wrote 2 entries \u{b7} joined just now",
            " \u{2191}\u{2193} move  a add agent  tab entries  esc back  ? keys",
        ],
    );
    // The member at the cursor is on the bar, both of its lines.
    let bar = session.on_the_bar();
    assert_eq!(bar.len(), 2, "{bar:?}");
    assert!(bar[1].starts_with("wrote 2 entries"), "{bar:?}");
    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);
    assert_eq!(session.app.screen(), Screen::Buckets);
}

#[test]
fn a_on_the_members_asks_for_an_agent_and_enter_adds_it_to_the_bucket() {
    // The first agent is in the bucket, the second one in none.
    let mut session = Session::new(&[CLAUDE, CODEX]);
    session.create("backend");
    session.key(KeyCode::Down);
    session.key(KeyCode::Char('a'));
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);
    session.key(KeyCode::Up);
    open_members(&mut session);
    let bucket = session.buckets()[0].id;

    assert_eq!(session.key(KeyCode::Char('a')), Handled::Redraw);

    assert_eq!(
        session.app.dialog(),
        Some(&Dialog::AddAgent {
            bucket,
            cursor: 0,
            error: None
        })
    );
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} Add an agent to backend \u{2500}",
            "It gets the open entries at its next tool call.",
            "\u{2191}\u{2193} move   enter add   esc cancel",
        ],
    );
    assert_eq!(session.on_the_bar(), ["codex -  idle \u{b7} w1:p2"]);

    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(
        session.app.message(),
        Some("Added w1:p2 (codex) to the bucket backend.")
    );
    assert_eq!(session.buckets()[0].members.len(), 2);
    // The pane still shows the members, with the new one.
    assert!(matches!(
        session.app.screen(),
        Screen::Bucket {
            tab: Tab::Members,
            ..
        }
    ));
    assert_shown(&session.screen(), &["Members 2", "\u{25cf} codex "]);
    // Now every agent of the workspace is in the bucket.
    assert_eq!(session.key(KeyCode::Char('a')), Handled::Redraw);
    assert_eq!(session.app.dialog(), None);
    assert_eq!(
        session.app.message(),
        Some("This workspace has no agent that can be added.")
    );
}

#[test]
fn enter_on_a_bucket_shows_its_entries_and_esc_goes_back() {
    let mut session = Session::with_entries(&["first", "second"]);
    let bucket = session.buckets()[0].id;
    assert_eq!(session.app.screen(), Screen::Buckets);
    assert_shown(
        &session.screen(),
        &[" backend ", "1 agent \u{b7} 2 entries"],
    );

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(
        session.app.screen(),
        Screen::Bucket {
            bucket,
            tab: Tab::Entries,
            cursor: 0
        }
    );
    // The newest entry of a kind is first.
    assert_shown(
        &session.screen(),
        &[
            " Conductor ",
            " my project \u{203a} backend ",
            " Entries 2 ",
            " finding   second",
            " finding   first",
        ],
    );

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);

    assert_eq!(session.app.screen(), Screen::Buckets);
    // The bucket is brought back into view.
    assert!(session.app.follows_cursor());
    assert!(session.on_the_bar()[0].starts_with("backend "));
}

#[test]
fn enter_on_an_agent_asks_for_a_bucket_first() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(session.app.screen(), Screen::Buckets);
    assert_eq!(session.app.message(), Some("Move to a bucket first."));
}

#[test]
fn arrow_and_page_keys_move_the_cursor_over_the_entries() {
    let titles: Vec<String> = (1..=14).map(|number| format!("note {number}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut session = Session::with_entries(&titles);
    session.key(KeyCode::Enter);
    assert_eq!(session.entry_cursor(), 0);

    assert_eq!(session.key(KeyCode::Down), Handled::Redraw);
    session.key(KeyCode::Down);
    assert_eq!(session.entry_cursor(), 2);
    session.key(KeyCode::Up);
    assert_eq!(session.entry_cursor(), 1);
    // The page keys move by ten entries.
    session.key(KeyCode::PageDown);
    assert_eq!(session.entry_cursor(), 11);
    session.key(KeyCode::PageDown);
    session.key(KeyCode::Down);
    assert_eq!(session.entry_cursor(), 13);
    session.key(KeyCode::PageUp);
    session.key(KeyCode::PageUp);
    session.key(KeyCode::Up);
    assert_eq!(session.entry_cursor(), 0);
    // The first screen is where it was.
    assert_eq!(session.app.scroll(), 0);
}

#[test]
fn enter_on_an_entry_opens_it_in_a_box_and_esc_or_enter_closes_it() {
    let mut session = Session::with_entries(&["first", "second"]);
    session.key(KeyCode::Enter);
    session.key(KeyCode::Down);

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    match session.app.dialog() {
        Some(Dialog::Entry {
            entry,
            recipients,
            scroll: 0,
        }) => {
            assert_eq!(entry.title, "first");
            // Its author is the only member of the bucket.
            assert!(recipients.is_empty());
        }
        other => panic!("the box with the entry is not open: {other:?}"),
    }
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} finding #1 \u{2500}",
            "\u{2502}  first ",
            "the statement",
            "Scope     whole bucket",
            "By        claude w1:p1 \u{b7} just now",
            "Read by   no agent yet",
            "esc close",
        ],
    );

    for close in [KeyCode::Esc, KeyCode::Enter] {
        assert_eq!(session.key(close), Handled::Redraw);
        assert_eq!(session.app.dialog(), None);
        assert_eq!(session.entry_cursor(), 1);
        session.key(KeyCode::Enter);
    }
}

#[test]
fn keys_in_the_box_with_an_entry_scroll_its_text_and_nothing_else() {
    let mut session = Session::with_entries(&["first"]);
    session.key(KeyCode::Enter);
    session.key(KeyCode::Enter);
    let scroll = |session: &Session| match session.app.dialog() {
        Some(Dialog::Entry { scroll, .. }) => *scroll,
        other => panic!("the box with the entry is not open: {other:?}"),
    };

    assert_eq!(session.key(KeyCode::Down), Handled::Redraw);
    assert_eq!(scroll(&session), 1);
    session.key(KeyCode::PageDown);
    assert_eq!(scroll(&session), 11);
    session.key(KeyCode::Up);
    session.key(KeyCode::PageUp);
    session.key(KeyCode::PageUp);
    assert_eq!(scroll(&session), 0);

    // The text fits in the box, so drawing takes the position back to 0.
    session.key(KeyCode::Down);
    session.screen();
    assert_eq!(scroll(&session), 0);
    assert_eq!(session.key(KeyCode::Char('q')), Handled::Ignored);
    assert_eq!(session.entry_cursor(), 0);
    assert_eq!(
        session.press(KeyCode::Char('c'), KeyModifiers::CONTROL),
        Handled::Quit
    );
}

#[test]
fn enter_in_a_bucket_without_entries_says_so() {
    let mut session = Session::with_entries(&[]);
    session.key(KeyCode::Enter);

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.app.message(), Some("This bucket has no entries."));
}

#[test]
fn q_quits_on_the_screen_with_the_entries_and_other_keys_do_nothing() {
    let mut session = Session::with_entries(&["first"]);
    session.key(KeyCode::Enter);

    for key in ['a', 'd', 't'] {
        assert_eq!(session.key(KeyCode::Char(key)), Handled::Ignored);
        assert_eq!(session.app.dialog(), None);
    }
    assert_eq!(session.key(KeyCode::Char('q')), Handled::Quit);
}

#[test]
fn entry_that_was_replaced_while_its_box_is_open_stays_in_the_box() {
    let mut session = Session::with_entries(&["first"]);
    session.key(KeyCode::Enter);
    session.key(KeyCode::Enter);

    // A replaced entry is closed, so the list has only the new one.
    let author = SessionId::new(CLAUDE.session.unwrap()).unwrap();
    let corrected = NewEntry::new(
        EntryKind::Finding,
        "corrected",
        "the statement",
        Scope::whole_bucket(),
        None,
        None,
    )
    .unwrap();
    let first = session
        .db
        .database()
        .entries(session.buckets()[0].id)
        .unwrap()[0]
        .id;
    session
        .db
        .database_mut()
        .write_entry(
            &Caller::new(Some(&author), None),
            &corrected,
            Some(first),
            Timestamp::from_unix_millis(6),
        )
        .unwrap();

    assert_shown(
        &session.screen(),
        &["\u{2500} finding #1 \u{2500}", "\u{2502}  first "],
    );
    session.key(KeyCode::Esc);
    assert!(session.on_the_bar()[0].starts_with("finding   corrected"));
}

#[test]
fn key_goes_to_the_first_screen_when_the_bucket_is_not_shown_any_more() {
    let mut session = Session::with_entries(&["first"]);
    session.key(KeyCode::Enter);
    // What the pane shows after it was moved to a workspace without buckets.
    let elsewhere = Contents::new(workspace_id("w2"), Vec::new(), Vec::new(), Vec::new());

    let handled = session.app.handle(
        &Event::Key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE)),
        Some(&elsewhere),
        &session.herdr,
        session.db.database_mut(),
        Timestamp::from_unix_millis(10),
    );

    // `n` is a key of the first screen: it asks for the name of a bucket.
    assert_eq!(handled, Handled::Redraw);
    assert_eq!(session.app.screen(), Screen::Buckets);
    assert!(matches!(
        session.app.dialog(),
        Some(Dialog::Name { rename: None, .. })
    ));
}

// The turns of a bucket.

#[test]
fn t_on_a_bucket_shows_its_turns_and_esc_goes_back() {
    // The entry is written at time 5, before the turn ends.
    let mut session = Session::with_entries(&["first"]);
    session.end_turn("The finding is recorded.\nNothing else changed.", 8);
    let bucket = session.buckets()[0].id;
    assert_eq!(session.app.bucket_with_turns(), None);

    // The turns have to be read.
    assert_eq!(session.key(KeyCode::Char('t')), Handled::Reload);

    assert_eq!(
        session.app.screen(),
        Screen::Bucket {
            bucket,
            tab: Tab::Turns,
            cursor: 0
        }
    );
    assert_eq!(session.app.bucket_with_turns(), Some(bucket));
    assert_shown(
        &session.screen(),
        &[
            " my project \u{203a} backend ",
            " Turns 1",
            " claude  w1:p1  1 entry",
            "         The finding is recorded.",
            "         Nothing else changed.",
        ],
    );

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);

    assert_eq!(session.app.screen(), Screen::Buckets);
    assert!(session.app.follows_cursor());
    assert!(session.on_the_bar()[0].starts_with("backend "));
}

#[test]
fn t_on_an_agent_asks_for_a_bucket_first() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.key(KeyCode::Char('t')), Handled::Redraw);

    assert_eq!(session.app.screen(), Screen::Buckets);
    assert_eq!(session.app.message(), Some("Move to a bucket first."));
}

#[test]
fn arrow_keys_move_the_cursor_over_the_turns_and_q_quits() {
    let mut session = Session::with_entries(&[]);
    for (number, now) in [(1, 6), (2, 7), (3, 8)] {
        session.end_turn(&format!("turn {number}"), now);
    }
    session.key(KeyCode::Char('t'));
    assert_eq!(session.turn_cursor(), 0);

    assert_eq!(session.key(KeyCode::Down), Handled::Redraw);
    session.key(KeyCode::Down);
    session.key(KeyCode::Down);
    assert_eq!(session.turn_cursor(), 2);
    session.key(KeyCode::Up);
    assert_eq!(session.turn_cursor(), 1);
    // The newest turn is first.
    assert_shown(
        &session.screen(),
        &[" claude  w1:p1  no entry", "         turn 2"],
    );
    // The turn at the cursor is on the bar, all three lines of it.
    let bar = session.on_the_bar();
    assert_eq!(bar.len(), 3, "{bar:?}");
    assert_eq!(bar[1], "turn 2");

    assert_eq!(session.key(KeyCode::Char('x')), Handled::Ignored);
    assert_eq!(session.key(KeyCode::Char('q')), Handled::Quit);
}

#[test]
fn enter_on_a_turn_opens_it_in_a_box_and_esc_closes_it() {
    let mut session = Session::with_entries(&["first"]);
    session.end_turn("The finding is recorded.\nNothing else changed.", 8);
    session.key(KeyCode::Char('t'));

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    match session.app.dialog() {
        Some(Dialog::Turn { turn, scroll: 0 }) => {
            assert_eq!(
                turn.message.as_deref(),
                Some("The finding is recorded.\nNothing else changed.")
            );
            assert_eq!(turn.entries.len(), 1);
        }
        other => panic!("the box for a turn is not open: {other:?}"),
    }
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} Turn \u{b7} claude w1:p1 \u{b7} just now \u{2500}",
            "Nothing else changed.",
            "Wrote in this turn",
            "finding   first \u{b7} #1",
            "d remove message   esc close",
        ],
    );
    // The keys of the screen below do nothing while the box is open.
    assert_eq!(session.key(KeyCode::Char('q')), Handled::Ignored);

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);

    assert!(session.app.dialog().is_none());
    assert_eq!(session.turn_cursor(), 0);
}

#[test]
fn d_in_the_box_of_a_turn_asks_whether_to_remove_its_message() {
    let mut session = Session::with_entries(&["first"]);
    session.end_turn("The key is sk-123.", 8);
    session.key(KeyCode::Char('t'));
    session.key(KeyCode::Enter);

    assert_eq!(session.key(KeyCode::Char('d')), Handled::Redraw);

    assert!(matches!(
        session.app.dialog(),
        Some(Dialog::Confirm {
            action: Action::RemoveMessage { .. }
        })
    ));
    assert_eq!(session.key(KeyCode::Char('y')), Handled::Reload);
    assert_eq!(
        session.app.message(),
        Some("Removed the message of the turn.")
    );
    // The turn has no message any more, so its box does not offer the key.
    session.key(KeyCode::Enter);
    let screen = session.screen();
    assert_shown(&screen, &["(message removed)", "\u{2502}  esc close "]);
    assert_eq!(session.key(KeyCode::Char('d')), Handled::Ignored);
}

#[test]
fn enter_in_a_bucket_without_turns_says_so() {
    let mut session = Session::with_entries(&["first"]);
    session.key(KeyCode::Char('t'));
    assert_shown(&session.screen(), &[" This bucket has no turns yet."]);

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert!(session.app.dialog().is_none());
    assert_eq!(session.app.message(), Some("This bucket has no turns yet."));
}

// While Herdr or the database cannot be read.

#[test]
fn no_key_opens_a_box_while_the_read_fails_and_q_quits() {
    let mut session = Session::new(&[CLAUDE]);

    // The pane draws no box then, so a box would take keys unseen.
    assert_eq!(
        session.key_while_the_read_fails(KeyCode::Char('n')),
        Handled::Ignored
    );

    assert!(session.app.dialog().is_none());
    assert_eq!(
        session.key_while_the_read_fails(KeyCode::Char('q')),
        Handled::Quit
    );
}

#[test]
fn open_box_takes_no_key_while_the_read_fails_and_keeps_its_text() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('n'));
    session.type_text("ap");

    assert_eq!(
        session.key_while_the_read_fails(KeyCode::Char('i')),
        Handled::Ignored
    );
    assert_eq!(
        session.key_while_the_read_fails(KeyCode::Enter),
        Handled::Ignored
    );

    assert_eq!(session.name_box(), ("ap", None));
    assert_eq!(session.buckets(), []);
    // The box is there again when the read works.
    session.type_text("i");
    assert_eq!(session.name_box(), ("api", None));
}

// The install of the hooks.

/// Returns the lines `lines` as a file gets them.
fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

/// The usual key of the pane, as the install adds it.
fn usual_key() -> KeyState {
    KeyState::Added("prefix+shift+c".to_owned())
}

/// Returns what the install command prints for a program when it only
/// plans its changes: the program, the hooks of one agent, and `key` as
/// what it does about the key of the pane.
fn planned(key: KeyState) -> String {
    let stop = "hooks.Stop: /home/me/.local/bin/herdr-conductor hook stop --agent claude";
    let key_file = matches!(key, KeyState::Added(_)).then(|| {
        FileChange::new(
            "/home/me/.config/herdr/config.toml",
            "add 1 key",
            lines(&["[[keys.command]]", "key = \"prefix+shift+c\""]),
        )
    });
    Report {
        parts: vec![
            Part {
                files: vec![FileChange::new(
                    "/home/me/.local/bin/herdr-conductor",
                    "add the program",
                    lines(&["a copy of /plugin/herdr-conductor"]),
                )],
                ..Part::new("Program")
            },
            Part {
                files: vec![FileChange::new(
                    "/home/me/.claude/settings.json",
                    "add 3 hooks",
                    lines(&[stop]),
                )],
                ..Part::new("Claude Code")
            },
        ],
        key,
        key_file,
        ..Report::new(false)
    }
    .to_string()
}

/// Returns what the install command prints for a program after it made its
/// changes: the program, and an agent that has a step for the user.
fn done() -> String {
    let step = "Codex runs a hook only after you trust it: start Codex and open /hooks.";
    Report {
        parts: vec![
            Part {
                files: vec![FileChange::new(
                    "/home/me/.local/bin/herdr-conductor",
                    "the program added",
                    Vec::new(),
                )],
                ..Part::new("Program")
            },
            Part {
                files: vec![FileChange::new(
                    "/home/me/.codex/hooks.json",
                    "3 hooks added",
                    Vec::new(),
                )],
                state: PartState::Todo(step.to_owned()),
                ..Part::new("Codex")
            },
        ],
        key: usual_key(),
        ..Report::new(true)
    }
    .to_string()
}

/// Returns whether the box of the install shows the exact lines, and its
/// scroll position.
#[track_caller]
fn install_box(session: &Session) -> (bool, u16) {
    match session.app.dialog() {
        Some(Dialog::Install {
            is_exact, scroll, ..
        }) => (*is_exact, *scroll),
        other => panic!("the box of the install is not open: {other:?}"),
    }
}

#[test]
fn i_asks_the_caller_for_the_changes_and_the_box_shows_them() {
    let mut session = Session::new(&[CLAUDE]);
    session.app.set_home("/home/me");

    // The pane does not run the command itself.
    assert_eq!(session.key(KeyCode::Char('i')), Handled::PreviewInstall);
    assert!(session.app.dialog().is_none());

    session.app.show_install(planned(usual_key()));

    assert_eq!(install_box(&session), (false, 0));
    // A file in the home folder is shown from `~`.
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} Install \u{2500}",
            "Nothing is written before you confirm.",
            "~/.local/bin/herdr-conductor  add the program",
            "~/.claude/settings.json       add 3 hooks",
            "~/.config/herdr/config.toml   add 1 key",
            "enter install   tab exact lines   esc cancel",
        ],
    );
    // What is added is green.
    assert_eq!(session.color_of("add 3 hooks"), Color::Indexed(77));
}

#[test]
fn box_of_the_install_has_a_field_for_the_key_with_the_usual_key_in_grey() {
    let mut session = Session::new(&[CLAUDE]);
    session.app.show_install(planned(usual_key()));

    // Nothing is typed: Enter installs the usual key.
    assert_eq!(session.app.install_key(), "prefix+shift+c");
    assert_shown(
        &session.screen(),
        &[
            "Key    prefix+shift+c   default",
            "Type another key, or none for no key.",
        ],
    );
    assert_eq!(
        session.color_of("prefix+shift+c   default"),
        Color::Indexed(245)
    );

    // The caller runs the command for the typed key and opens the box again.
    assert_eq!(session.key(KeyCode::Char('f')), Handled::PreviewInstall);
    assert_eq!(session.key(KeyCode::Char('5')), Handled::PreviewInstall);
    assert_eq!(session.app.install_key(), "f5");
    // No key has a space.
    assert_eq!(session.key(KeyCode::Char(' ')), Handled::Ignored);
    session
        .app
        .show_install(planned(KeyState::Added("f5".to_owned())));
    let screen = session.screen();
    assert_shown(&screen, &["Key   f5", "Herdr takes f5."]);
    assert!(!screen.contains("default"), "{screen}");
    assert_eq!(session.color_of("Herdr takes"), Color::Indexed(77));

    // Without a typed key, the usual one is back.
    assert_eq!(session.key(KeyCode::Backspace), Handled::PreviewInstall);
    assert_eq!(session.key(KeyCode::Backspace), Handled::PreviewInstall);
    assert_eq!(session.key(KeyCode::Backspace), Handled::Ignored);
    assert_eq!(session.app.install_key(), "prefix+shift+c");

    // The box that says what was done takes no key any more.
    session.app.show_install(done());
    assert_eq!(session.key(KeyCode::Char('x')), Handled::Ignored);
    assert_eq!(session.app.install_key(), "prefix+shift+c");
}

#[test]
fn reason_why_the_key_is_not_added_is_red_and_free_keys_are_offered() {
    let mut session = Session::new(&[CLAUDE]);
    session.app.show_install(planned(usual_key()));
    for character in "prefix+c".chars() {
        assert_eq!(
            session.key(KeyCode::Char(character)),
            Handled::PreviewInstall
        );
    }
    let reason = "prefix+c is the key of Herdr for new_tab.";

    session.app.show_install(planned(KeyState::Refused {
        reason: reason.to_owned(),
        free: lines(&["prefix+shift+c", "f5"]),
    }));

    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            "Key   prefix+c",
            "      prefix+c is the key of Herdr for new_tab.",
            "      Free: prefix+shift+c, f5",
            // The hooks can be installed all the same.
            "enter install without a key   esc cancel",
        ],
    );
    assert_eq!(session.color_of("prefix+c is the key"), Color::Indexed(203));
    assert_eq!(session.color_of("prefix+shift+c, "), Color::Indexed(75));
    // The file of Herdr does not change.
    assert!(!screen.contains("config.toml"), "{screen}");
    assert_eq!(session.key(KeyCode::Enter), Handled::Install);
}

#[test]
fn key_that_the_pane_has_takes_the_place_of_the_field() {
    let mut session = Session::new(&[CLAUDE]);
    session.app.set_home("/home/me");

    session.app.show_install(planned(KeyState::Kept {
        key: "f5".to_owned(),
        file: "/home/me/.config/herdr/config.toml".to_owned(),
    }));

    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            "\u{2502}  Key   f5 ",
            "\u{2502}        kept, from ~/.config/herdr/config.toml ",
        ],
    );
    assert!(!screen.contains("default"), "{screen}");
    // There is no field, so a typed character changes nothing.
    assert_eq!(session.key(KeyCode::Char('x')), Handled::Ignored);
    assert_eq!(session.app.install_key(), "prefix+shift+c");
}

#[test]
fn tab_shows_the_exact_lines_and_esc_goes_back_to_the_files() {
    let mut session = Session::new(&[CLAUDE]);
    session.app.set_home("/home/me");
    session.app.show_install(planned(usual_key()));

    assert_eq!(session.key(KeyCode::Tab), Handled::Redraw);

    assert_eq!(install_box(&session), (true, 0));
    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            "\u{2500} Install \u{b7} exact lines \u{2500}",
            "\u{2502}  ~/.claude/settings.json ",
            "+ hooks.Stop: /home/me/.local/bin/herdr-conductor hook stop --agent claude",
            "\u{2502}  ~/.config/herdr/config.toml ",
            "+ [[keys.command]]",
            "enter install   esc back",
        ],
    );
    assert!(!screen.contains("add 3 hooks"), "{screen}");
    assert_eq!(session.color_of("+ hooks.Stop"), Color::Indexed(77));

    // Esc leaves the exact lines, not the box.
    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);
    assert_eq!(install_box(&session), (false, 0));
    assert_shown(&session.screen(), &["add 3 hooks"]);
    // Enter installs from the exact lines too.
    session.key(KeyCode::Tab);
    assert_eq!(session.key(KeyCode::Enter), Handled::Install);
}

#[test]
fn enter_in_the_box_asks_the_caller_to_install_and_the_box_says_what_was_done() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('i'));
    session.app.show_install(planned(usual_key()));

    assert_eq!(session.key(KeyCode::Enter), Handled::Install);
    // The box stays until the caller has the result.
    assert_eq!(install_box(&session), (false, 0));

    session.app.show_install(done());

    let screen = session.screen();
    let rows = [
        "\u{2500} Installed \u{2500}",
        "done      Program      the program added",
        // A part that needs the user says what to do, then what was added.
        "to do     Codex        Codex runs a hook only after you trust it: start Codex",
        "                       and open /hooks.",
        "                       3 hooks added",
        "done      Key          prefix+shift+c opens and closes the pane",
        "Next  Start an agent in this workspace.",
        "      The first one joins a bucket called main.",
        "\u{2502}  enter close ",
    ];
    let positions: Vec<usize> = rows
        .iter()
        .map(|row| {
            screen
                .find(row)
                .unwrap_or_else(|| panic!("{row} is missing:\n{screen}"))
        })
        .collect();
    assert!(positions.is_sorted(), "{screen}");
    assert_eq!(session.color_of("Installed"), Color::Indexed(77));
    assert_eq!(session.color_of("done      Program"), Color::Indexed(77));
    assert_eq!(session.color_of("to do"), Color::Indexed(179));
    // Enter does not install a second time: it closes the box.
    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);
    assert!(session.app.dialog().is_none());
}

#[test]
fn esc_in_the_box_of_the_install_changes_nothing() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('i'));
    session.app.show_install(planned(usual_key()));
    // The arrow keys scroll the box.
    assert_eq!(session.key(KeyCode::Down), Handled::Redraw);
    assert_eq!(install_box(&session), (false, 1));

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);

    assert!(session.app.dialog().is_none());
    // The keys of the screen below work again.
    assert_eq!(session.key(KeyCode::Char('q')), Handled::Quit);
}

#[test]
fn step_of_the_set_up_that_is_to_do_now_stands_out() {
    // A workspace without a bucket and without an agent.
    let mut session = Session::new(&[]);
    session.app.set_install_needed(true);

    // The number of the step to do now has the colour of a key.
    assert_eq!(session.color_of("1  Install"), Color::Indexed(75));
    assert_eq!(session.color_of("2  Start"), Color::Indexed(245));
    // The steps say that the hooks are missing, so no notice does.
    assert!(!session.screen().contains("are not installed"));

    session.app.set_install_needed(false);

    assert_eq!(session.color_of("1  Install"), Color::Indexed(245));
    assert_eq!(session.color_of("done"), Color::Indexed(77));
    assert_eq!(session.color_of("2  Start"), Color::Indexed(75));
}

#[test]
fn first_screen_says_how_to_install_while_the_install_has_changes() {
    let mut session = Session::with_entries(&["first"]);
    let hint = "The hooks of the agents are not installed.";
    assert!(!session.app.install_is_needed());
    assert!(!session.screen().contains(hint));

    session.app.set_install_needed(true);

    let screen = session.screen();
    assert_shown(
        &screen,
        &[hint, " i install", "hooks not installed", "backend"],
    );
    // The hint is above the buckets.
    assert!(screen.find(hint).unwrap() < screen.find(" backend ").unwrap());
    // A list of one bucket has no hint.
    session.key(KeyCode::Enter);
    assert!(!session.screen().contains(hint));

    session.key(KeyCode::Esc);
    session.app.set_install_needed(false);
    assert!(!session.screen().contains(hint));
}

#[test]
fn output_that_is_no_report_is_shown_as_it_is_from_its_end() {
    let mut session = Session::new(&[CLAUDE]);
    let before: String = (1..=30).map(|line| format!("line {line}\n")).collect();
    let failure = "herdr-conductor install: cannot change the settings in /x";

    session.app.show_install(format!("{before}{failure}\n"));

    // The screen of the test has 16 lines.
    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            "\u{2500} Install \u{2500}",
            failure,
            "\u{2191}\u{2193} scroll   esc close",
        ],
    );
    assert!(!screen.contains("line 1 "), "{screen}");
    // The arrow keys scroll back to the start.
    assert!(install_box(&session).1 > 0);
    session.key(KeyCode::PageUp);
    session.key(KeyCode::PageUp);
    session.key(KeyCode::PageUp);
    assert_shown(&session.screen(), &["line 1 "]);
    // There is nothing to install: Enter closes the box.
    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);
    assert!(session.app.dialog().is_none());
}

#[test]
fn box_of_an_install_with_nothing_to_change_does_not_ask() {
    let mut session = Session::new(&[CLAUDE]);
    session.key(KeyCode::Char('i'));
    let left_out = PartState::LeftOut("no settings folder at /home/me/.codex".to_owned());
    let nothing = Report {
        parts: vec![
            Part::new("Program"),
            Part {
                state: left_out,
                ..Part::new("Codex")
            },
        ],
        key: KeyState::Kept {
            key: "f5".to_owned(),
            file: "/home/me/.config/herdr/config.toml".to_owned(),
        },
        ..Report::new(false)
    };

    session.app.show_install(nothing.to_string());

    let screen = session.screen();
    assert_shown(
        &screen,
        &[
            "Nothing to change.",
            "Codex is left out: no settings folder at /home/me/.codex.",
            "\u{2502}  Key   f5 ",
            "kept, from /home/me/.config/herdr/config.toml",
            "\u{2502}  esc close ",
        ],
    );
    assert!(!screen.contains("enter install"), "{screen}");
    // Enter closes the box and runs nothing.
    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);
    assert!(session.app.dialog().is_none());
}

// Archived buckets of the folder.

#[test]
fn o_without_an_archived_bucket_says_so() {
    let mut session = Session::new(&[CLAUDE]);

    assert_eq!(session.key(KeyCode::Char('o')), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(
        session.app.message(),
        Some("No archived bucket of this folder.")
    );
}

#[test]
fn o_lists_the_archived_buckets_and_enter_brings_one_back_to_the_workspace() {
    let mut session = Session::with_archived_bucket();
    assert!(session.buckets()[0].workspace.is_none());
    assert_shown(
        &session.screen(),
        &[
            "The archived bucket old of this folder can be re-attached.",
            " o re-attach",
        ],
    );

    assert_eq!(session.key(KeyCode::Char('o')), Handled::Redraw);
    assert_eq!(session.reattach_box(), (0, None));
    assert_shown(
        &session.screen(),
        &[
            "\u{2500} Archived buckets of this folder \u{2500}",
            "The bucket comes to this workspace with its entries.",
            "enter re-attach   d dismiss   esc cancel",
        ],
    );
    assert_eq!(
        session.on_the_bar(),
        ["old  1 entry \u{b7} closed just now"]
    );
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(
        session.app.message(),
        Some("Re-attached the bucket old. Press a on an agent to add it.")
    );
    let buckets = session.buckets();
    assert_eq!(buckets.len(), 1);
    assert_eq!(buckets[0].workspace.as_ref(), Some(&workspace_id("w1")));
    let entries = session.db.database().entries(buckets[0].id).unwrap();
    assert_eq!(entries.len(), 1);
    assert!(session.contents().archived.is_empty());

    // The agent of the workspace is added to it as to every bucket.
    session.key(KeyCode::Down);
    session.key(KeyCode::Char('a'));
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);
    assert_eq!(session.buckets()[0].members.len(), 2);
}

#[test]
fn archived_bucket_whose_name_the_workspace_has_keeps_the_box_open_with_the_reason() {
    let mut session = Session::with_archived_bucket();
    session.create("old");

    session.key(KeyCode::Char('o'));
    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    let (_, error) = session.reattach_box();
    assert_eq!(
        error,
        Some(
            "Not re-attached: this workspace already has a bucket named old. Rename that one first."
        )
    );
    assert_eq!(session.contents().archived.len(), 1);
}

#[test]
fn esc_closes_the_box_of_the_archived_buckets_and_brings_nothing_back() {
    let mut session = Session::with_archived_bucket();
    session.key(KeyCode::Char('o'));

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.contents().archived.len(), 1);
    assert!(session.buckets()[0].workspace.is_none());
}

// The form for a `doc` entry.

const DOCS: &str = "SELECT id, member_id, kind, title, statement, scope, doc_path, replaces,
                           created_at, closed_at
                    FROM entry ORDER BY id";

impl Session {
    /// Opens the entries of the bucket `backend`, which has one finding per
    /// title. The folder of the workspace is a repository with the file
    /// `docs/plan.md`.
    fn in_repository(titles: &[&str]) -> Self {
        let mut session = Self::with_entries(titles);
        let repo = TempDir::new().unwrap();
        fs::create_dir_all(repo.path().join(".git")).unwrap();
        fs::create_dir_all(repo.path().join("docs")).unwrap();
        fs::write(repo.path().join("docs/plan.md"), "the plan").unwrap();
        session.repo = Some(repo);
        session.key(KeyCode::Enter);
        session
    }

    /// Returns the full path of `path`, which is named from the root of the
    /// repository.
    fn repo_path(&self, path: &str) -> String {
        let root = self.repo.as_ref().unwrap().path();
        root.join(path).to_str().unwrap().to_owned()
    }

    /// Returns the values, the field and the error of the form for a `doc`
    /// entry.
    #[track_caller]
    fn doc_form(&self) -> (&[String; 4], DocField, Option<&str>) {
        match self.app.dialog() {
            Some(Dialog::Doc {
                values,
                field,
                error,
                ..
            }) => (values, *field, error.as_deref()),
            other => panic!("the form for a doc entry is not open: {other:?}"),
        }
    }

    /// Types each of `values` into a field of the form, and goes to the
    /// next field after each.
    fn fill(&mut self, values: &[&str]) {
        for value in values {
            self.type_text(value);
            self.key(KeyCode::Tab);
        }
    }
}

#[test]
fn n_on_the_entries_asks_for_a_doc_entry_and_enter_stores_it_as_an_entry_of_the_user() {
    let mut session = Session::in_repository(&[]);

    assert_eq!(session.key(KeyCode::Char('n')), Handled::Redraw);
    let (values, field, error) = session.doc_form();
    assert_eq!(values, &["", "", "", "*"].map(str::to_owned));
    assert_eq!((field, error), (DocField::Document, None));

    session.fill(&["docs/plan.md", "Plan of the rewrite", "Read it first."]);
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.app.message(), Some("Stored the doc entry 1."));
    let plan = session.repo_path("docs/plan.md");
    assert_eq!(
        session.db.rows(DOCS).unwrap(),
        [format!(
            "1|NULL|doc|Plan of the rewrite|Read it first.|[\"*\"]|{plan}|NULL|10|NULL"
        )]
    );
    // The message is shown until the next key.
    session.key(KeyCode::Up);
    assert_shown(
        &session.screen(),
        &[" doc       Plan of the rewrite", " n new doc  r replace"],
    );
}

#[test]
fn value_that_breaks_a_rule_keeps_the_form_open_with_the_reason() {
    let mut session = Session::in_repository(&[]);
    session.key(KeyCode::Char('n'));
    session.fill(&["docs/missing.md", "Plan"]);

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);
    let missing = session.repo_path("docs/missing.md");
    let no_file = format!("Not stored: there is no file at {missing}.");
    assert_eq!(session.doc_form().2, Some(no_file.as_str()));

    // The file is there now, but the statement is empty.
    fs::write(&missing, "later").unwrap();
    session.key(KeyCode::Enter);
    assert_eq!(
        session.doc_form().2,
        Some("Not stored: the statement is empty.")
    );
    assert!(session.db.rows(DOCS).unwrap().is_empty());

    // The field with the statement still takes the keys.
    session.type_text("Read it.");
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);
    assert_eq!(session.db.rows(DOCS).unwrap().len(), 1);
}

#[test]
fn tab_and_arrow_keys_move_between_the_fields_and_other_keys_are_text() {
    let mut session = Session::in_repository(&[]);
    session.key(KeyCode::Char('n'));
    let field = |session: &Session| session.doc_form().1;

    session.key(KeyCode::Tab);
    assert_eq!(field(&session), DocField::Title);
    // The arrow keys stop at the last field and at the first.
    for _ in 0..3 {
        session.key(KeyCode::Down);
    }
    assert_eq!(field(&session), DocField::Scope);
    // Tab and Shift-Tab go around.
    session.key(KeyCode::Tab);
    assert_eq!(field(&session), DocField::Document);
    session.key(KeyCode::Up);
    assert_eq!(field(&session), DocField::Document);
    session.key(KeyCode::BackTab);
    assert_eq!(field(&session), DocField::Scope);
    session.key(KeyCode::Up);
    assert_eq!(field(&session), DocField::Statement);

    // The letters of commands are text, and Backspace removes the last one.
    session.type_text("qnr");
    assert_eq!(session.key(KeyCode::Backspace), Handled::Redraw);
    assert_eq!(session.doc_form().0[DocField::Statement.index()], "qn");
    assert_eq!(
        session.press(KeyCode::Char('x'), KeyModifiers::ALT),
        Handled::Ignored
    );

    assert_eq!(session.key(KeyCode::Esc), Handled::Redraw);
    assert_eq!(session.app.dialog(), None);
    assert!(session.db.rows(DOCS).unwrap().is_empty());
}

#[test]
fn scope_of_a_doc_entry_is_named_from_the_root_of_the_repository() {
    let mut session = Session::in_repository(&[]);
    session.key(KeyCode::Char('n'));
    session.fill(&["docs/plan.md", "Plan", "Read it."]);
    // The field has `*`.
    session.key(KeyCode::Backspace);
    let outside = "../outside/*";
    session.type_text(outside);

    session.key(KeyCode::Enter);
    assert_eq!(
        session.doc_form().2,
        Some("Not stored: a pattern of the scope is outside the root of the repository.")
    );

    for _ in outside.chars() {
        session.key(KeyCode::Backspace);
    }
    session.type_text("src/parser/*, docs/*");
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);
    assert_eq!(
        session.db.rows("SELECT scope, root FROM entry").unwrap(),
        [format!(
            "[\"src/parser/*\",\"docs/*\"]|{}",
            session.repo.as_ref().unwrap().path().display()
        )]
    );
}

#[test]
fn r_on_a_doc_entry_asks_for_its_replacement_with_its_values_and_enter_replaces_it() {
    let mut session = Session::in_repository(&[]);
    session.key(KeyCode::Char('n'));
    session.fill(&["docs/plan.md", "Plan", "Read it."]);
    session.key(KeyCode::Enter);

    assert_eq!(session.key(KeyCode::Char('r')), Handled::Redraw);
    let plan = session.repo_path("docs/plan.md");
    let (values, field, error) = session.doc_form();
    assert_eq!(
        values,
        &[plan.as_str(), "Plan", "Read it.", "*"].map(str::to_owned)
    );
    assert_eq!((field, error), (DocField::Document, None));
    assert_shown(
        &session.screen(),
        &[" Replace doc entry 1 in backend ", "enter replace"],
    );

    session.key(KeyCode::Tab);
    session.type_text(" of the rewrite");
    assert_eq!(session.key(KeyCode::Enter), Handled::Reload);

    assert_eq!(
        session.app.message(),
        Some("Stored the doc entry 2. It replaces the entry 1.")
    );
    let rows =
        "SELECT id, member_id, title, replaces, closed_at IS NOT NULL FROM entry ORDER BY id";
    assert_eq!(
        session.db.rows(rows).unwrap(),
        ["1|NULL|Plan|NULL|1", "2|NULL|Plan of the rewrite|1|0"]
    );
}

#[test]
fn statement_of_several_lines_is_one_line_in_the_form() {
    let mut session = Session::in_repository(&[]);
    // An agent can write a statement with line breaks.
    let author = SessionId::new(CLAUDE.session.unwrap()).unwrap();
    let document = NewEntry::new(
        EntryKind::Doc,
        "Plan",
        "first line\nsecond\tline",
        Scope::whole_bucket(),
        None,
        Some(Path::new("/repo/docs/plan.md")),
    )
    .unwrap();
    session
        .db
        .database_mut()
        .write_entry(
            &Caller::new(Some(&author), None),
            &document,
            None,
            Timestamp::from_unix_millis(5),
        )
        .unwrap();

    session.key(KeyCode::Char('r'));

    let (values, ..) = session.doc_form();
    assert_eq!(
        values[DocField::Statement.index()],
        "first line second line"
    );
}

#[test]
fn r_on_an_entry_of_another_kind_or_without_an_entry_opens_no_form() {
    let mut with_finding = Session::in_repository(&["note"]);
    let mut empty = Session::in_repository(&[]);

    assert_eq!(with_finding.key(KeyCode::Char('r')), Handled::Redraw);
    assert_eq!(empty.key(KeyCode::Char('r')), Handled::Redraw);

    assert_eq!(with_finding.app.dialog(), None);
    assert_eq!(
        with_finding.app.message(),
        Some("Only a doc entry can be replaced here.")
    );
    assert_eq!(empty.app.dialog(), None);
    assert_eq!(empty.app.message(), Some("This bucket has no entries."));
}

#[test]
fn doc_entry_in_a_workspace_without_a_folder_is_not_stored() {
    let mut session = Session::with_entries(&[]);
    session.key(KeyCode::Enter);
    session.key(KeyCode::Char('n'));
    session.fill(&["docs/plan.md", "Plan", "Read it."]);

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(
        session.doc_form().2,
        Some("Not stored: Herdr reports no folder for the workspace.")
    );
    assert!(session.db.rows(DOCS).unwrap().is_empty());
}

// Removing the message of a turn, and dismissing an archived bucket.

#[test]
fn d_on_a_turn_asks_and_y_removes_its_message() {
    let mut session = Session::with_entries(&[]);
    session.end_turn("The key is sk-123.", 8);
    session.key(KeyCode::Char('t'));
    let turn = session.contents().turns_of(session.buckets()[0].id)[0].id;

    assert_eq!(session.key(KeyCode::Char('d')), Handled::Redraw);
    assert_eq!(
        session.app.dialog(),
        Some(&Dialog::Confirm {
            action: Action::RemoveMessage { turn }
        })
    );
    assert_eq!(session.key(KeyCode::Char('y')), Handled::Reload);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(
        session.app.message(),
        Some("Removed the message of the turn.")
    );
    assert_eq!(
        session
            .db
            .rows("SELECT message, ended_at FROM turn")
            .unwrap(),
        ["NULL|8"]
    );
    // The turn is still listed, and has nothing left to remove.
    session.key(KeyCode::Up);
    assert_shown(&session.screen(), &["(message removed)"]);
    assert_eq!(session.key(KeyCode::Char('d')), Handled::Redraw);
    assert_eq!(session.app.dialog(), None);
    assert_eq!(
        session.app.message(),
        Some("The message of this turn is removed already.")
    );
}

#[test]
fn any_other_key_than_y_keeps_the_message_of_the_turn() {
    let mut session = Session::with_entries(&[]);
    session.end_turn("Done.", 8);
    session.key(KeyCode::Char('t'));
    session.key(KeyCode::Char('d'));

    assert_eq!(session.key(KeyCode::Enter), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(
        session.db.rows("SELECT message FROM turn").unwrap(),
        ["Done."]
    );
}

#[test]
fn d_in_a_bucket_without_turns_says_so() {
    let mut session = Session::with_entries(&[]);
    session.key(KeyCode::Char('t'));

    assert_eq!(session.key(KeyCode::Char('d')), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.app.message(), Some("This bucket has no turns yet."));
}

#[test]
fn d_in_the_box_of_the_archived_buckets_asks_and_y_dismisses_one() {
    let mut session = Session::with_archived_bucket();
    let archived = session.contents().archived[0].id;
    session.key(KeyCode::Char('o'));

    assert_eq!(session.key(KeyCode::Char('d')), Handled::Redraw);
    assert_eq!(
        session.app.dialog(),
        Some(&Dialog::Confirm {
            action: Action::DismissBucket {
                bucket: archived,
                name: "old".to_owned()
            }
        })
    );
    assert_eq!(session.key(KeyCode::Char('y')), Handled::Reload);

    assert_eq!(
        session.app.message(),
        Some("Dismissed the archived bucket old.")
    );
    assert!(session.contents().archived.is_empty());
    // The offer is gone from the first screen, and `o` has nothing to list.
    session.key(KeyCode::Up);
    assert!(!session.screen().contains("can be re-attached"));
    session.key(KeyCode::Char('o'));
    assert_eq!(
        session.app.message(),
        Some("No archived bucket of this folder.")
    );
}

#[test]
fn any_other_key_than_y_keeps_the_archived_bucket_on_offer() {
    let mut session = Session::with_archived_bucket();
    session.key(KeyCode::Char('o'));
    session.key(KeyCode::Char('d'));

    assert_eq!(session.key(KeyCode::Char('n')), Handled::Redraw);

    assert_eq!(session.app.dialog(), None);
    assert_eq!(session.contents().archived.len(), 1);
}
