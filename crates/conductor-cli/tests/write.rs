//! Runs the write command against a database in a temporary folder.

use std::fs;
use std::path::PathBuf;

use clap::Parser;
use conductor_cli::write::{self, Error, WriteArgs};
use conductor_core::entry::{EntryError, EntryId};
use conductor_core::id::SessionId;
use conductor_core::member::Caller;
use conductor_core::time::Timestamp;
use conductor_fixtures::db::{TempDatabase, add_member};
use conductor_fixtures::temp::TempDir;

/// Reads the arguments of `herdr-conductor write` as the binary does.
#[derive(Parser)]
struct Probe {
    #[command(flatten)]
    args: WriteArgs,
}

/// A repository with `src/parser`, and a bucket with the member `a`.
struct Fixture {
    db: TempDatabase,
    repo: PathBuf,
    _dir: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(repo.join("src/parser")).unwrap();

        let mut db = TempDatabase::new().unwrap();
        add_member(db.database_mut(), "w1", "backend", "w1:p1", "a").unwrap();
        Self {
            db,
            repo,
            _dir: dir,
        }
    }

    /// Runs `herdr-conductor write` at time 50, as the session `session`.
    fn write_as(
        &mut self,
        session: &str,
        folder: &str,
        arguments: &[&str],
    ) -> Result<EntryId, Error> {
        let probe = Probe::try_parse_from(["write"].iter().chain(arguments)).unwrap();
        let session = SessionId::new(session).unwrap();
        write::run(
            &probe.args,
            &Caller::new(Some(&session), None),
            &self.repo.join(folder),
            self.db.database_mut(),
            Timestamp::from_unix_millis(50),
        )
    }

    /// Runs the command as the member, in the folder `src/parser`.
    fn write(&mut self, arguments: &[&str]) -> Result<EntryId, Error> {
        self.write_as("a", "src/parser", arguments)
    }

    fn rows(&self, sql: &str) -> Vec<String> {
        self.db.rows(sql).unwrap()
    }
}

/// A finding for the whole bucket, with the title `title`.
fn finding(title: &str) -> [&str; 6] {
    [
        "finding",
        "--title",
        title,
        "--scope",
        "*",
        "the tests need --features slow",
    ]
}

fn message(error: &Error) -> String {
    conductor_core::error::describe(error)
}

#[test]
fn entry_is_stored_and_its_id_is_returned() {
    let mut fixture = Fixture::new();

    let id = fixture
        .write(&[
            "decision",
            "--title",
            "parse() returns Result",
            "--scope",
            "*",
            "--reason",
            "callers need the error position",
            "fn parse(s: &str) -> Result<Ast, ParseError>",
        ])
        .unwrap();

    assert_eq!(id, EntryId::from_row_id(1));
    assert_eq!(
        fixture.rows("SELECT kind, title, statement, reason, scope, created_at FROM entry"),
        [concat!(
            "decision|parse() returns Result|fn parse(s: &str) -> Result<Ast, ParseError>|",
            r#"callers need the error position|["*"]|50"#
        )]
    );
}

#[test]
fn scope_paths_are_stored_relative_to_the_root_of_the_repository() {
    let mut fixture = Fixture::new();

    // The command runs in `src/parser`.
    fixture
        .write(&[
            "finding", "--title", "t", "--scope", "lex.rs", "--scope", "../ast/*", "text",
        ])
        .unwrap();

    assert_eq!(
        fixture.rows("SELECT scope FROM entry"),
        [r#"["src/parser/lex.rs","src/ast/*"]"#]
    );
    // The entry has the root that these paths are named from.
    assert_eq!(
        fixture.rows("SELECT root FROM entry"),
        [fixture.repo.display().to_string()]
    );
}

#[test]
fn scope_in_a_folder_without_a_repository_is_stored_as_the_full_path() {
    let mut fixture = Fixture::new();
    fs::remove_dir(fixture.repo.join(".git")).unwrap();

    // The command runs in `src/parser`.
    fixture
        .write(&["finding", "--title", "t", "--scope", "lex.rs", "text"])
        .unwrap();

    // The full path, from the root of the file system.
    let full = fixture.repo.join("src/parser/lex.rs");
    let full = full.strip_prefix("/").unwrap().display();
    assert_eq!(
        fixture.rows("SELECT scope FROM entry"),
        [format!(r#"["{full}"]"#)]
    );
}

#[test]
fn scope_outside_the_repository_is_refused() {
    let mut fixture = Fixture::new();

    let error = fixture
        .write(&["finding", "--title", "t", "--scope", "/etc/hosts", "text"])
        .unwrap_err();

    assert!(matches!(error, Error::Scope { .. }), "{error:?}");
    assert_eq!(
        message(&error),
        format!(
            "the scope is not valid for the repository at {}: a pattern of the scope is outside \
             the root of the repository",
            fixture.repo.display()
        )
    );
    assert_eq!(fixture.rows("SELECT id FROM entry").len(), 0);
}

#[test]
fn doc_entry_gets_the_absolute_path_of_its_document() {
    let mut fixture = Fixture::new();
    fs::create_dir(fixture.repo.join("docs")).unwrap();
    fs::write(fixture.repo.join("docs/plan.md"), "plan").unwrap();

    fixture
        .write(&[
            "doc",
            "--title",
            "migration plan",
            "--scope",
            "*",
            "--path",
            "../../docs/plan.md",
            "steps and order",
        ])
        .unwrap();

    assert_eq!(
        fixture.rows("SELECT doc_path FROM entry"),
        [fixture.repo.join("docs/plan.md").display().to_string()]
    );
}

#[test]
fn doc_entry_for_a_file_that_does_not_exist_is_refused() {
    let mut fixture = Fixture::new();

    let error = fixture
        .write(&[
            "doc",
            "--title",
            "plan",
            "--scope",
            "*",
            "--path",
            "missing.md",
            "text",
        ])
        .unwrap_err();

    assert_eq!(
        message(&error),
        format!(
            "there is no file at {}",
            fixture.repo.join("src/parser/missing.md").display()
        )
    );
    assert_eq!(fixture.rows("SELECT id FROM entry").len(), 0);
}

#[test]
fn entry_that_breaks_a_rule_is_refused_with_the_rule() {
    let mut fixture = Fixture::new();

    let error = fixture
        .write(&["decision", "--title", "t", "--scope", "*", "text"])
        .unwrap_err();

    assert!(
        matches!(error, Error::Entry(EntryError::MissingReason)),
        "{error:?}"
    );
    assert_eq!(
        message(&error),
        "the entry is not valid: a decision needs a reason"
    );
}

#[test]
fn claim_is_stored_with_its_time_or_with_the_usual_one() {
    let mut fixture = Fixture::new();
    let claim = ["claim", "--title", "t", "--scope", "lex.rs", "text"];

    fixture.write(&claim).unwrap();
    fixture
        .write(&[&claim[..], &["--for", "45m"]].concat())
        .unwrap();

    // The command runs at time 50.
    assert_eq!(
        fixture.rows("SELECT kind, scope, expires_at FROM entry ORDER BY id"),
        [
            format!("claim|[\"src/parser/lex.rs\"]|{}", 50 + 4 * 60 * 60_000),
            format!("claim|[\"src/parser/lex.rs\"]|{}", 50 + 45 * 60_000),
        ]
    );
}

#[test]
fn time_of_a_claim_outside_the_limits_is_refused_with_the_limit() {
    let parse = |time: &str| {
        let arguments = [
            "write", "claim", "--title", "t", "--scope", "lex.rs", "--for", time, "x",
        ];
        match Probe::try_parse_from(arguments) {
            Ok(_) => panic!("{time} is accepted"),
            Err(error) => error.to_string(),
        }
    };

    assert!(parse("13h").contains("a claim lasts at most 12 hours"));
    assert!(parse("5m").contains("a claim lasts at least 10 minutes"));
    assert!(parse("2d").contains("such as 45m or 2h, from 10 minutes to 12 hours"));
}

#[test]
fn time_for_an_entry_that_is_no_claim_is_refused() {
    let mut fixture = Fixture::new();

    let error = fixture
        .write(&[
            "finding", "--title", "t", "--scope", "*", "--for", "45m", "text",
        ])
        .unwrap_err();

    assert!(
        matches!(error, Error::Entry(EntryError::TimeNotAllowed)),
        "{error:?}"
    );
    assert_eq!(
        message(&error),
        "the entry is not valid: only a claim can have a time"
    );
    assert_eq!(fixture.rows("SELECT id FROM entry").len(), 0);
}

#[test]
fn agent_that_is_no_member_is_refused() {
    let mut fixture = Fixture::new();

    let error = fixture
        .write_as("stranger", "src/parser", &finding("t"))
        .unwrap_err();

    assert_eq!(message(&error), "this agent is not in a bucket");
    assert_eq!(fixture.rows("SELECT id FROM entry").len(), 0);
}

#[test]
fn replacement_closes_the_older_entry() {
    let mut fixture = Fixture::new();
    fixture.write(&finding("first")).unwrap();

    let mut arguments = finding("corrected").to_vec();
    arguments.extend(["--replaces", "1"]);
    let id = fixture.write(&arguments).unwrap();

    assert_eq!(id, EntryId::from_row_id(2));
    assert_eq!(
        fixture.rows("SELECT id, title, replaces, closed_at FROM entry ORDER BY id"),
        ["1|first|NULL|50", "2|corrected|1|NULL"]
    );
}

#[test]
fn entry_that_cannot_be_replaced_is_named_in_the_message() {
    let mut fixture = Fixture::new();
    fixture.write(&finding("first")).unwrap();
    let mut second = finding("second").to_vec();
    second.extend(["--replaces", "1"]);
    fixture.write(&second).unwrap();

    // Entry 1 is closed now, and entry 99 does not exist.
    let mut again = finding("third").to_vec();
    again.extend(["--replaces", "1"]);
    assert_eq!(
        message(&fixture.write(&again).unwrap_err()),
        "entry 1 is closed already"
    );
    let mut unknown = finding("third").to_vec();
    unknown.extend(["--replaces", "99"]);
    assert_eq!(
        message(&fixture.write(&unknown).unwrap_err()),
        "entry 99 is not in the bucket of this agent"
    );
    assert_eq!(fixture.rows("SELECT id FROM entry").len(), 2);
}

#[test]
fn scope_is_required() {
    assert!(Probe::try_parse_from(["write", "finding", "--title", "t", "text"]).is_err());
}
