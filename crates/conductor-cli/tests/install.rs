//! Runs the install, the uninstall and the refresh in a home folder that the
//! test makes, and checks every file that they change.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use conductor_cli::install::{
    Action, Environment, Error, LONG_VERSION, PROGRAM_MARKER, colored, plan, refresh,
};
use conductor_core::install::{KeyState, PaneKey, PartState, Report};
use conductor_fixtures::temp::TempDir;

/// The user settings of Claude Code, with a hook of another program.
const SETTINGS: &str = r#"{
  "model": "opus",
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "bash '/home/me/.claude/hooks/herdr-agent-state.sh' session"
          }
        ]
      }
    ]
  }
}
"#;

/// The hooks file of Codex, with a hook of another program.
const CODEX_HOOKS: &str = r#"{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "bash '/home/me/.codex/herdr-agent-state.sh'"
          }
        ]
      }
    ]
  }
}
"#;

const CODEX_CONFIG: &str = "# My settings.\nmodel = \"gpt-6.1-sol\"\n";

/// The configuration of Herdr, with a key of the user.
const HERDR_CONFIG: &str = "[keys]\nprefix = \"ctrl+a\"\n";

/// What the install adds to the configuration of Herdr for the usual key.
const PANE_ENTRY: &str = "\n[[keys.command]]\nkey = \"prefix+shift+c\"\ntype = \"plugin_action\"\n\
command = \"ocdbytes.conductor.toggle\"\ndescription = \"toggle Conductor\"\n";

/// A program that stands for `herdr`. It writes its arguments to the file
/// `herdr.log` next to it. Its `config check` reports the keys `bad`, `used`
/// and `odd` in the words of Herdr, and a problem for a configuration that
/// has the text `old-problem`.
const HERDR: &str = r#"#!/bin/sh
echo "$*" >> "$(dirname "$0")/herdr.log"
[ "$1 $2" = "config check" ] || exit 0
problems=0
if grep -q 'old-problem' "$HERDR_CONFIG_PATH"; then
    echo 'theme: not found'
    problems=1
fi
if grep -q '"bad"' "$HERDR_CONFIG_PATH"; then
    echo 'invalid keybinding: keys.command[0].key = "bad"; disabling binding'
    problems=1
fi
if grep -q '"used"' "$HERDR_CONFIG_PATH"; then
    echo 'used: kept keys.prefix, disabled keys.command[0].key'
    problems=1
fi
if grep -q '"odd"' "$HERDR_CONFIG_PATH"; then
    echo 'unsafe direct keybinding: keys.command[0].key = "odd" would intercept typing'
    problems=1
fi
[ "$problems" = 0 ] && echo 'config: ok' || echo 'config: issues found'
exit "$problems"
"#;

const HERDR_FILE: &str = ".config/herdr/config.toml";

/// A home folder with the settings of both agents, and a plugin folder with
/// a `herdr-conductor` program.
struct Home {
    dir: TempDir,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
        };
        home.write(".claude/settings.json", SETTINGS);
        home.write(".codex/hooks.json", CODEX_HOOKS);
        home.write(".codex/config.toml", CODEX_CONFIG);
        home.write("plugin/herdr-conductor", &program("version 1"));
        home.write(HERDR_FILE, HERDR_CONFIG);
        home.write("bin/herdr", HERDR);
        let mode = fs::Permissions::from_mode(0o755);
        fs::set_permissions(home.path("bin/herdr"), mode).unwrap();
        home
    }

    fn path(&self, file: &str) -> PathBuf {
        self.dir.path().join(file)
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).unwrap()
    }

    /// The process of the program in the plugin folder, in a pane of Herdr.
    fn environment(&self) -> Environment {
        Environment::new(self.dir.path(), self.path("plugin/herdr-conductor"))
            .with_variable("HERDR_BIN_PATH", self.path("bin/herdr"))
    }

    /// How often the install asked Herdr to read its configuration again.
    fn reloads(&self) -> usize {
        fs::read_to_string(self.path("bin/herdr.log"))
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == "server reload-config")
            .count()
    }

    fn install(&self) {
        plan(Action::Install, None, &self.environment())
            .unwrap()
            .apply()
            .unwrap();
    }
}

/// The content of a file that counts as a `herdr-conductor` program.
fn program(version: &str) -> String {
    format!("#!/bin/sh\n# {PROGRAM_MARKER}\n# {version}\n")
}

const INSTALLED: &str = ".local/bin/herdr-conductor";

#[test]
fn install_shows_its_changes_and_makes_them_only_when_applied() {
    let home = Home::new();
    let program_word = home.path(INSTALLED).display().to_string();

    let plan = plan(Action::Install, None, &home.environment()).unwrap();

    assert!(!plan.is_empty());
    let preview = plan.preview();
    let expected = [
        format!(
            "{program_word}\n  + a copy of {}\n",
            home.path("plugin/herdr-conductor").display()
        ),
        format!(
            "{}\n  + hooks.SessionStart: {program_word} hook start --agent claude\n  \
             + hooks.PreToolUse: {program_word} hook tool --agent claude\n  \
             + hooks.Stop: {program_word} hook stop --agent claude\n",
            home.path(".claude/settings.json").display()
        ),
        format!(
            "{}\n  + hooks.SessionStart: {program_word} hook start --agent codex\n",
            home.path(".codex/hooks.json").display()
        ),
        format!(
            "{}\n  + the sandbox may write {}\n",
            home.path(".codex/config.toml").display(),
            home.path(".local/state/herdr-conductor").display()
        ),
        "A settings file is first copied to a file with the ending .conductor.bak.\n".to_owned(),
    ];
    let positions: Vec<usize> = expected
        .iter()
        .map(|part| {
            preview
                .find(part)
                .unwrap_or_else(|| panic!("{part} is missing in:\n{preview}"))
        })
        .collect();
    assert!(positions.is_sorted(), "{preview}");
    assert!(plan.notes().iter().any(|note| note.contains("/hooks")));
    // Nothing is written before `apply`.
    assert_eq!(home.read(".claude/settings.json"), SETTINGS);
    assert!(!home.path(INSTALLED).exists());

    let backups = plan.apply().unwrap();

    assert_eq!(home.read(INSTALLED), program("version 1"));
    let mode = fs::metadata(home.path(INSTALLED))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    let settings = home.read(".claude/settings.json");
    assert!(settings.contains(&format!(
        "\"command\": \"{program_word} hook tool --agent claude\""
    )));
    assert!(settings.contains("herdr-agent-state.sh"));
    assert!(
        home.read(".codex/hooks.json")
            .contains("hook stop --agent codex")
    );
    assert!(home.read(".codex/config.toml").starts_with(CODEX_CONFIG));
    assert!(
        home.read(".codex/config.toml")
            .contains("writable_roots = [")
    );
    // The files from before are kept.
    assert_eq!(backups.len(), 3);
    assert_eq!(home.read(".claude/settings.json.conductor.bak"), SETTINGS);
    assert_eq!(home.read(".codex/hooks.json.conductor.bak"), CODEX_HOOKS);
    assert_eq!(home.read(".codex/config.toml.conductor.bak"), CODEX_CONFIG);
}

#[test]
fn second_install_has_nothing_to_change() {
    let home = Home::new();
    home.install();

    let again = plan(Action::Install, None, &home.environment()).unwrap();

    assert!(again.is_empty());
    assert_eq!(
        again.preview(),
        "Nothing to change: herdr-conductor is installed.\n"
    );
    // The installed copy can run the command too.
    let from_copy = Environment::new(home.dir.path(), home.path(INSTALLED));
    assert!(plan(Action::Install, None, &from_copy).unwrap().is_empty());
}

#[test]
fn uninstall_gives_back_every_file_as_it_was() {
    let home = Home::new();
    home.install();

    let removal = plan(Action::Uninstall, None, &home.environment()).unwrap();
    let preview = removal.preview();
    removal.apply().unwrap();

    assert!(
        preview.contains("  - the hook entries of herdr-conductor\n"),
        "{preview}"
    );
    assert!(preview.contains("  - the sandbox may write "), "{preview}");
    assert!(
        preview.contains("  - the copy of the program\n"),
        "{preview}"
    );
    assert_eq!(home.read(".claude/settings.json"), SETTINGS);
    assert_eq!(home.read(".codex/hooks.json"), CODEX_HOOKS);
    assert_eq!(home.read(".codex/config.toml"), CODEX_CONFIG);
    assert!(!home.path(INSTALLED).exists());
    let again = plan(Action::Uninstall, None, &home.environment()).unwrap();
    assert_eq!(
        again.preview(),
        "Nothing to change: herdr-conductor is not installed.\n"
    );
}

#[test]
fn another_program_at_the_place_of_the_copy_is_never_replaced_or_removed() {
    let home = Home::new();
    home.write(
        INSTALLED,
        "#!/bin/sh\necho the herdr-conductor of another project\n",
    );

    let error = plan(Action::Install, None, &home.environment()).unwrap_err();

    assert!(
        matches!(&error, Error::OtherProgram(path) if *path == home.path(INSTALLED)),
        "{error:?}"
    );
    assert!(error.to_string().contains("is another program"), "{error}");
    assert_eq!(home.read(".claude/settings.json"), SETTINGS);
    // The refresh and the uninstall leave it too.
    assert!(!refresh(&home.environment()).unwrap());
    let uninstall = plan(Action::Uninstall, None, &home.environment()).unwrap();
    assert!(uninstall.is_empty());
    assert!(uninstall.notes()[0].ends_with("is another program and stays."));
    assert!(home.read(INSTALLED).contains("another project"));
}

#[test]
fn agent_without_a_settings_folder_is_left_out() {
    let home = Home::new();
    fs::remove_dir_all(home.path(".codex")).unwrap();

    let plan = plan(Action::Install, None, &home.environment()).unwrap();
    plan.apply().unwrap();

    assert!(
        plan.notes()[0].starts_with("Codex: no settings folder at "),
        "{:?}",
        plan.notes()
    );
    assert!(!plan.notes().iter().any(|note| note.contains("/hooks")));
    assert!(!home.path(".codex").exists());
    assert!(
        home.read(".claude/settings.json")
            .contains("hook start --agent claude")
    );
}

#[test]
fn folders_that_the_environment_names_are_used() {
    let home = Home::new();
    home.write("other/claude/settings.json", "{}\n");
    home.write("other/codex/config.toml", "");
    let environment = home
        .environment()
        .with_variable("CLAUDE_CONFIG_DIR", home.path("other/claude"))
        .with_variable("CODEX_HOME", home.path("other/codex"))
        .with_variable("XDG_STATE_HOME", "/data/state");

    plan(Action::Install, None, &environment)
        .unwrap()
        .apply()
        .unwrap();

    assert!(
        home.read("other/claude/settings.json")
            .contains("hook start --agent claude")
    );
    // A hooks file that is missing is made.
    assert!(
        home.read("other/codex/hooks.json")
            .contains("hook start --agent codex")
    );
    assert_eq!(
        home.read("other/codex/config.toml"),
        "[sandbox_workspace_write]\nwritable_roots = [\"/data/state/herdr-conductor\"]\n"
    );
    // The folders in the home folder are not touched.
    assert_eq!(home.read(".claude/settings.json"), SETTINGS);
    assert_eq!(home.read(".codex/config.toml"), CODEX_CONFIG);
}

#[test]
fn settings_file_that_cannot_be_read_stops_the_install_before_any_change() {
    let home = Home::new();
    home.write(".codex/hooks.json", "{ not json");

    let error = plan(Action::Install, None, &home.environment()).unwrap_err();

    assert!(
        matches!(&error, Error::Settings { path, .. } if *path == home.path(".codex/hooks.json")),
        "{error:?}"
    );
    assert_eq!(home.read(".claude/settings.json"), SETTINGS);
    assert!(!home.path(INSTALLED).exists());
}

#[test]
fn refresh_replaces_only_a_copy_that_differs() {
    let home = Home::new();
    // Not installed: nothing is made.
    assert!(!refresh(&home.environment()).unwrap());
    assert!(!home.path(INSTALLED).exists());

    home.install();
    assert!(!refresh(&home.environment()).unwrap());

    // The plugin was updated.
    home.write("plugin/herdr-conductor", &program("version 2"));
    assert!(refresh(&home.environment()).unwrap());

    assert_eq!(home.read(INSTALLED), program("version 2"));
    let mode = fs::metadata(home.path(INSTALLED))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    assert!(!refresh(&home.environment()).unwrap());
    // No file of the work is left in the folder.
    let names: Vec<_> = fs::read_dir(home.path(".local/bin"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, [Path::new("herdr-conductor").as_os_str()]);
}

#[test]
fn new_settings_file_is_for_the_user_only_and_a_changed_one_keeps_its_permissions() {
    let home = Home::new();
    fs::remove_file(home.path(".codex/hooks.json")).unwrap();
    fs::set_permissions(
        home.path(".claude/settings.json"),
        fs::Permissions::from_mode(0o640),
    )
    .unwrap();

    home.install();

    let mode = |file: &str| fs::metadata(home.path(file)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(".codex/hooks.json"), 0o600);
    assert_eq!(mode(".claude/settings.json"), 0o640);
}

#[test]
fn file_at_the_place_of_a_new_file_is_never_written_through() {
    let home = Home::new();
    home.write("other", "kept");
    let new = format!(".claude/settings.json.conductor-new-{}", std::process::id());
    std::os::unix::fs::symlink(home.path("other"), home.path(&new)).unwrap();

    let applied = plan(Action::Install, None, &home.environment())
        .unwrap()
        .apply();

    assert!(applied.is_err());
    assert_eq!(home.read("other"), "kept");
    assert_eq!(home.read(".claude/settings.json"), SETTINGS);
}

#[test]
fn version_text_of_the_program_has_the_marker() {
    assert!(LONG_VERSION.ends_with(&format!("\n{PROGRAM_MARKER}")));
}

// The key of the pane in the configuration of Herdr.

fn key(text: &str) -> PaneKey {
    text.parse().unwrap()
}

/// The lines of the preview of `plan` about the configuration of Herdr.
fn herdr_lines(home: &Home, preview: &str) -> Option<String> {
    let file = format!("{}\n", home.path(HERDR_FILE).display());
    let rest = &preview[preview.find(&file)? + file.len()..];
    let lines: Vec<&str> = rest
        .lines()
        .take_while(|line| line.starts_with("  "))
        .collect();
    Some(lines.join("\n"))
}

#[test]
fn install_binds_a_key_to_the_pane_and_uninstall_removes_it() {
    let home = Home::new();
    let usual = key(PaneKey::DEFAULT);

    let install = plan(Action::Install, Some(&usual), &home.environment()).unwrap();

    // The preview has the lines that the file gets.
    let added = "  + [[keys.command]]\n  + key = \"prefix+shift+c\"\n  + type = \"plugin_action\"\n  \
                 + command = \"ocdbytes.conductor.toggle\"\n  + description = \"toggle Conductor\"";
    assert_eq!(
        herdr_lines(&home, &install.preview()).as_deref(),
        Some(added)
    );
    assert!(
        install
            .notes()
            .iter()
            .any(|note| note.contains("reload-config"))
    );
    // Nothing is written, and Herdr is not asked to read, before `apply`.
    assert_eq!(home.read(HERDR_FILE), HERDR_CONFIG);
    assert_eq!(home.reloads(), 0);

    let backups = install.apply().unwrap();

    assert_eq!(home.read(HERDR_FILE), format!("{HERDR_CONFIG}{PANE_ENTRY}"));
    assert!(backups.contains(&home.path(".config/herdr/config.toml.conductor.bak")));
    assert_eq!(home.reloads(), 1);
    // A second install has nothing to change, with this key or another.
    for other in [PaneKey::DEFAULT, "prefix+p"] {
        let again = plan(Action::Install, Some(&key(other)), &home.environment()).unwrap();
        assert!(again.is_empty(), "{}", again.preview());
    }

    let uninstall = plan(Action::Uninstall, None, &home.environment()).unwrap();
    assert_eq!(
        herdr_lines(&home, &uninstall.preview()).as_deref(),
        Some("  - the key of the Conductor pane")
    );
    uninstall.apply().unwrap();

    assert_eq!(home.read(HERDR_FILE), HERDR_CONFIG);
    assert_eq!(home.reloads(), 2);
}

#[test]
fn key_that_herdr_does_not_take_is_left_out_with_what_herdr_says() {
    let home = Home::new();

    let install = plan(Action::Install, Some(&key("bad")), &home.environment()).unwrap();

    assert_eq!(herdr_lines(&home, &install.preview()), None);
    let note = "Key not added: bad is not a key that Herdr knows.".to_owned();
    assert!(install.notes().contains(&note), "{:?}", install.notes());
    for (asked, reason) in [
        (
            "used",
            "used is already used for keys.prefix in the configuration of Herdr.",
        ),
        (
            "odd",
            "Herdr does not take odd: unsafe direct keybinding: keys.command[0].key = \"odd\" \
             would intercept typing",
        ),
    ] {
        let install = plan(Action::Install, Some(&key(asked)), &home.environment()).unwrap();
        let note = format!("Key not added: {reason}");
        assert!(install.notes().contains(&note), "{:?}", install.notes());
    }
    // Herdr has no word for a key of one of its own actions.
    let install = plan(Action::Install, Some(&key("prefix+c")), &home.environment()).unwrap();
    assert_eq!(herdr_lines(&home, &install.preview()), None);
    let note = "Key not added: prefix+c is the key of Herdr for new_tab.".to_owned();
    assert!(install.notes().contains(&note), "{:?}", install.notes());
    // The hooks are installed all the same.
    install.apply().unwrap();
    assert_eq!(home.read(HERDR_FILE), HERDR_CONFIG);
    assert_eq!(home.reloads(), 0);
}

#[test]
fn problem_that_the_configuration_had_before_does_not_stop_the_key() {
    let home = Home::new();
    home.write(HERDR_FILE, "# old-problem\n");

    let install = plan(Action::Install, Some(&key("f5")), &home.environment()).unwrap();

    assert!(herdr_lines(&home, &install.preview()).is_some());
}

#[test]
fn key_is_left_out_without_herdr_or_its_folder_and_never_without_being_asked() {
    let home = Home::new();
    let usual = key(PaneKey::DEFAULT);
    let about_herdr = |notes: &[String]| -> Vec<String> {
        let herdr = |note: &&String| note.contains("Herdr") || note.contains("Key");
        notes.iter().filter(herdr).cloned().collect()
    };

    // No key is asked for.
    let install = plan(Action::Install, None, &home.environment()).unwrap();
    assert_eq!(herdr_lines(&home, &install.preview()), None);
    assert_eq!(about_herdr(&install.notes()), [] as [String; 0]);

    // Herdr cannot be run.
    let lost = home
        .environment()
        .with_variable("HERDR_BIN_PATH", home.path("bin/no-herdr"));
    let install = plan(Action::Install, Some(&usual), &lost).unwrap();
    assert_eq!(herdr_lines(&home, &install.preview()), None);
    assert_eq!(
        about_herdr(&install.notes()),
        ["Key not added: Herdr could not be run to check prefix+shift+c."]
    );

    // Herdr has no configuration folder.
    let elsewhere = home.path("empty/herdr/config.toml");
    let moved = home
        .environment()
        .with_variable("HERDR_CONFIG_PATH", &elsewhere);
    let install = plan(Action::Install, Some(&usual), &moved).unwrap();
    assert_eq!(
        about_herdr(&install.notes()),
        [format!(
            "Key not added: Herdr has no folder for {}.",
            elsewhere.display()
        )]
    );
    assert!(!elsewhere.exists());
}

#[test]
fn pane_that_has_a_key_keeps_it_and_the_configuration_can_be_elsewhere() {
    let home = Home::new();
    let config = format!(
        "{HERDR_CONFIG}{}",
        PANE_ENTRY.replace("prefix+shift+c", "f5")
    );
    home.write("xdg/herdr/config.toml", &config);
    let moved = home
        .environment()
        .with_variable("XDG_CONFIG_HOME", home.path("xdg"));

    let install = plan(Action::Install, Some(&key(PaneKey::DEFAULT)), &moved).unwrap();

    let file = home.path("xdg/herdr/config.toml").display().to_string();
    let note = format!("Key kept: f5, from {file}.");
    assert!(install.notes().contains(&note), "{:?}", install.notes());
    install.apply().unwrap();
    assert_eq!(home.read("xdg/herdr/config.toml"), config);
    assert_eq!(home.read(HERDR_FILE), HERDR_CONFIG);
}

#[test]
fn text_for_a_terminal_has_what_is_added_in_green_and_a_refusal_in_red() {
    let text = "/home/me/.claude/settings.json\n  + hooks.Stop: x\n  - old\n\nplain\n\
                Key not added: f5 is not a key that Herdr knows.\nDone.\n";

    assert_eq!(
        colored(text),
        "\u{1b}[1m/home/me/.claude/settings.json\u{1b}[0m\n\u{1b}[32m  + hooks.Stop: x\u{1b}[0m\n\
         \u{1b}[31m  - old\u{1b}[0m\n\nplain\n\
         \u{1b}[31mKey not added: f5 is not a key that Herdr knows.\u{1b}[0m\n\
         \u{1b}[32mDone.\u{1b}[0m\n"
    );
}

// The report for a program.

#[test]
fn report_has_the_parts_with_their_files_and_the_key() {
    let home = Home::new();
    let usual = key(PaneKey::DEFAULT);
    let install = plan(Action::Install, Some(&usual), &home.environment()).unwrap();

    let planned = install.report(false);

    assert!(!planned.is_done);
    let parts: Vec<(&str, Vec<&str>)> = planned
        .parts
        .iter()
        .map(|part| {
            let summaries = part
                .files
                .iter()
                .map(|file| file.summary.as_str())
                .collect();
            (part.name.as_str(), summaries)
        })
        .collect();
    assert_eq!(
        parts,
        [
            ("Program", vec!["add the program"]),
            ("Claude Code", vec!["add 3 hooks"]),
            ("Codex", vec!["add 3 hooks", "add 1 writable folder"]),
        ]
    );
    // A file has its path and the lines of the preview.
    let claude = &planned.parts[1].files[0];
    assert_eq!(
        claude.path,
        home.path(".claude/settings.json").display().to_string()
    );
    assert_eq!(claude.lines.len(), 3);
    assert!(claude.lines[2].ends_with("hook stop --agent claude"));
    // Only the agent that has a step for the user says so.
    assert_eq!(planned.parts[1].state, PartState::Ready);
    assert!(matches!(
        &planned.parts[2].state,
        PartState::Todo(step) if step.contains("/hooks")
    ));
    assert_eq!(planned.key, KeyState::Added("prefix+shift+c".to_owned()));
    let key_file = planned.files().last().unwrap();
    assert_eq!(key_file.summary, "add 1 key");
    assert_eq!(key_file.lines[0], "[[keys.command]]");
    // What the command prints is read back as the same report.
    assert_eq!(planned.to_string().parse::<Report>().unwrap(), planned);

    install.apply().unwrap();

    let done = install.report(true);
    assert!(done.is_done);
    let summaries: Vec<&str> = done.files().map(|file| file.summary.as_str()).collect();
    assert_eq!(
        summaries,
        [
            "the program added",
            "3 hooks added",
            "3 hooks added",
            "1 writable folder added",
            "1 key added"
        ]
    );
    // A second install changes no file, and the pane keeps its key.
    let again = plan(Action::Install, Some(&usual), &home.environment())
        .unwrap()
        .report(false);
    assert!(again.is_empty());
    assert!(matches!(
        again.key,
        KeyState::Kept { key, .. } if key == "prefix+shift+c"
    ));
}

#[test]
fn report_says_which_agent_is_left_out_and_why() {
    let home = Home::new();
    fs::remove_dir_all(home.path(".codex")).unwrap();

    let report = plan(Action::Install, None, &home.environment())
        .unwrap()
        .report(false);

    let codex = &report.parts[2];
    assert_eq!(codex.name, "Codex");
    assert!(codex.files.is_empty());
    assert!(matches!(
        &codex.state,
        PartState::LeftOut(reason) if reason.starts_with("no settings folder at ")
    ));
    // No key was asked for.
    assert_eq!(report.key, KeyState::NoKey);
    assert_eq!(report.files().count(), 2);
}

#[test]
fn refused_key_comes_with_keys_that_herdr_takes() {
    let home = Home::new();
    let free_for = |asked: &str, environment: &Environment| -> Vec<String> {
        let install = plan(Action::Install, Some(&key(asked)), environment).unwrap();
        match install.report(false).key {
            KeyState::Refused { free, .. } => free.clone(),
            other => panic!("{asked} is not refused: {other:?}"),
        }
    };

    assert_eq!(
        free_for("bad", &home.environment()),
        ["prefix+shift+c", "prefix+y", "prefix+u"]
    );
    // The configuration as it is was checked once, then each of the 4 keys.
    let checks = home
        .read("bin/herdr.log")
        .lines()
        .filter(|line| *line == "config check")
        .count();
    assert_eq!(checks, 5);
    // Without Herdr no key can be checked, so none is offered.
    let lost = home
        .environment()
        .with_variable("HERDR_BIN_PATH", home.path("bin/no-herdr"));
    assert_eq!(free_for("prefix+c", &lost), [] as [String; 0]);
}
