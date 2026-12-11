//! The settings of an agent and of Herdr that `herdr-conductor install`
//! changes.
//!
//! The functions add, change and remove only the entries of this program:
//! an entry of the user or of another program stays as it is.

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};
use serde_json::{Map, Value, json};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

use crate::agent::AgentKind;

mod report;

pub use report::{FileChange, KeyState, Part, PartState, Report, ReportError};

/// Seconds after which an agent stops a hook of this program. Without it, an
/// agent waits ten minutes for a hook that hangs.
const HOOK_TIMEOUT: u64 = 10;

/// The file name of the program that the hooks run.
const PROGRAM_NAME: &str = "herdr-conductor";

/// The plugin action that opens and closes the pane.
pub const PANE_ACTION: &str = "ocdbytes.conductor.toggle";

/// The table of the configuration of Herdr that has the keys, and in it the
/// list of the keys that run a command.
const KEYS: &str = "keys";
const COMMANDS: &str = "command";

/// The keys that Herdr 0.9.5 gives its own actions, by the name of the
/// action in the `keys` table (`docs/probes.md`, section 36).
///
/// Herdr reports no problem when a key of the user is one of these: the
/// action then loses its key without a word.
const HERDR_KEYS: [(&str, &str); 37] = [
    ("help", "prefix+?"),
    ("settings", "prefix+s"),
    ("new_workspace", "prefix+shift+n"),
    ("new_worktree", "prefix+shift+g"),
    ("rename_workspace", "prefix+shift+w"),
    ("close_workspace", "prefix+shift+d"),
    ("workspace_picker", "prefix+w"),
    ("goto", "prefix+g"),
    ("detach", "prefix+q"),
    ("reload_config", "prefix+shift+r"),
    ("open_notification_target", "prefix+o"),
    ("remote_image_paste", "ctrl+v"),
    ("new_tab", "prefix+c"),
    ("rename_tab", "prefix+shift+t"),
    ("previous_tab", "prefix+p"),
    ("next_tab", "prefix+n"),
    ("switch_tab", "prefix+1..9"),
    ("close_tab", "prefix+shift+x"),
    ("rename_pane", "prefix+shift+p"),
    ("edit_scrollback", "prefix+e"),
    ("copy_mode", "prefix+["),
    ("focus_pane_left", "prefix+h"),
    ("focus_pane_down", "prefix+j"),
    ("focus_pane_up", "prefix+k"),
    ("focus_pane_right", "prefix+l"),
    ("swap_pane_left", "prefix+shift+h"),
    ("swap_pane_down", "prefix+shift+j"),
    ("swap_pane_up", "prefix+shift+k"),
    ("swap_pane_right", "prefix+shift+l"),
    ("cycle_pane_next", "prefix+tab"),
    ("cycle_pane_previous", "prefix+shift+tab"),
    ("split_vertical", "prefix+v"),
    ("split_horizontal", "prefix+minus"),
    ("close_pane", "prefix+x"),
    ("zoom", "prefix+z"),
    ("resize_mode", "prefix+r"),
    ("toggle_sidebar", "prefix+b"),
];

/// One hook of an agent: the name of its event in the settings of the agent,
/// and the `herdr-conductor hook` command that runs at the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hook {
    /// The name of the event in the settings of the agent.
    pub event: &'static str,
    /// The word after `herdr-conductor hook` in the command of the hook.
    pub command: &'static str,
}

impl Hook {
    /// Describes the hook for `event` that runs `herdr-conductor hook <command>`.
    pub const fn new(event: &'static str, command: &'static str) -> Self {
        Self { event, command }
    }

    /// Returns the command line of the hook for an agent of `kind`.
    /// `program` is the path of `herdr-conductor` as one word of a shell command.
    pub fn command_line(&self, program: &str, kind: AgentKind) -> String {
        format!("{program} hook {} --agent {kind}", self.command)
    }

    /// Tells whether `handler`, an entry of a hooks file, is the entry of
    /// this hook for `kind`: a command that runs a program with the file
    /// name `herdr-conductor` and the arguments of the hook.
    fn is_entry(&self, handler: &Value, kind: AgentKind) -> bool {
        let arguments = format!(" hook {} --agent {kind}", self.command);
        handler
            .get("command")
            .and_then(Value::as_str)
            .and_then(|command| command.strip_suffix(&arguments))
            // A path with a space is in single quotes.
            .map(|program| program.trim_matches('\''))
            .is_some_and(|program| Path::new(program).file_name() == Some(PROGRAM_NAME.as_ref()))
    }
}

/// The folder in which an agent keeps its settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigDir {
    /// The name of the environment variable that moves the folder.
    pub variable: &'static str,
    /// The folder in the home folder of the user, without the variable.
    pub default: &'static str,
}

impl ConfigDir {
    /// Describes a folder that is `default` in the home folder of the user,
    /// unless the environment variable `variable` names another one.
    pub const fn new(variable: &'static str, default: &'static str) -> Self {
        Self { variable, default }
    }

    /// Returns the folder. `value` is the value of [`ConfigDir::variable`],
    /// if it is set, and `home` the home folder of the user.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::Path;
    ///
    /// use conductor_core::install::ConfigDir;
    ///
    /// let dir = ConfigDir::new("CODEX_HOME", ".codex");
    /// let home = Path::new("/home/me");
    /// assert_eq!(dir.resolve(None, home), Path::new("/home/me/.codex"));
    /// assert_eq!(
    ///     dir.resolve(Some(Path::new("/srv/codex")), home),
    ///     Path::new("/srv/codex")
    /// );
    /// ```
    pub fn resolve(&self, value: Option<&Path>, home: &Path) -> PathBuf {
        match value {
            Some(folder) if !folder.as_os_str().is_empty() => folder.to_path_buf(),
            _ => home.join(self.default),
        }
    }
}

/// Returns `text`, the content of a hooks file, with one entry for each of
/// `hooks` that runs `program` for an agent of `kind`.
///
/// An entry of this program that is there already gets the new command line;
/// a missing one is added. `text` is empty for a file that does not exist.
/// `program` is the path of `herdr-conductor` as one word of a shell command. The
/// text is returned as it is if nothing has to change.
///
/// # Errors
///
/// Returns a [`SettingsError`] if `text` is not JSON, or if a part that has
/// to be changed is not an object or a list.
pub fn with_hooks(
    text: &str,
    hooks: &[Hook],
    kind: AgentKind,
    program: &str,
) -> Result<String, SettingsError> {
    let mut root = parse(text)?;
    let before = root.clone();
    let events = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or(SettingsError::Shape("`hooks` is not an object"))?;
    for hook in hooks {
        let command = hook.command_line(program, kind);
        let groups = events
            .entry(hook.event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or(SettingsError::Shape("an event of `hooks` is not a list"))?;
        let mut is_there = false;
        let handlers = groups
            .iter_mut()
            .filter_map(|group| group.get_mut("hooks")?.as_array_mut())
            .flatten();
        for handler in handlers.filter(|handler| hook.is_entry(handler, kind)) {
            handler["command"] = json!(command);
            is_there = true;
        }
        if !is_there {
            groups.push(json!({
                "hooks": [{ "type": "command", "command": command, "timeout": HOOK_TIMEOUT }]
            }));
        }
    }
    Ok(finish(&root, &before, text))
}

/// Returns `text`, the content of a hooks file, without the entries of this
/// program for `hooks` and `kind`. The text is returned as it is if it has
/// no such entry.
///
/// A list that held only such entries goes with them, and so does the
/// `hooks` object if nothing is left in it. The text is then the one from
/// before the install, unless that had an empty `hooks` object.
///
/// # Errors
///
/// Returns a [`SettingsError`] if `text` is not JSON.
pub fn without_hooks(text: &str, hooks: &[Hook], kind: AgentKind) -> Result<String, SettingsError> {
    let mut root = parse(text)?;
    let before = root.clone();
    if let Some(events) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for hook in hooks {
            let Some(groups) = events.get_mut(hook.event).and_then(Value::as_array_mut) else {
                continue;
            };
            let group_count = groups.len();
            groups.retain_mut(|group| {
                let Some(handlers) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
                    return true;
                };
                let count = handlers.len();
                handlers.retain(|handler| !hook.is_entry(handler, kind));
                // A group that had only entries of this program goes too.
                !(handlers.is_empty() && count > 0)
            });
            if groups.is_empty() && group_count > 0 {
                events.shift_remove(hook.event);
            }
        }
        if events.is_empty() && root != before {
            root.shift_remove("hooks");
        }
    }
    Ok(finish(&root, &before, text))
}

/// Reads `text` as a JSON object. An empty text is an empty object.
fn parse(text: &str) -> Result<Map<String, Value>, SettingsError> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(text).map_err(|error| SettingsError::Syntax(Box::new(error)))? {
        Value::Object(root) => Ok(root),
        _ => Err(SettingsError::Shape("the file is not a JSON object")),
    }
}

/// Returns `root` as text, with the indentation and the last line break of
/// `original`, the text that it was read from. Returns `original` as it is
/// if `root` is still `before`, the object that was read.
fn finish(root: &Map<String, Value>, before: &Map<String, Value>, original: &str) -> String {
    if root == before {
        return original.to_owned();
    }
    let mut text = Vec::new();
    let formatter = PrettyFormatter::with_indent(indentation(original).as_bytes());
    // invariant: a JSON value with text keys can be written, and a `Vec`
    // takes every write.
    root.serialize(&mut Serializer::with_formatter(&mut text, formatter))
        .expect("a JSON object can be written to memory");
    // invariant: serde_json writes UTF-8.
    let mut text = String::from_utf8(text).expect("serde_json writes UTF-8");
    if original.is_empty() || original.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Returns the indentation of one level in the JSON `text`: the white space
/// in front of the first key that is on a line of its own. Two spaces if
/// there is no such key.
fn indentation(text: &str) -> &str {
    text.lines()
        .find_map(|line| {
            let key = line.trim_start();
            let indentation = &line[..line.len() - key.len()];
            (key.starts_with('"') && !indentation.is_empty()).then_some(indentation)
        })
        .unwrap_or("  ")
}

/// A key that opens and closes the pane, as the configuration of Herdr
/// writes it, such as `prefix+shift+c`.
///
/// Herdr decides whether it knows the key. This type only refuses a text
/// that cannot be a key: an empty one, a long one, or one with a space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneKey(String);

impl PaneKey {
    /// The key that is used if the user names no other.
    pub const DEFAULT: &'static str = "prefix+shift+c";

    /// The largest number of characters of a key.
    pub const MAX_CHARS: usize = 40;

    /// Returns the key as the configuration of Herdr writes it.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for PaneKey {
    type Err = PaneKeyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Err(PaneKeyError::Empty);
        }
        if text.chars().count() > Self::MAX_CHARS {
            return Err(PaneKeyError::TooLong);
        }
        let is_foreign = |character: &char| character.is_whitespace() || character.is_control();
        match text.chars().find(is_foreign) {
            Some(character) => Err(PaneKeyError::Character(character)),
            None => Ok(Self(text.to_owned())),
        }
    }
}

impl fmt::Display for PaneKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Error for a text that cannot be the key of the pane.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PaneKeyError {
    /// The text is empty.
    #[error("the key is empty")]
    Empty,
    /// The text has more than [`PaneKey::MAX_CHARS`] characters.
    #[error("the key has more than {} characters", PaneKey::MAX_CHARS)]
    TooLong,
    /// The text has a space or a control character.
    #[error("the key has the character {0:?}, which no key has")]
    Character(char),
}

/// Returns the key that `text`, the configuration of Herdr, binds to the
/// pane, or `None` if it binds none. `text` is empty for a file that does
/// not exist.
///
/// # Errors
///
/// Returns a [`SettingsError`] if `text` is not TOML.
pub fn pane_key(text: &str) -> Result<Option<String>, SettingsError> {
    let document = parse_toml(text)?;
    let entries = document
        .get(KEYS)
        .and_then(Item::as_table)
        .and_then(|keys| keys.get(COMMANDS))
        .and_then(Item::as_array_of_tables);
    let key = |entry: &Table| entry.get("key").and_then(Item::as_str).map(str::to_owned);
    Ok(entries
        .and_then(|entries| entries.iter().find(|entry| is_pane_entry(entry)))
        .map(|entry| key(entry).unwrap_or_default()))
}

/// Returns the action of Herdr that has `key` as its own key, by its name in
/// the `keys` table, or `None` if no action has it. `text` is the
/// configuration of Herdr: an action that has another key there does not
/// count.
///
/// The key is compared as text, in lower case. Another spelling of the same
/// key is not found.
///
/// # Errors
///
/// Returns a [`SettingsError`] if `text` is not TOML.
pub fn herdr_action(text: &str, key: &PaneKey) -> Result<Option<&'static str>, SettingsError> {
    let document = parse_toml(text)?;
    let keys = document.get(KEYS).and_then(Item::as_table_like);
    let asked = key.as_str().to_ascii_lowercase();
    let has_key = |own: &str| match own.strip_suffix("1..9") {
        // One key for each of the digits.
        Some(start) => asked.strip_prefix(start).is_some_and(|digit| {
            matches!(digit, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
        }),
        None => own == asked,
    };
    Ok(HERDR_KEYS
        .iter()
        .find(|(action, own)| has_key(own) && !keys.is_some_and(|keys| keys.contains_key(action)))
        .map(|(action, _)| *action))
}

/// Returns `text`, the configuration of Herdr, with an entry that binds
/// `key` to the pane. The text is returned as it is if it binds a key to
/// the pane already.
///
/// # Errors
///
/// Returns a [`SettingsError`] if `text` is not TOML, or if its keys have
/// another form than the one that Herdr documents.
pub fn with_pane_key(text: &str, key: &PaneKey) -> Result<String, SettingsError> {
    let mut document = parse_toml(text)?;
    let entries = document
        .entry(KEYS)
        .or_insert_with(|| {
            // No `[keys]` line of its own: the entry names the table.
            let mut keys = Table::new();
            keys.set_implicit(true);
            Item::Table(keys)
        })
        .as_table_mut()
        .ok_or(SettingsError::Shape("`keys` is not a table"))?
        .entry(COMMANDS)
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or(SettingsError::Shape(
            "`keys.command` is not a list of tables",
        ))?;
    if entries.iter().any(is_pane_entry) {
        return Ok(text.to_owned());
    }
    let mut entry = Table::new();
    entry.insert("key", toml_edit::value(key.as_str()));
    entry.insert("type", toml_edit::value("plugin_action"));
    entry.insert("command", toml_edit::value(PANE_ACTION));
    entry.insert("description", toml_edit::value("toggle Conductor"));
    entries.push(entry);
    Ok(document.to_string())
}

/// Returns `text`, the configuration of Herdr, without the entries that
/// bind a key to the pane. The text is returned as it is if it has none.
///
/// # Errors
///
/// Returns a [`SettingsError`] if `text` is not TOML.
pub fn without_pane_key(text: &str) -> Result<String, SettingsError> {
    let mut document = parse_toml(text)?;
    let entries = document
        .get_mut(KEYS)
        .and_then(Item::as_table_mut)
        .and_then(|keys| keys.get_mut(COMMANDS))
        .and_then(Item::as_array_of_tables_mut);
    let Some(entries) = entries else {
        return Ok(text.to_owned());
    };
    let count = entries.len();
    entries.retain(|entry| !is_pane_entry(entry));
    if entries.len() == count {
        return Ok(text.to_owned());
    }
    // A list and a table that held only this entry go with it.
    if entries.is_empty()
        && let Some(keys) = document.get_mut(KEYS).and_then(Item::as_table_mut)
    {
        keys.remove(COMMANDS);
        if keys.is_empty() {
            document.remove(KEYS);
        }
    }
    Ok(document.to_string())
}

/// Tells whether `entry`, one key of a command, runs the action of the pane.
fn is_pane_entry(entry: &Table) -> bool {
    entry.get("command").and_then(Item::as_str) == Some(PANE_ACTION)
}

/// Reads `text` as TOML.
pub(crate) fn parse_toml(text: &str) -> Result<DocumentMut, SettingsError> {
    text.parse()
        .map_err(|error: toml_edit::TomlError| SettingsError::Syntax(Box::new(error)))
}

/// Error for a settings file that cannot be changed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SettingsError {
    /// The text is not valid in the format of the file.
    #[error("the file cannot be read in its format")]
    Syntax(#[source] Box<dyn Error + Send + Sync>),
    /// The text is valid, but a part that has to be changed has another
    /// form than the one that the agent documents. The text says which.
    #[error("{0}")]
    Shape(&'static str),
}
