//! Runs the pre-tool hook against a database in a temporary folder.

use std::fs;
use std::path::{Path, PathBuf};

use conductor_cli::hook::{self, Invocation};
use conductor_core::agent::AgentKind;
use conductor_core::entry::{EntryKind, NewEntry, Scope};
use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::Caller;
use conductor_core::repository::Repository;
use conductor_core::time::Timestamp;
use conductor_fixtures::db::{TempDatabase, add_member};
use conductor_fixtures::herdr::MockClient;
use conductor_fixtures::temp::TempDir;
use conductor_herdr::{Pane, Workspace};

/// A repository and a database with one bucket of the members `a` and `b`.
struct Fixture {
    db: TempDatabase,
    repo: PathBuf,
    /// Time of the next call of the hook. Each call is one later.
    now: i64,
    _dir: TempDir,
}

/// What uses a tool: a session in a pane, or a subagent of it.
#[derive(Clone, Copy)]
struct Who {
    session: &'static str,
    pane: &'static str,
    subagent: Option<&'static str>,
}

const A: Who = Who {
    session: "a",
    pane: "w1:p1",
    subagent: None,
};
const B: Who = Who {
    session: "b",
    pane: "w1:p2",
    subagent: None,
};

impl Fixture {
    fn new() -> Self {
        let mut fixture = Self::just_added();
        // Both contexts start at time 5, before the tests write entries at 10.
        for session in ["a", "b"] {
            let session = SessionId::new(session).unwrap();
            let started = fixture
                .db
                .database_mut()
                .start_context(
                    &Caller::new(Some(&session), None),
                    Timestamp::from_unix_millis(5),
                )
                .unwrap();
            assert!(started);
        }
        fixture
    }

    /// Returns the fixture with two members for which no hook has run yet.
    fn just_added() -> Self {
        let dir = TempDir::new().unwrap();
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let mut db = TempDatabase::new().unwrap();
        add_member(db.database_mut(), "w1", "main", "w1:p1", "a").unwrap();
        add_member(db.database_mut(), "w1", "main", "w1:p2", "b").unwrap();
        Self {
            db,
            repo,
            now: 100,
            _dir: dir,
        }
    }

    /// Writes a decision for `scope` at time 10, as the session `session`.
    fn write(&mut self, session: &str, title: &str, scope: &str) {
        self.write_scope(session, title, Scope::new([scope]).unwrap());
    }

    /// Writes a decision as [`Fixture::write`] does, for a scope that has
    /// its root.
    fn write_scope(&mut self, session: &str, title: &str, scope: Scope) {
        let session = SessionId::new(session).unwrap();
        let decision = NewEntry::new(
            EntryKind::Decision,
            title,
            "the contract",
            scope,
            Some("the reason"),
            None,
        )
        .unwrap();
        self.db
            .database_mut()
            .write_entry(
                &Caller::new(Some(&session), None),
                &decision,
                None,
                Timestamp::from_unix_millis(10),
            )
            .unwrap();
    }

    /// Runs the hook for `who` using `tool` on `file` of the repository.
    fn tool(&mut self, who: Who, tool: &str, file: &str) -> Option<String> {
        let file = self.repo.join(file);
        self.tool_at(who, tool, &file)
    }

    /// Runs the hook as [`Fixture::tool`] does, for a file anywhere.
    fn tool_at(&mut self, who: Who, tool: &str, file: &Path) -> Option<String> {
        let subagent = who
            .subagent
            .map(|id| format!(r#""agent_id":"{id}","#))
            .unwrap_or_default();
        let input = format!(
            r#"{{"session_id":"{}",{subagent}"cwd":"{}","hook_event_name":"PreToolUse",
                "tool_name":"{tool}","tool_input":{{"file_path":"{}","command":"ls"}}}}"#,
            who.session,
            self.repo.display(),
            file.display()
        );
        let pane = PaneId::new(who.pane).unwrap();
        let invocation =
            Invocation::new(&pane, AgentKind::Claude, Path::new("/opt/herdr-conductor"));
        self.now += 1;
        hook::tool(
            &input,
            &invocation,
            self.db.database_mut(),
            Timestamp::from_unix_millis(self.now),
        )
        .unwrap()
    }

    /// Runs the hook for `who` as a Codex agent that applies a patch to
    /// `files`, which are relative to the repository.
    fn patch(&mut self, who: Who, files: &[&str]) -> Option<String> {
        // In JSON, a line break of the patch is `\n`.
        let hunks: String = files
            .iter()
            .map(|file| format!(r"*** Update File: {file}\n@@\n-old\n+new\n"))
            .collect();
        let input = format!(
            r#"{{"session_id":"{}","cwd":"{}","hook_event_name":"PreToolUse",
                "tool_name":"apply_patch",
                "tool_input":{{"command":"*** Begin Patch\n{hunks}*** End Patch"}}}}"#,
            who.session,
            self.repo.display(),
        );
        let pane = PaneId::new(who.pane).unwrap();
        let invocation =
            Invocation::new(&pane, AgentKind::Codex, Path::new("/opt/herdr-conductor"));
        self.now += 1;
        hook::tool(
            &input,
            &invocation,
            self.db.database_mut(),
            Timestamp::from_unix_millis(self.now),
        )
        .unwrap()
    }

    /// Starts a new session `session` in the pane of `who`, as `/clear` does.
    fn clear(&mut self, who: Who, session: &str) {
        let workspace = HerdrWorkspaceId::new("w1").unwrap();
        let pane = |id: &str| {
            Pane::new(
                PaneId::new(id).unwrap(),
                TerminalId::new(format!("term-of-{id}")).unwrap(),
                workspace.clone(),
            )
        };
        let herdr = MockClient::new()
            .with_pane(pane("w1:p1"))
            .with_pane(pane("w1:p2"))
            .with_workspace(Workspace::new(workspace.clone(), "my project"));
        let input = format!(r#"{{"session_id":"{session}","cwd":"/repo","source":"clear"}}"#);
        let pane = PaneId::new(who.pane).unwrap();
        let invocation =
            Invocation::new(&pane, AgentKind::Claude, Path::new("/opt/herdr-conductor"));
        self.now += 1;
        hook::start(
            &input,
            &invocation,
            &herdr,
            self.db.database_mut(),
            Timestamp::from_unix_millis(self.now),
        )
        .unwrap();
    }

    /// Returns the entries that were given in full, as the log has them.
    fn deliveries(&self) -> Vec<String> {
        self.logged("pushed")
    }

    /// Returns the title lines that were given, as the log has them.
    fn titles(&self) -> Vec<String> {
        self.logged("title")
    }

    fn logged(&self, form: &str) -> Vec<String> {
        self.db
            .rows(&format!(
                "SELECT member_id, entry_id, form, at, ifnull(context, 'none')
                 FROM delivery WHERE form = '{form}' ORDER BY rowid"
            ))
            .unwrap()
    }
}

/// How the text about new entries for the whole bucket starts.
const NEWS: &str = "[conductor] Your bucket has new entries for all its members. ";

/// How the text about the entries that cover a file starts.
const COVER: &str = "[conductor] Entries of your bucket cover ";

/// Asserts that `answer` lets the tool run and has each of `texts`.
#[track_caller]
fn assert_informs(answer: Option<&str>, texts: &[&str]) {
    let answer = answer.expect("the hook prints an answer");
    assert!(
        answer.contains(r#""additionalContext":"[conductor] "#),
        "{answer}"
    );
    assert!(answer.contains(COVER), "{answer}");
    assert!(!answer.contains("permissionDecision"), "{answer}");
    for text in texts {
        assert!(answer.contains(text), "{text} is missing in {answer}");
    }
}

/// Asserts that `answer` stops the tool and has each of `texts`.
#[track_caller]
fn assert_denies(answer: Option<&str>, texts: &[&str]) {
    let answer = answer.expect("the hook prints an answer");
    assert!(
        answer.contains(r#""permissionDecision":"deny""#),
        "{answer}"
    );
    assert!(
        answer.contains(r#""permissionDecisionReason":"[conductor] This call was stopped once. "#),
        "{answer}"
    );
    for text in texts {
        assert!(answer.contains(text), "{text} is missing in {answer}");
    }
}

const LEXER: &str = "src/parser/lex.rs";

#[test]
fn read_of_a_covered_file_runs_and_brings_the_entry_once() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    let first = fixture.tool(B, "Read", LEXER);
    let second = fixture.tool(B, "Read", LEXER);

    assert_informs(
        first.as_deref(),
        &[
            "cover src/parser/lex.rs. ",
            r"entry 1: decision\ntitle: parse() returns Result\nscope: src/parser/*\n",
            r"by: w1:p1 (claude)\n\nthe contract\n",
            "`/opt/herdr-conductor write <kind> --replaces <id> ...`",
        ],
    );
    assert_eq!(second, None);
    assert_eq!(fixture.deliveries(), ["2|1|pushed|101|none"]);
}

#[test]
fn change_of_a_covered_file_is_stopped_once_with_the_entry_as_the_reason() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    for tool in ["Edit", "Write"] {
        let mut fixture = Fixture::new();
        fixture.write("a", "parse() returns Result", "src/parser/*");

        let first = fixture.tool(B, tool, LEXER);
        let second = fixture.tool(B, tool, LEXER);

        assert_denies(first.as_deref(), &[r"entry 1: decision\n"]);
        assert_eq!(second, None);
        assert_eq!(fixture.deliveries(), ["2|1|pushed|101|none"]);
    }
}

#[test]
fn change_after_a_read_is_not_stopped() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    assert_informs(fixture.tool(B, "Read", LEXER).as_deref(), &[]);

    assert_eq!(fixture.tool(B, "Edit", LEXER), None);
    assert_eq!(fixture.tool(B, "Write", "src/parser/ast.rs"), None);
}

#[test]
fn entry_that_is_written_after_the_read_stops_the_next_change() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");
    fixture.tool(B, "Read", LEXER);

    fixture.write("a", "tokens are borrowed", "src/parser/lex.rs");
    let answer = fixture.tool(B, "Edit", LEXER);

    assert_denies(
        answer.as_deref(),
        &[r"entry 2: decision\ntitle: tokens are borrowed\n"],
    );
    assert!(!answer.unwrap().contains("entry 1"));
}

#[test]
fn subagent_gets_the_entry_in_its_own_context() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");
    let subagent = Who {
        subagent: Some("agent-7"),
        ..B
    };

    assert_denies(fixture.tool(subagent, "Edit", LEXER).as_deref(), &[]);
    assert_eq!(fixture.tool(subagent, "Edit", LEXER), None);
    // The conversation that started it has not read the entry.
    assert_informs(fixture.tool(B, "Read", LEXER).as_deref(), &[]);

    assert_eq!(
        fixture.deliveries(),
        ["2|1|pushed|101|agent-7", "2|1|pushed|103|none"]
    );
}

#[test]
fn new_session_start_makes_the_entries_new_again() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");
    fixture.tool(B, "Read", LEXER);
    assert_eq!(fixture.tool(B, "Read", LEXER), None);

    fixture.clear(B, "b2");
    let cleared = Who { session: "b2", ..B };

    assert_informs(fixture.tool(cleared, "Read", LEXER).as_deref(), &[]);
    assert_eq!(fixture.tool(cleared, "Read", LEXER), None);
}

#[test]
fn member_gets_its_own_entry_only_after_it_has_lost_its_context() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    // It wrote the entry in this conversation.
    assert_eq!(fixture.tool(A, "Edit", LEXER), None);

    fixture.clear(A, "a2");
    let cleared = Who { session: "a2", ..A };
    assert_denies(
        fixture.tool(cleared, "Edit", LEXER).as_deref(),
        &[r"by: w1:p1 (claude)\n"],
    );
}

#[test]
fn tool_without_a_file_and_file_that_no_entry_covers_do_nothing() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    assert_eq!(fixture.tool(B, "Bash", LEXER), None);
    assert_eq!(fixture.tool(B, "Grep", LEXER), None);
    assert_eq!(fixture.tool(B, "Read", "README.md"), None);
    assert_eq!(fixture.tool(B, "Edit", "src/main.rs"), None);
    assert_eq!(fixture.deliveries().len(), 0);
}

#[test]
fn agent_that_is_no_member_gets_nothing() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");
    let stranger = Who {
        session: "stranger",
        pane: "w1:p9",
        subagent: None,
    };

    assert_eq!(fixture.tool(stranger, "Edit", LEXER), None);
    assert_eq!(fixture.deliveries().len(), 0);
}

#[test]
fn file_is_matched_by_its_path_from_the_root_of_its_repository() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");
    // A Git worktree: a second checkout whose `.git` is a file.
    let worktree = fixture.repo.with_file_name("worktree");
    fs::create_dir_all(&worktree).unwrap();
    fs::write(worktree.join(".git"), "gitdir: ../repo/.git/worktrees/w").unwrap();

    let other = fixture.tool_at(B, "Read", &worktree.join(LEXER));
    assert_informs(other.as_deref(), &["cover src/parser/lex.rs. "]);
    // The same path below another folder of the repository is not covered.
    let nested = fixture.repo.join("crates/x").join(LEXER);
    assert_eq!(fixture.tool_at(B, "Edit", &nested), None);
    // `..` in a path is resolved first.
    let subagent = Who {
        subagent: Some("agent-1"),
        ..B
    };
    let dotted = fixture.repo.join("docs/../src/parser/lex.rs");
    assert_informs(fixture.tool_at(subagent, "Read", &dotted).as_deref(), &[]);
}

#[test]
fn file_of_a_project_without_a_repository_is_matched_by_its_full_path() {
    let mut fixture = Fixture::new();
    // A project folder with no `.git` in it or above it.
    let project = fixture.repo.with_file_name("plain");
    // The scope as `herdr-conductor write` stores `src/parser/*` typed there.
    let scope = Repository::containing(&project, |_| false)
        .scope(["src/parser/*"], &project)
        .unwrap();
    fixture.write("a", "parse() returns Result", &scope.patterns()[0]);

    let covered = fixture.tool_at(B, "Read", &project.join(LEXER));
    // A file with the same name in another folder is not covered.
    let other = fixture.tool_at(B, "Read", &project.join("docs/lex.rs"));

    assert_informs(covered.as_deref(), &["/plain/src/parser/lex.rs. "]);
    assert_eq!(other, None);
}

#[test]
fn entries_are_still_given_after_the_project_becomes_a_repository_and_after_it_stops() {
    let mut fixture = Fixture::new();
    let project = fixture.repo.with_file_name("plain");
    let lexer = project.join(LEXER);
    let typed_in_the_project =
        |repository: Repository| repository.scope(["src/parser/*"], &project).unwrap();

    // Written while the project has no `.git`.
    let before = typed_in_the_project(Repository::containing(&project, |_| false));
    fixture.write_scope("a", "written before", before);

    // `git init`, and a second entry for the same files.
    fs::create_dir_all(project.join(".git")).unwrap();
    let after = typed_in_the_project(Repository::new(&project));
    fixture.write_scope("a", "written after", after);
    let in_repository = fixture.tool_at(B, "Read", &lexer);

    // `.git` is removed again. A subagent has not read the entries yet.
    fs::remove_dir(project.join(".git")).unwrap();
    let subagent = Who {
        subagent: Some("agent-7"),
        ..B
    };
    let without_repository = fixture.tool_at(subagent, "Read", &lexer);

    for answer in [in_repository, without_repository] {
        assert_informs(
            answer.as_deref(),
            &["title: written before", "title: written after"],
        );
    }
}

// Entries for the whole bucket.

#[test]
fn any_tool_brings_the_title_of_a_new_entry_for_the_whole_bucket_once() {
    let mut fixture = Fixture::new();
    fixture.write("a", "integration tests need a flag", "*");

    let first = fixture.tool(B, "Bash", LEXER).unwrap();
    let second = fixture.tool(B, "Bash", LEXER);

    assert!(
        first.contains(&format!(r#""additionalContext":"{NEWS}"#)),
        "{first}"
    );
    assert!(
        first.contains(
            r"`/opt/herdr-conductor get <id>`.\n   1  decision  integration tests need a flag  *\n"
        ),
        "{first}"
    );
    assert!(!first.contains("permissionDecision"), "{first}");
    assert_eq!(second, None);
    assert_eq!(fixture.titles(), ["2|1|title|101|none"]);
    assert_eq!(fixture.deliveries().len(), 0);
}

#[test]
fn read_of_a_covered_file_brings_the_titles_and_the_entries_in_one_answer() {
    let mut fixture = Fixture::new();
    fixture.write("a", "integration tests need a flag", "*");
    fixture.write("a", "parse() returns Result", "src/parser/*");

    let answer = fixture.tool(B, "Read", LEXER).unwrap();

    let news = answer.find(NEWS).unwrap();
    let title = answer
        .find("   1  decision  integration tests need a flag")
        .unwrap();
    let cover = answer.find(COVER).unwrap();
    let entry = answer
        .find(r"entry 2: decision\ntitle: parse() returns Result")
        .unwrap();
    assert!(news < title && title < cover && cover < entry, "{answer}");
    // The entry for the file is no news for the whole bucket.
    assert!(!answer.contains("   2  decision"), "{answer}");
    assert_eq!(fixture.titles(), ["2|1|title|101|none"]);
    assert_eq!(fixture.deliveries(), ["2|2|pushed|101|none"]);
    assert_eq!(fixture.tool(B, "Read", LEXER), None);
}

#[test]
fn change_that_is_stopped_leaves_the_titles_for_the_next_call() {
    let mut fixture = Fixture::new();
    fixture.write("a", "integration tests need a flag", "*");
    fixture.write("a", "parse() returns Result", "src/parser/*");

    let stopped = fixture.tool(B, "Edit", LEXER);
    let repeated = fixture.tool(B, "Edit", LEXER).unwrap();

    assert_denies(stopped.as_deref(), &[r"entry 2: decision\n"]);
    assert!(!stopped.unwrap().contains("new entries for all"));
    assert!(
        repeated.contains(&format!(r#""additionalContext":"{NEWS}"#)),
        "{repeated}"
    );
    assert!(!repeated.contains("permissionDecision"), "{repeated}");
    assert_eq!(fixture.titles(), ["2|1|title|102|none"]);
}

#[test]
fn title_that_the_agent_has_seen_at_its_session_start_is_not_news() {
    let mut fixture = Fixture::new();
    fixture.write("a", "integration tests need a flag", "*");

    fixture.clear(B, "b2");
    let cleared = Who { session: "b2", ..B };
    assert_eq!(fixture.tool(cleared, "Bash", LEXER), None);

    fixture.write("a", "the build needs node 22", "*");
    let answer = fixture.tool(cleared, "Bash", LEXER).unwrap();
    assert!(
        answer.contains("   2  decision  the build needs node 22  *"),
        "{answer}"
    );
    assert!(!answer.contains("integration tests"), "{answer}");
}

#[test]
fn author_is_not_told_about_its_own_entry_but_its_subagent_is() {
    let mut fixture = Fixture::new();
    fixture.write("a", "integration tests need a flag", "*");
    let subagent = Who {
        subagent: Some("agent-7"),
        ..A
    };

    assert_eq!(fixture.tool(A, "Bash", LEXER), None);

    let answer = fixture.tool(subagent, "Bash", LEXER).unwrap();
    assert!(answer.contains(NEWS), "{answer}");
    assert_eq!(fixture.tool(subagent, "Bash", LEXER), None);
    assert_eq!(fixture.titles(), ["1|1|title|102|agent-7"]);
}

// A member that the user added in the pane.

/// How the text of a session start begins for the member in `w1:p2`.
const BRIEFING: &str =
    r#"[conductor] You are w1:p2 (claude) in the bucket \"main\", with 1 other agent. "#;

#[test]
fn member_that_was_added_in_the_pane_gets_the_session_start_text_at_its_first_tool_call() {
    let mut fixture = Fixture::just_added();
    fixture.write("a", "integration tests need a flag", "*");
    fixture.write("a", "parse() returns Result", "src/parser/*");

    let first = fixture.tool(B, "Bash", LEXER).unwrap();
    let second = fixture.tool(B, "Bash", LEXER);

    assert!(
        first.contains(&format!(r#""additionalContext":"{BRIEFING}"#)),
        "{first}"
    );
    assert!(
        first.contains("`/opt/herdr-conductor write <kind> "),
        "{first}"
    );
    // The text lists all open entries, so there is no other news.
    assert!(
        first.contains(concat!(
            r"Open entries:\n   2  decision  parse() returns Result         src/parser/*\n",
            r#"   1  decision  integration tests need a flag  *\n""#
        )),
        "{first}"
    );
    assert!(!first.contains(NEWS), "{first}");
    assert_eq!(second, None);
    assert_eq!(
        fixture.titles(),
        ["2|2|title|101|none", "2|1|title|101|none"]
    );
    // The context of the member started at that call.
    assert_eq!(
        fixture
            .db
            .rows("SELECT id, context_at FROM member")
            .unwrap(),
        ["1|0", "2|101"]
    );
}

#[test]
fn first_tool_call_that_reads_a_covered_file_gets_the_text_and_then_the_entries() {
    let mut fixture = Fixture::just_added();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    let answer = fixture.tool(B, "Read", LEXER).unwrap();

    let briefing = answer.find(BRIEFING).unwrap();
    let cover = answer.find(COVER).unwrap();
    let entry = answer
        .find(r"entry 1: decision\ntitle: parse() returns Result")
        .unwrap();
    assert!(briefing < cover && cover < entry, "{answer}");
    assert!(!answer.contains("permissionDecision"), "{answer}");
    assert_eq!(fixture.deliveries(), ["2|1|pushed|101|none"]);
    assert_eq!(fixture.tool(B, "Edit", LEXER), None);
}

#[test]
fn first_tool_call_that_changes_a_covered_file_is_stopped_and_gets_the_text_too() {
    let mut fixture = Fixture::just_added();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    let stopped = fixture.tool(B, "Edit", LEXER);
    let repeated = fixture.tool(B, "Edit", LEXER);

    assert_denies(stopped.as_deref(), &[r"entry 1: decision\n", BRIEFING]);
    let stopped = stopped.unwrap();
    assert!(stopped.find("entry 1: decision").unwrap() < stopped.find(BRIEFING).unwrap());
    // The member has both now.
    assert_eq!(repeated, None);
}

#[test]
fn subagent_does_not_take_the_text_of_its_member() {
    let mut fixture = Fixture::just_added();
    fixture.write("a", "integration tests need a flag", "*");
    let subagent = Who {
        subagent: Some("agent-7"),
        ..B
    };

    // The subagent gets the news of the bucket, as every context does.
    let side = fixture.tool(subagent, "Bash", LEXER).unwrap();
    assert!(side.contains(NEWS) && !side.contains(BRIEFING), "{side}");

    let main = fixture.tool(B, "Bash", LEXER).unwrap();
    assert!(main.contains(BRIEFING), "{main}");
}

#[test]
fn member_that_has_had_a_session_start_gets_no_second_text() {
    let mut fixture = Fixture::just_added();

    // The hook of the session start gives the text.
    fixture.clear(B, "b2");
    let cleared = Who { session: "b2", ..B };

    assert_eq!(fixture.tool(cleared, "Bash", LEXER), None);
}

// A patch of a Codex agent, which can change several files.

#[test]
fn patch_is_stopped_once_with_the_entries_of_all_its_files() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");
    fixture.write("a", "the grammar is in one file", "docs/*");
    fixture.write("a", "tests run with a flag", "tests/*");
    let files = [LEXER, "docs/grammar.md", "src/main.rs"];

    let first = fixture.patch(B, &files);
    let second = fixture.patch(B, &files);

    assert_denies(
        first.as_deref(),
        &[
            // The file that nothing covers is not named.
            "Entries of your bucket cover src/parser/lex.rs, docs/grammar.md, and",
            r"entry 1: decision\ntitle: parse() returns Result\n",
            r"entry 2: decision\ntitle: the grammar is in one file\n",
        ],
    );
    assert!(!first.unwrap().contains("entry 3"));
    // The agent has read the entries, so the same patch runs.
    assert_eq!(second, None);
    assert_eq!(
        fixture.deliveries(),
        ["2|1|pushed|101|none", "2|2|pushed|101|none"]
    );
}

#[test]
fn patch_of_files_that_nothing_covers_runs() {
    let mut fixture = Fixture::new();
    fixture.write("a", "parse() returns Result", "src/parser/*");

    assert_eq!(fixture.patch(B, &["src/main.rs", "README.md"]), None);
    assert!(fixture.deliveries().is_empty());
}
