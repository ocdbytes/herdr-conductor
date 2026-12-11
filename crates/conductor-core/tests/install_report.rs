//! Checks the JSON form of the report of `herdr-conductor install --report`.

use conductor_core::install::{FileChange, KeyState, Part, PartState, Report};

/// Returns the lines `lines` as a file gets them.
fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

/// Returns the report of an install that is not made yet: the program, an
/// agent that needs the user afterwards, an agent that is left out, and the
/// key of the pane.
fn planned() -> Report {
    let hooks = FileChange::new(
        "/home/me/.agent/hooks.json",
        "add 2 hooks",
        lines(&["hooks.Start: run start", "hooks.Stop: run stop"]),
    );
    Report {
        is_done: false,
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
                files: vec![hooks],
                state: PartState::Todo("Trust the hooks.".to_owned()),
                ..Part::new("First agent")
            },
            Part {
                state: PartState::LeftOut("no settings folder at /x".to_owned()),
                ..Part::new("Second agent")
            },
        ],
        key: KeyState::Added("prefix+shift+c".to_owned()),
        key_file: Some(FileChange::new(
            "/home/me/.config/herdr/config.toml",
            "add 1 key",
            lines(&["[[keys.command]]", "key = \"prefix+shift+c\""]),
        )),
        notes: vec!["Run the reload if the key does not work.".to_owned()],
    }
}

#[test]
fn report_is_written_as_one_line_of_json() {
    let report = Report {
        parts: vec![Part {
            files: vec![FileChange::new("/x", "2 hooks added", lines(&["a"]))],
            state: PartState::Todo("Trust the hooks.".to_owned()),
            ..Part::new("An agent")
        }],
        key: KeyState::Kept {
            key: "f5".to_owned(),
            file: "/c".to_owned(),
        },
        ..Report::new(true)
    };

    assert_eq!(
        report.to_string(),
        r#"{"is_done":true,"parts":[{"name":"An agent","files":[{"path":"/x","summary":"2 hooks added","lines":["a"]}],"state":{"todo":"Trust the hooks."}}],"key":{"kept":{"key":"f5","file":"/c"}},"key_file":null,"notes":[]}"#
    );
}

#[test]
fn report_that_was_written_is_read_back() {
    let refused = Report {
        parts: vec![Part::new("Program")],
        key: KeyState::Refused {
            reason: "prefix+c is the key of Herdr for new_tab.".to_owned(),
            free: lines(&["prefix+shift+c", "f5"]),
        },
        ..Report::new(true)
    };

    for report in [planned(), refused, Report::new(true)] {
        // The command ends the line, which a reader has to take.
        let printed = format!("{report}\n");
        assert_eq!(printed.parse::<Report>().unwrap(), report);
    }
}

#[test]
fn report_lists_its_files_and_is_empty_without_one() {
    let report = planned();
    let paths: Vec<&str> = report.files().map(|file| file.path.as_str()).collect();

    assert_eq!(
        paths,
        [
            "/home/me/.local/bin/herdr-conductor",
            "/home/me/.agent/hooks.json",
            "/home/me/.config/herdr/config.toml"
        ]
    );
    assert!(!report.is_empty());
    // A part without a file and a refused key change nothing.
    let nothing = Report {
        parts: vec![Part::new("Program")],
        key: KeyState::Refused {
            reason: "taken".to_owned(),
            free: Vec::new(),
        },
        ..Report::new(false)
    };
    assert!(nothing.is_empty());
}

#[test]
fn text_that_is_no_report_is_refused() {
    for text in [
        "",
        "herdr-conductor: install: cannot read the file\n",
        // A report, and then what the command wrote about an error.
        "{\"is_done\":true,\"parts\":[],\"key\":\"no_key\",\"key_file\":null,\"notes\":[]}\nfailed\n",
    ] {
        assert!(text.parse::<Report>().is_err(), "{text}");
    }
}
