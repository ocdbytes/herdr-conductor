//! Checks the rules for a new entry, one test for each rule.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use conductor_core::agent::AgentKind;
use conductor_core::claim::ClaimTime;
use conductor_core::entry::{
    Entry, EntryError, EntryId, EntryKind, Field, NewEntry, Scope, ScopeError, sort_for_list,
    title_lines,
};
use conductor_core::id::{PaneId, SessionId};
use conductor_core::member::{Member, MemberIds};
use conductor_core::repository::{RepoFile, Repository};
use conductor_core::time::Timestamp;

/// The fields of an entry, as an agent gives them.
#[derive(Clone, Copy)]
struct Fields<'a> {
    kind: EntryKind,
    title: &'a str,
    statement: &'a str,
    scope: &'a [&'a str],
    reason: Option<&'a str>,
    doc_path: Option<&'a str>,
}

/// A finding that passes every check.
const FINDING: Fields<'static> = Fields {
    kind: EntryKind::Finding,
    title: "integration tests need a flag",
    statement: "cargo test --features slow; without it 14 tests are skipped",
    scope: &["*"],
    reason: None,
    doc_path: None,
};

fn check(fields: Fields<'_>) -> Result<NewEntry, EntryError> {
    NewEntry::new(
        fields.kind,
        fields.title,
        fields.statement,
        Scope::new(fields.scope).unwrap(),
        fields.reason,
        fields.doc_path.map(Path::new),
    )
}

// Kinds.

#[test]
fn each_kind_has_the_name_that_an_agent_writes() {
    for (name, kind) in [
        ("decision", EntryKind::Decision),
        ("finding", EntryKind::Finding),
        ("claim", EntryKind::Claim),
        ("open", EntryKind::Open),
        ("doc", EntryKind::Doc),
    ] {
        assert_eq!(name.parse::<EntryKind>().unwrap(), kind);
        assert_eq!(kind.as_str(), name);
        assert_eq!(kind.to_string(), name);
    }
}

#[test]
fn unknown_kind_is_refused_with_the_list_of_kinds() {
    let error = "note".parse::<EntryKind>().unwrap_err();

    assert_eq!(
        error.to_string(),
        "unknown entry kind `note`; the kinds are `decision`, `finding`, `claim`, `open` and `doc`"
    );
}

// Scope.

#[test]
fn scope_keeps_its_patterns_without_the_spaces_around_them() {
    let scope = Scope::new([" src/parser/* ", "docs/grammar.md"]).unwrap();

    assert_eq!(scope.patterns(), ["src/parser/*", "docs/grammar.md"]);
    assert!(!scope.is_whole_bucket());
}

#[test]
fn star_alone_is_the_whole_bucket() {
    assert!(Scope::new(["*"]).unwrap().is_whole_bucket());
    assert_eq!(Scope::whole_bucket(), Scope::new(["*"]).unwrap());
    assert_eq!(Scope::whole_bucket().patterns(), ["*"]);
}

#[test]
fn scope_without_a_pattern_is_refused() {
    assert_eq!(Scope::new([] as [&str; 0]), Err(ScopeError::Empty));
}

#[test]
fn scope_with_too_many_patterns_is_refused() {
    let most = vec!["src/a.rs"; Scope::MAX_PATTERNS];
    assert!(Scope::new(&most).is_ok());

    let too_many = vec!["src/a.rs"; Scope::MAX_PATTERNS + 1];
    assert_eq!(Scope::new(&too_many), Err(ScopeError::TooManyPatterns));
}

#[test]
fn empty_pattern_is_refused() {
    assert_eq!(
        Scope::new(["src/a.rs", "  "]),
        Err(ScopeError::EmptyPattern)
    );
}

#[test]
fn pattern_that_is_too_long_is_refused() {
    let longest = "a".repeat(Scope::MAX_PATTERN_CHARS);
    assert!(Scope::new([&longest]).is_ok());

    let too_long = "a".repeat(Scope::MAX_PATTERN_CHARS + 1);
    assert_eq!(Scope::new([&too_long]), Err(ScopeError::PatternTooLong));
}

#[test]
fn pattern_with_a_control_character_is_refused() {
    assert_eq!(Scope::new(["src/a\nb.rs"]), Err(ScopeError::ControlChar));
}

#[test]
fn star_next_to_other_patterns_is_refused() {
    assert_eq!(
        Scope::new(["*", "src/a.rs"]),
        Err(ScopeError::StarWithPaths)
    );
    // A star inside a pattern is no whole bucket.
    assert!(Scope::new(["src/*", "docs/*"]).is_ok());
}

// The fields that every entry has.

#[test]
fn entry_keeps_its_fields_without_the_spaces_around_them() {
    let entry = check(Fields {
        title: "  integration tests need a flag ",
        statement: "\n cargo test --features slow \n",
        reason: Some(" found while running CI "),
        ..FINDING
    })
    .unwrap();

    assert_eq!(entry.kind(), EntryKind::Finding);
    assert_eq!(entry.title(), "integration tests need a flag");
    assert_eq!(entry.statement(), "cargo test --features slow");
    assert_eq!(entry.reason(), Some("found while running CI"));
    assert!(entry.scope().is_whole_bucket());
    assert_eq!(entry.doc_path(), None);
}

#[test]
fn empty_title_and_empty_statement_are_refused() {
    assert_eq!(
        check(Fields {
            title: "  ",
            ..FINDING
        }),
        Err(EntryError::Empty(Field::Title))
    );
    assert_eq!(
        check(Fields {
            statement: "",
            ..FINDING
        }),
        Err(EntryError::Empty(Field::Statement))
    );
}

#[test]
fn title_is_one_line_of_at_most_eighty_characters() {
    let longest = "é".repeat(NewEntry::MAX_TITLE_CHARS);
    assert!(
        check(Fields {
            title: &longest,
            ..FINDING
        })
        .is_ok()
    );

    let too_long = "a".repeat(NewEntry::MAX_TITLE_CHARS + 1);
    assert_eq!(
        check(Fields {
            title: &too_long,
            ..FINDING
        }),
        Err(EntryError::TooLong {
            field: Field::Title,
            max: 80
        })
    );
    assert_eq!(
        check(Fields {
            title: "two\nlines",
            ..FINDING
        }),
        Err(EntryError::ControlChar(Field::Title))
    );
}

#[test]
fn statement_is_at_most_five_hundred_characters() {
    let longest = "a".repeat(NewEntry::MAX_STATEMENT_CHARS);
    assert!(
        check(Fields {
            statement: &longest,
            ..FINDING
        })
        .is_ok()
    );

    let too_long = "a".repeat(NewEntry::MAX_STATEMENT_CHARS + 1);
    assert_eq!(
        check(Fields {
            statement: &too_long,
            ..FINDING
        }),
        Err(EntryError::TooLong {
            field: Field::Statement,
            max: 500
        })
    );
}

#[test]
fn statement_can_have_line_breaks_and_tabs_and_no_other_control_character() {
    let entry = check(Fields {
        statement: "fn parse(s: &str) -> Ast\n\tnever panics",
        ..FINDING
    })
    .unwrap();
    assert_eq!(
        entry.statement(),
        "fn parse(s: &str) -> Ast\n\tnever panics"
    );

    assert_eq!(
        check(Fields {
            statement: "bell\u{7}",
            ..FINDING
        }),
        Err(EntryError::ControlChar(Field::Statement))
    );
}

#[test]
fn reason_is_one_line_of_at_most_two_hundred_characters() {
    let longest = "a".repeat(NewEntry::MAX_REASON_CHARS);
    assert!(
        check(Fields {
            reason: Some(&longest),
            ..FINDING
        })
        .is_ok()
    );

    let too_long = "a".repeat(NewEntry::MAX_REASON_CHARS + 1);
    assert_eq!(
        check(Fields {
            reason: Some(&too_long),
            ..FINDING
        }),
        Err(EntryError::TooLong {
            field: Field::Reason,
            max: 200
        })
    );
    assert_eq!(
        check(Fields {
            reason: Some("two\nlines"),
            ..FINDING
        }),
        Err(EntryError::ControlChar(Field::Reason))
    );
    assert_eq!(
        check(Fields {
            reason: Some(" "),
            ..FINDING
        }),
        Err(EntryError::Empty(Field::Reason))
    );
}

// The rules of each kind.

#[test]
fn decision_needs_a_reason() {
    let decision = Fields {
        kind: EntryKind::Decision,
        scope: &["src/parser/*"],
        ..FINDING
    };
    assert_eq!(check(decision), Err(EntryError::MissingReason));

    let entry = check(Fields {
        reason: Some("callers need the error position"),
        ..decision
    })
    .unwrap();
    assert_eq!(entry.reason(), Some("callers need the error position"));
}

#[test]
fn statement_of_a_decision_can_be_a_thousand_characters() {
    let decision = Fields {
        kind: EntryKind::Decision,
        reason: Some("callers need the error position"),
        ..FINDING
    };
    let longest = "a".repeat(NewEntry::MAX_DECISION_STATEMENT_CHARS);
    assert!(
        check(Fields {
            statement: &longest,
            ..decision
        })
        .is_ok()
    );

    let too_long = "a".repeat(NewEntry::MAX_DECISION_STATEMENT_CHARS + 1);
    assert_eq!(
        check(Fields {
            statement: &too_long,
            ..decision
        }),
        Err(EntryError::TooLong {
            field: Field::Statement,
            max: 1000
        })
    );
}

#[test]
fn claim_needs_paths_as_its_scope() {
    let claim = Fields {
        kind: EntryKind::Claim,
        title: "rewriting the lexer",
        statement: "token type changes",
        ..FINDING
    };
    assert_eq!(check(claim), Err(EntryError::ClaimOfWholeBucket));

    assert!(
        check(Fields {
            scope: &["src/parser/lex.rs"],
            ..claim
        })
        .is_ok()
    );
}

#[test]
fn doc_entry_needs_the_absolute_path_of_its_document() {
    let doc = Fields {
        kind: EntryKind::Doc,
        title: "migration plan",
        statement: "steps and order",
        ..FINDING
    };
    assert_eq!(check(doc), Err(EntryError::MissingDocPath));
    assert_eq!(
        check(Fields {
            doc_path: Some("docs/plan.md"),
            ..doc
        }),
        Err(EntryError::DocPathNotAbsolute)
    );

    let entry = check(Fields {
        doc_path: Some("/repo/docs/plan.md"),
        ..doc
    })
    .unwrap();
    assert_eq!(entry.doc_path(), Some("/repo/docs/plan.md"));
}

#[test]
fn document_path_that_is_no_utf8_is_refused() {
    let path = Path::new(OsStr::from_bytes(b"/repo/\xff.md"));

    let entry = NewEntry::new(
        EntryKind::Doc,
        "migration plan",
        "steps and order",
        Scope::whole_bucket(),
        None,
        Some(path),
    );

    assert_eq!(entry, Err(EntryError::DocPathNotUtf8));
}

#[test]
fn only_a_doc_entry_can_have_a_document_path() {
    for kind in [
        EntryKind::Decision,
        EntryKind::Finding,
        EntryKind::Claim,
        EntryKind::Open,
    ] {
        let fields = Fields {
            kind,
            scope: &["src/a.rs"],
            reason: Some("a reason"),
            doc_path: Some("/repo/docs/plan.md"),
            ..FINDING
        };
        assert_eq!(check(fields), Err(EntryError::DocPathNotAllowed), "{kind}");
    }
}

#[test]
fn open_entry_needs_only_the_common_fields() {
    let entry = check(Fields {
        kind: EntryKind::Open,
        title: "who owns the token type?",
        statement: "lexer and parser both define Token",
        ..FINDING
    })
    .unwrap();

    assert_eq!(entry.kind(), EntryKind::Open);
    assert_eq!(entry.reason(), None);
}

// What the user reads.

#[test]
fn each_rejection_says_what_is_wrong() {
    for (error, message) in [
        (EntryError::Empty(Field::Title), "the title is empty"),
        (
            EntryError::TooLong {
                field: Field::Statement,
                max: 500,
            },
            "the statement is longer than 500 characters",
        ),
        (
            EntryError::ControlChar(Field::Reason),
            "the reason must be one line without control characters",
        ),
        (
            EntryError::ControlChar(Field::Statement),
            "the statement has a control character other than a line break or a tab",
        ),
        (EntryError::MissingReason, "a decision needs a reason"),
        (
            EntryError::ClaimOfWholeBucket,
            "a claim needs paths as its scope, not the whole bucket",
        ),
        (EntryError::TimeNotAllowed, "only a claim can have a time"),
        (
            EntryError::MissingDocPath,
            "a doc entry needs the path of its document",
        ),
        (
            EntryError::DocPathNotAllowed,
            "only a doc entry can have a document path",
        ),
        (
            EntryError::DocPathNotAbsolute,
            "the document path is not absolute",
        ),
    ] {
        assert_eq!(error.to_string(), message);
    }
    assert_eq!(
        ScopeError::StarWithPaths.to_string(),
        "`*` is the whole bucket and cannot stand next to other patterns"
    );
}

#[test]
fn scope_is_stored_as_a_json_array() {
    let scope = Scope::new(["src/parser/*", "a \"quoted\" name.md"]).unwrap();

    assert_eq!(
        scope.to_json(),
        r#"["src/parser/*","a \"quoted\" name.md"]"#
    );
    assert_eq!(Scope::whole_bucket().to_json(), r#"["*"]"#);
}

#[test]
fn stored_scope_is_read_back_as_its_patterns() {
    // A quote and a backslash need an escape in JSON.
    let scope = Scope::new([r#"src/a "b"/*"#, r"docs\notes.md"]).unwrap();

    assert_eq!(
        Scope::patterns_from_json(&scope.to_json()).unwrap(),
        scope.patterns()
    );
}

#[test]
fn text_that_is_no_json_array_of_strings_is_no_stored_scope() {
    for text in ["", "src/*", r#"{"a": 1}"#, "[1, 2]", r#"["a", null]"#] {
        assert_eq!(
            Scope::patterns_from_json(text),
            Err(ScopeError::NotJson),
            "{text:?}"
        );
    }
}

#[test]
fn entry_id_is_shown_as_its_number() {
    let id = EntryId::from_row_id(12);

    assert_eq!(id.as_row_id(), 12);
    assert_eq!(id.to_string(), "12");
}

#[test]
fn list_has_the_kinds_that_bind_first_and_the_newest_first_inside_a_kind() {
    let entry = |id, kind| {
        Entry::new(
            EntryId::from_row_id(id),
            kind,
            "t",
            "s",
            vec![],
            Timestamp::from_unix_millis(1),
        )
    };
    let mut entries = vec![
        entry(1, EntryKind::Doc),
        entry(2, EntryKind::Finding),
        entry(3, EntryKind::Decision),
        entry(4, EntryKind::Open),
        entry(5, EntryKind::Claim),
        entry(6, EntryKind::Decision),
    ];

    sort_for_list(&mut entries);

    let order: Vec<(i64, EntryKind)> = entries
        .iter()
        .map(|entry| (entry.id.as_row_id(), entry.kind))
        .collect();
    assert_eq!(
        order,
        [
            (6, EntryKind::Decision),
            (3, EntryKind::Decision),
            (5, EntryKind::Claim),
            (4, EntryKind::Open),
            (2, EntryKind::Finding),
            (1, EntryKind::Doc),
        ]
    );
}

#[test]
fn kind_is_padded_to_the_width_of_the_format() {
    assert_eq!(format!("{:<8}|", EntryKind::Open), "open    |");
    assert_eq!(format!("{}|", EntryKind::Open), "open|");
}

#[test]
fn author_is_named_by_its_pane_and_kind() {
    let entry = || {
        Entry::new(
            EntryId::from_row_id(1),
            EntryKind::Finding,
            "t",
            "s",
            vec![],
            Timestamp::from_unix_millis(1),
        )
    };
    let member = |pane: Option<&str>, kind| {
        let pane = pane.map(|id| PaneId::new(id).unwrap());
        let session = Some(SessionId::new("a").unwrap());
        Member::new(
            MemberIds::new(pane, None, session),
            kind,
            Timestamp::from_unix_millis(0),
        )
    };

    let with_pane = Entry {
        author: Some(member(Some("w1:p1"), AgentKind::Claude)),
        ..entry()
    };
    // The pane of this member was closed.
    let gone = Entry {
        author: Some(member(None, AgentKind::Codex)),
        ..entry()
    };

    assert_eq!(with_pane.author_label(), "w1:p1 (claude)");
    assert_eq!(gone.author_label(), "no pane (codex)");
    assert_eq!(entry().author_label(), "the user");
}

/// Tells whether an entry with the scope `scope` covers `file`.
fn covers(scope: &[&str], file: &str) -> bool {
    Entry::new(
        EntryId::from_row_id(1),
        EntryKind::Finding,
        "t",
        "s",
        scope.iter().map(|pattern| (*pattern).to_owned()).collect(),
        Timestamp::from_unix_millis(1),
    )
    .covers(&repo_file(file))
}

/// Returns the file `path` of a repository.
fn repo_file(path: &str) -> RepoFile {
    let root = Path::new("/repo");
    Repository::new(root).file(&root.join(path)).unwrap()
}

#[test]
fn entry_covers_the_file_that_its_scope_names() {
    assert!(covers(&["src/parser/lex.rs"], "src/parser/lex.rs"));
    assert!(!covers(&["src/parser/lex.rs"], "src/parser/lex.rs.bak"));
    assert!(!covers(&["src/parser/lex.rs"], "other/src/parser/lex.rs"));
    // One pattern of several is enough.
    assert!(covers(&["docs/a.md", "src/main.rs"], "src/main.rs"));
}

#[test]
fn star_in_a_pattern_stands_for_any_text_also_across_folders() {
    assert!(covers(&["src/*"], "src/parser/lex.rs"));
    assert!(covers(&["src/*.rs"], "src/parser/lex.rs"));
    assert!(covers(&["*/lex.rs"], "src/parser/lex.rs"));
    assert!(covers(&["src/*/le*.rs"], "src/parser/lex.rs"));
    assert!(!covers(&["src/*.rs"], "src/parser/lex.py"));
    assert!(!covers(&["src/*"], "source/lex.rs"));
    // Each part of the pattern needs its own text.
    assert!(!covers(&["ab*b"], "ab"));
    assert!(covers(&["ab*b"], "abb"));
}

#[test]
fn folder_in_a_scope_covers_the_files_below_it() {
    assert!(covers(&["src/parser"], "src/parser/lex.rs"));
    assert!(covers(&["src/parser/"], "src/parser/deep/lex.rs"));
    assert!(!covers(&["src/parser"], "src/parser2/lex.rs"));
    assert!(!covers(&["src/parser"], "src/pars"));
}

#[test]
fn only_the_star_is_special_in_a_pattern() {
    // In SQLite `GLOB`, `[id]` is a character set and `?` is any character.
    assert!(covers(&["app/[id]/page.tsx"], "app/[id]/page.tsx"));
    assert!(!covers(&["app/[id]/page.tsx"], "app/i/page.tsx"));
    assert!(!covers(&["a?c"], "abc"));
}

#[test]
fn entry_for_the_whole_bucket_covers_no_file() {
    assert!(!covers(&["*"], "src/parser/lex.rs"));
}

// An entry and its files when the root changes.

/// Returns a finding that was written in the repository with the root
/// `root`, for the scope `pattern`.
fn written_in(root: &str, pattern: &str) -> Entry {
    Entry {
        root: root.to_owned(),
        ..Entry::new(
            EntryId::from_row_id(1),
            EntryKind::Finding,
            "t",
            "s",
            vec![pattern.to_owned()],
            Timestamp::from_unix_millis(1),
        )
    }
}

/// Returns the file `path` as it is named in the repository with the root
/// `root`.
fn file_in(root: &str, path: &str) -> RepoFile {
    Repository::new(Path::new(root))
        .file(Path::new(path))
        .unwrap()
}

const LEXER: &str = "/home/me/project/src/parser/lex.rs";

#[test]
fn entry_from_before_the_project_was_a_repository_still_covers_its_files() {
    // Without a repository, the pattern is a full path.
    let entry = written_in("/", "home/me/project/src/parser/*");

    // `git init` in the project: the file is named from the project now.
    assert!(entry.covers(&file_in("/home/me/project", LEXER)));
    // A file with that name from its root, in another project.
    let other = file_in("/home/me/other", "/home/me/other/src/parser/lex.rs");
    assert!(!entry.covers(&other));
}

#[test]
fn entry_of_a_repository_still_covers_its_files_when_the_repository_is_gone() {
    let entry = written_in("/home/me/project", "src/parser/*");
    assert_eq!(entry.root, "/home/me/project");

    // `.git` was removed: the file is named by its full path.
    assert!(entry.covers(&file_in("/", LEXER)));
    assert!(!entry.covers(&file_in("/", "/home/me/other/src/parser/lex.rs")));
}

#[test]
fn entry_still_covers_its_files_when_a_folder_above_becomes_the_root() {
    let entry = written_in("/home/me/project", "src/parser/*");

    // The file is named `project/src/parser/lex.rs` from the new root.
    assert!(entry.covers(&file_in("/home/me", LEXER)));
}

#[test]
fn entry_covers_the_same_file_in_another_checkout_of_the_repository() {
    let entry = written_in("/home/me/project", "src/parser/*");

    // A Git worktree has another root and the same names from it.
    let in_worktree = file_in("/home/me/worktree", "/home/me/worktree/src/parser/lex.rs");
    assert!(entry.covers(&in_worktree));
}

#[test]
fn entry_id_is_read_from_the_number_that_an_agent_types() {
    assert_eq!("12".parse(), Ok(EntryId::from_row_id(12)));
    for text in ["", "twelve", "1.5", "12 "] {
        assert!(text.parse::<EntryId>().is_err(), "{text:?}");
    }
}

// The texts of an entry.

/// Returns a decision with the ID 3 and a reason.
fn decision() -> Entry {
    Entry {
        reason: Some("callers need the error position".to_owned()),
        ..Entry::new(
            EntryId::from_row_id(3),
            EntryKind::Decision,
            "parse() returns Result",
            "fn parse(s: &str) -> Result<Ast, ParseError>",
            vec!["src/parser/*".to_owned(), "docs/grammar.md".to_owned()],
            Timestamp::from_unix_millis(10),
        )
    }
}

#[test]
fn full_text_is_the_id_and_the_kind_and_then_the_fields() {
    let entry = decision();

    assert_eq!(
        entry.full_text(),
        "entry 3: decision\n\
         title: parse() returns Result\n\
         scope: src/parser/*, docs/grammar.md\n\
         reason: callers need the error position\n\
         by: the user\n\
         \n\
         fn parse(s: &str) -> Result<Ast, ParseError>\n"
    );
}

#[test]
fn full_text_says_that_the_entry_is_closed() {
    let entry = Entry {
        is_closed: true,
        replaced_by: Some(EntryId::from_row_id(9)),
        ..decision()
    };

    let text = entry.full_text();

    assert!(
        text.contains("\nby: the user\nstatus: closed, replaced by entry 9\n"),
        "{text}"
    );
}

#[test]
fn names_of_the_columns_are_in_line_with_the_title_lines() {
    let finding = Entry::new(
        EntryId::from_row_id(14),
        EntryKind::Finding,
        "tests need a flag",
        "the statement",
        vec!["*".to_owned()],
        Timestamp::from_unix_millis(10),
    );
    let entries = [decision(), finding];

    assert_eq!(
        title_lines(&entries),
        [
            "   3  decision  parse() returns Result  src/parser/*, docs/grammar.md",
            "  14  finding   tests need a flag       *",
        ]
    );
}

#[test]
fn only_a_claim_has_a_time_after_which_it_ends() {
    let new = |kind| {
        let scope = Scope::new(["src/*"]).unwrap();
        NewEntry::new(kind, "title", "statement", scope, None, None).unwrap()
    };
    let short: ClaimTime = "45m".parse().unwrap();

    let claim = new(EntryKind::Claim);
    assert_eq!(claim.lifetime(), Some(ClaimTime::DEFAULT));
    assert_eq!(claim.lasting(short).unwrap().lifetime(), Some(short));

    let finding = new(EntryKind::Finding);
    assert_eq!(finding.lifetime(), None);
    assert_eq!(finding.lasting(short), Err(EntryError::TimeNotAllowed));
}
