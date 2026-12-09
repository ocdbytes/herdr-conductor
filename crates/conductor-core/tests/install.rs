//! Checks the changes that `herdr-conductor install` and `herdr-conductor uninstall`
//! make to the text of a settings file.

use std::path::Path;

use conductor_core::agent::{AgentKind, HOOKS, Harness};
use conductor_core::install::{
    PaneKey, PaneKeyError, SettingsError, herdr_action, pane_key, with_hooks, with_pane_key,
    without_hooks, without_pane_key,
};

const PROGRAM: &str = "/home/me/.local/bin/herdr-conductor";

fn claude() -> &'static dyn Harness {
    AgentKind::Claude.harness()
}

fn codex() -> &'static dyn Harness {
    AgentKind::Codex.harness()
}

/// Adds the hooks of Claude Code that run `program` to `text`.
fn install(text: &str, program: &str) -> String {
    with_hooks(text, &HOOKS, AgentKind::Claude, program).unwrap()
}

/// Removes the hooks of Claude Code from `text`.
fn uninstall(text: &str) -> String {
    without_hooks(text, &HOOKS, AgentKind::Claude).unwrap()
}

/// A settings file as Claude Code writes it, with a hook of another program
/// and with settings that are no hooks.
const SETTINGS: &str = r#"{
  "model": "opus",
  "permissions": {
    "allow": [
      "Bash(ls:*)"
    ]
  },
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
    ],
    "PostToolUse": [
      {
        "matcher": "Edit",
        "hooks": [
          {
            "type": "command",
            "command": "/home/me/bin/format.sh"
          }
        ]
      }
    ]
  },
  "theme": "dark"
}
"#;

// Hooks, in the JSON form of both agents.

#[test]
fn hooks_are_added_to_a_file_that_does_not_exist() {
    let entry = |command: &str| {
        format!(
            r#"      {{
        "hooks": [
          {{
            "type": "command",
            "command": "/home/me/.local/bin/herdr-conductor hook {command} --agent claude",
            "timeout": 10
          }}
        ]
      }}"#
        )
    };

    assert_eq!(
        install("", PROGRAM),
        format!(
            "{{\n  \"hooks\": {{\n    \"SessionStart\": [\n{}\n    ],\n    \"PreToolUse\": [\n{}\n    ],\n    \
             \"Stop\": [\n{}\n    ]\n  }}\n}}\n",
            entry("start"),
            entry("tool"),
            entry("stop")
        )
    );
}

#[test]
fn entries_of_others_stay_as_they_are_and_where_they_are() {
    let installed = install(SETTINGS, PROGRAM);

    // The hook of the other program is still the first one of its event.
    let foreign = "\"command\": \"bash '/home/me/.claude/hooks/herdr-agent-state.sh' session\"";
    let ours = "\"command\": \"/home/me/.local/bin/herdr-conductor hook start --agent claude\"";
    assert!(installed.find(foreign).unwrap() < installed.find(ours).unwrap());
    assert!(installed.contains("\"command\": \"/home/me/bin/format.sh\""));
    assert!(installed.contains("hook tool --agent claude"));
    assert!(installed.contains("hook stop --agent claude"));
    // Every line of the file from before is still there, in its order.
    let mut rest = installed.as_str();
    for line in SETTINGS.lines() {
        // The last entry of a list gets a comma when one is added after it.
        let line = line.trim_end_matches(',');
        let at = rest
            .find(line)
            .unwrap_or_else(|| panic!("{line} is missing"));
        rest = &rest[at + line.len()..];
    }
}

#[test]
fn second_install_changes_nothing() {
    let installed = install(SETTINGS, PROGRAM);

    assert_eq!(install(&installed, PROGRAM), installed);
}

#[test]
fn install_with_another_path_changes_only_the_entries_of_this_program() {
    let installed = install(SETTINGS, "/old/place/herdr-conductor");

    let moved = install(&installed, "'/home/my user/bin/herdr-conductor'");

    assert_eq!(
        moved,
        installed.replace(
            "/old/place/herdr-conductor",
            "'/home/my user/bin/herdr-conductor'"
        )
    );
    // A path in quotes is found again too.
    assert_eq!(
        install(&moved, PROGRAM)
            .matches("herdr-conductor hook")
            .count(),
        3
    );
}

#[test]
fn uninstall_gives_back_the_text_from_before_the_install() {
    for original in [SETTINGS, "{}\n", "{\n  \"model\": \"opus\"\n}\n"] {
        let installed = install(original, PROGRAM);
        assert_ne!(installed, original);

        assert_eq!(uninstall(&installed), original);
    }
    // A file that the install made has no entry left.
    assert_eq!(uninstall(&install("", PROGRAM)), "{}\n");
    // An empty `hooks` object from before the install goes too.
    let empty = "{\n  \"hooks\": {}\n}\n";
    assert_eq!(uninstall(&install(empty, PROGRAM)), "{}\n");
}

#[test]
fn uninstall_of_a_file_without_entries_of_this_program_changes_nothing() {
    // An empty list and an empty object of the user stay.
    let text = "{\"hooks\": {\"Stop\": [], \"PreToolUse\": [{\"hooks\": []}]}}";

    assert_eq!(uninstall(text), text);
    assert_eq!(uninstall(SETTINGS), SETTINGS);
    assert_eq!(uninstall(""), "");
}

#[test]
fn uninstall_keeps_an_entry_of_another_program_in_the_same_group() {
    let text = r#"{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "/home/me/.local/bin/herdr-conductor hook stop --agent claude"
          },
          {
            "type": "command",
            "command": "/home/me/bin/notify.sh"
          }
        ]
      }
    ]
  }
}
"#;

    let removed = uninstall(text);

    assert!(!removed.contains("herdr-conductor"), "{removed}");
    assert!(removed.contains("/home/me/bin/notify.sh"), "{removed}");
    // The entry of this program in that group was found by the install too.
    assert_eq!(install(text, PROGRAM).matches("hook stop").count(), 1);
}

#[test]
fn entry_of_another_kind_or_of_another_program_is_not_touched() {
    let text = r#"{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "/x/herdr-conductor hook start --agent codex"
          },
          {
            "type": "command",
            "command": "/x/semiconductor hook start --agent claude"
          },
          {
            "type": "command",
            "command": "/x/herdr-conductor hook start --agent claude --verbose"
          }
        ]
      }
    ]
  }
}
"#;

    let installed = install(text, PROGRAM);

    for line in text.lines().filter(|line| line.contains("\"command\"")) {
        assert!(installed.contains(line.trim()), "{line} is missing");
    }
    assert_eq!(uninstall(&installed), text);
}

#[test]
fn indentation_and_the_last_line_break_of_the_file_are_kept() {
    let four = "{\n    \"model\": \"opus\"\n}";
    let tabs = "{\n\t\"model\": \"opus\"\n}\n";

    let with_four = install(four, PROGRAM);
    let with_tabs = install(tabs, PROGRAM);

    assert!(with_four.contains("\n    \"hooks\": {\n        \"SessionStart\": [\n"));
    assert!(!with_four.ends_with('\n'));
    assert!(with_tabs.contains("\n\t\"hooks\": {\n\t\t\"SessionStart\": [\n"));
    assert!(with_tabs.ends_with("}\n"));
    assert_eq!(uninstall(&with_four), four);
    assert_eq!(uninstall(&with_tabs), tabs);
}

#[test]
fn file_with_another_form_is_refused() {
    let add = |text: &str| with_hooks(text, &HOOKS, AgentKind::Claude, PROGRAM);

    assert!(matches!(add("{ not json"), Err(SettingsError::Syntax(_))));
    assert!(matches!(add("[1, 2]"), Err(SettingsError::Shape(_))));
    assert!(matches!(
        add(r#"{"hooks": []}"#),
        Err(SettingsError::Shape("`hooks` is not an object"))
    ));
    assert!(matches!(
        add(r#"{"hooks": {"Stop": {}}}"#),
        Err(SettingsError::Shape(_))
    ));
    assert!(matches!(
        without_hooks("{ not json", &HOOKS, AgentKind::Claude),
        Err(SettingsError::Syntax(_))
    ));
}

#[test]
fn hooks_of_codex_have_its_name() {
    let installed = with_hooks("", &HOOKS, AgentKind::Codex, PROGRAM).unwrap();

    for command in ["start", "tool", "stop"] {
        let line = format!("\"command\": \"{PROGRAM} hook {command} --agent codex\"");
        assert!(installed.contains(&line), "{installed}");
    }
    // They are no entries of Claude Code.
    assert_eq!(uninstall(&installed), installed);
}

// Where the settings of each agent are.

#[test]
fn each_kind_has_its_settings_folder_and_its_hooks_file() {
    let home = Path::new("/home/me");

    let claude_dir = claude().config_dir();
    assert_eq!(claude_dir.variable(), "CLAUDE_CONFIG_DIR");
    assert_eq!(
        claude_dir.resolve(None, home),
        Path::new("/home/me/.claude")
    );
    assert_eq!(claude().hooks_file(), "settings.json");
    assert_eq!(claude().sandbox_file(), None);
    assert_eq!(claude().after_install(), None);

    let codex_dir = codex().config_dir();
    assert_eq!(codex_dir.variable(), "CODEX_HOME");
    assert_eq!(codex_dir.resolve(None, home), Path::new("/home/me/.codex"));
    // An empty value of the variable is no folder.
    assert_eq!(
        codex_dir.resolve(Some(Path::new("")), home),
        Path::new("/home/me/.codex")
    );
    assert_eq!(codex().hooks_file(), "hooks.json");
    assert_eq!(codex().sandbox_file(), Some("config.toml"));
    assert!(codex().after_install().unwrap().contains("/hooks"));
}

// The folder that the sandbox of Codex may write.

const STATE: &str = "/home/me/.local/state/herdr-conductor";

/// A `config.toml` with comments and with settings of the user.
const CONFIG: &str = r#"# My Codex settings.
model = "gpt-6.1-sol"   # the default model

[projects."/home/me/work"]
trust_level = "trusted"

[tui]
theme = "dark"
"#;

#[test]
fn sandbox_folder_is_added_and_the_rest_of_the_file_is_kept() {
    let allowed = codex().with_writable_folder(CONFIG, STATE).unwrap();

    assert_eq!(
        allowed,
        format!("{CONFIG}\n[sandbox_workspace_write]\nwritable_roots = [\"{STATE}\"]\n")
    );
    // A second install changes nothing.
    assert_eq!(
        codex().with_writable_folder(&allowed, STATE).unwrap(),
        allowed
    );
}

#[test]
fn sandbox_folder_is_added_to_the_folders_of_the_user() {
    let config =
        "[sandbox_workspace_write]\nnetwork_access = true\nwritable_roots = [\"/data\"] # mine\n";

    let allowed = codex().with_writable_folder(config, STATE).unwrap();

    assert_eq!(
        allowed,
        format!(
            "[sandbox_workspace_write]\nnetwork_access = true\nwritable_roots = [\"/data\", \"{STATE}\"] # mine\n"
        )
    );
    assert_eq!(
        codex().without_writable_folder(&allowed, STATE).unwrap(),
        config
    );
}

#[test]
fn uninstall_gives_back_the_config_from_before_the_install() {
    for original in [CONFIG, ""] {
        let allowed = codex().with_writable_folder(original, STATE).unwrap();

        assert_eq!(
            codex().without_writable_folder(&allowed, STATE).unwrap(),
            original
        );
    }
    // Nothing to remove: the text is returned as it is.
    assert_eq!(
        codex().without_writable_folder(CONFIG, STATE).unwrap(),
        CONFIG
    );
}

#[test]
fn config_with_another_form_is_refused() {
    let add = |text: &str| codex().with_writable_folder(text, STATE);

    assert!(matches!(add("model = "), Err(SettingsError::Syntax(_))));
    assert!(matches!(
        add("sandbox_workspace_write = 1\n"),
        Err(SettingsError::Shape(_))
    ));
    assert!(matches!(
        add("[sandbox_workspace_write]\nwritable_roots = \"/data\"\n"),
        Err(SettingsError::Shape("`writable_roots` is not a list"))
    ));
}

#[test]
fn claude_code_has_no_sandbox_setting_to_change() {
    assert_eq!(claude().with_writable_folder("x", STATE).unwrap(), "x");
    assert_eq!(claude().without_writable_folder("x", STATE).unwrap(), "x");
}

// The key of the pane in the configuration of Herdr.

/// A configuration of Herdr with keys of the user.
const HERDR_CONFIG: &str = r#"# My Herdr.
[ui]
mouse_capture = true

[keys]
prefix = "ctrl+a"

[[keys.command]]
key = "prefix+l"
type = "plugin_action"
command = "example.layout.apply"
description = "apply layout"
"#;

/// What the install adds for the usual key.
const PANE_ENTRY: &str = r#"[[keys.command]]
key = "prefix+shift+c"
type = "plugin_action"
command = "ocdbytes.conductor.toggle"
description = "toggle Conductor"
"#;

fn usual_key() -> PaneKey {
    PaneKey::DEFAULT.parse().unwrap()
}

#[test]
fn key_of_the_pane_is_added_after_the_settings_of_the_user() {
    // A file that does not exist gets only the entry.
    assert_eq!(with_pane_key("", &usual_key()).unwrap(), PANE_ENTRY);

    let changed = with_pane_key(HERDR_CONFIG, &usual_key()).unwrap();

    assert_eq!(changed, format!("{HERDR_CONFIG}\n{PANE_ENTRY}"));
    assert_eq!(
        pane_key(&changed).unwrap().as_deref(),
        Some("prefix+shift+c")
    );
    assert_eq!(pane_key(HERDR_CONFIG).unwrap(), None);
    assert_eq!(pane_key("").unwrap(), None);
}

#[test]
fn key_that_the_pane_has_already_stays() {
    let other: PaneKey = "prefix+p".parse().unwrap();
    let changed = with_pane_key(HERDR_CONFIG, &other).unwrap();

    // Not a second entry, and not another key.
    assert_eq!(with_pane_key(&changed, &usual_key()).unwrap(), changed);
    assert_eq!(pane_key(&changed).unwrap().as_deref(), Some("prefix+p"));
}

#[test]
fn removing_the_key_of_the_pane_gives_back_the_text_from_before() {
    for original in ["", HERDR_CONFIG, "[keys]\nprefix = \"ctrl+a\"\n"] {
        let changed = with_pane_key(original, &usual_key()).unwrap();
        assert_ne!(changed, original);
        assert_eq!(without_pane_key(&changed).unwrap(), original, "{changed}");
    }
    // Nothing to remove: the text is returned as it is.
    assert_eq!(without_pane_key(HERDR_CONFIG).unwrap(), HERDR_CONFIG);
}

#[test]
fn keys_with_another_form_are_refused() {
    let add = |text: &str| with_pane_key(text, &usual_key());

    assert!(matches!(add("keys = "), Err(SettingsError::Syntax(_))));
    assert!(matches!(
        add("keys = 1\n"),
        Err(SettingsError::Shape("`keys` is not a table"))
    ));
    assert!(matches!(
        add("[keys]\ncommand = \"x\"\n"),
        Err(SettingsError::Shape(
            "`keys.command` is not a list of tables"
        ))
    ));
}

#[test]
fn text_that_cannot_be_a_key_is_refused() {
    let parse = |text: &str| text.parse::<PaneKey>();

    assert_eq!(parse("prefix+shift+c").unwrap().as_str(), "prefix+shift+c");
    assert_eq!(parse("f5").unwrap().to_string(), "f5");
    assert_eq!(parse(""), Err(PaneKeyError::Empty));
    assert_eq!(parse("prefix c"), Err(PaneKeyError::Character(' ')));
    assert_eq!(parse("a\nb"), Err(PaneKeyError::Character('\n')));
    assert_eq!(
        parse(&"k".repeat(PaneKey::MAX_CHARS + 1)),
        Err(PaneKeyError::TooLong)
    );
}

#[test]
fn key_of_an_action_of_herdr_is_found_unless_the_user_moved_the_action() {
    let action = |text: &str, key: &str| herdr_action(text, &key.parse().unwrap()).unwrap();

    assert_eq!(action("", "prefix+c"), Some("new_tab"));
    assert_eq!(action("", "Prefix+Shift+N"), Some("new_workspace"));
    assert_eq!(action("", "prefix+4"), Some("switch_tab"));
    assert_eq!(action("", "prefix+0"), None);
    assert_eq!(action("", PaneKey::DEFAULT), None);
    assert_eq!(action(HERDR_CONFIG, "prefix+c"), Some("new_tab"));
    // The user gave the action another key, so its own key is free.
    assert_eq!(action("[keys]\nnew_tab = \"prefix+t\"\n", "prefix+c"), None);
}
