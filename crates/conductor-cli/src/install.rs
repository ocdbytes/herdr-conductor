//! `herdr-conductor install` and `herdr-conductor uninstall`: the hook entries in the
//! settings of the agents, the copy of the program that the hooks run, and
//! the key of the pane in the configuration of Herdr.

use std::collections::HashMap;
use std::env;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::ops::Range;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use conductor_core::agent::{AgentKind, HOOKS};
use conductor_core::install::{
    ConfigDir, FileChange, KeyState, PaneKey, Part, PartState, Report, SettingsError, herdr_action,
    pane_key, with_hooks, with_pane_key, without_hooks, without_pane_key,
};
use conductor_db::state_dir;

use crate::hook::shell_word;

/// Text that every `herdr-conductor` program has in its file. A file without it
/// is another program and is never replaced or removed.
pub const PROGRAM_MARKER: &str = "herdr-conductor program (plugin ocdbytes.conductor)";

/// What `herdr-conductor --version` prints after the name of the program: the
/// version, and [`PROGRAM_MARKER`] on a line of its own.
///
/// The program prints this text, so its file has the marker as one piece.
/// A text that is only compared with does not have to be in the file: an
/// optimised build compared it in parts, and its file had no marker.
pub const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    "\nherdr-conductor program (plugin ocdbytes.conductor)"
);

/// The variable that moves the state folder of the user.
const STATE_HOME: &str = "XDG_STATE_HOME";

/// What a file gets at its end when it is copied before a change.
const BACKUP_ENDING: &str = "conductor.bak";

/// The folder that has the configuration folder of Herdr.
const CONFIG_HOME: ConfigDir = ConfigDir::new("XDG_CONFIG_HOME", ".config");

/// The variable that names the configuration file of Herdr, if it is not
/// `herdr/config.toml` in [`CONFIG_HOME`].
const HERDR_CONFIG: &str = "HERDR_CONFIG_PATH";

/// The variable that names the program of Herdr. Herdr sets it in its panes.
const HERDR_PROGRAM: &str = "HERDR_BIN_PATH";

/// What the commands know from the environment of their process.
#[derive(Debug, Clone)]
pub struct Environment {
    home: PathBuf,
    program: PathBuf,
    variables: HashMap<String, PathBuf>,
}

impl Environment {
    /// Describes a process of the program file `program`, for a user with
    /// the home folder `home`. No variable that moves a folder is set.
    pub fn new(home: impl Into<PathBuf>, program: impl Into<PathBuf>) -> Self {
        Self {
            home: home.into(),
            program: program.into(),
            variables: HashMap::new(),
        }
    }

    /// Sets the value of the environment variable `name`: one that moves
    /// the settings folder of an agent, `XDG_STATE_HOME`, `XDG_CONFIG_HOME`,
    /// `HERDR_CONFIG_PATH`, or `HERDR_BIN_PATH`.
    #[must_use]
    pub fn with_variable(mut self, name: &str, value: impl Into<PathBuf>) -> Self {
        self.variables.insert(name.to_owned(), value.into());
        self
    }

    /// Returns the place of the copy of the program that the hooks run:
    /// `.local/bin/herdr-conductor` in the home folder.
    pub fn installed_program(&self) -> PathBuf {
        self.home.join(".local/bin/herdr-conductor")
    }

    /// Returns the configuration file of Herdr, by the rule of Herdr
    /// (`docs/probes.md`, section 36).
    fn herdr_config(&self) -> PathBuf {
        match self.variable(HERDR_CONFIG) {
            Some(file) => file.to_path_buf(),
            None => CONFIG_HOME
                .resolve(self.variable(CONFIG_HOME.variable()), &self.home)
                .join("herdr/config.toml"),
        }
    }

    /// Returns the program of Herdr: the one that started the pane, or
    /// `herdr` on the `PATH`.
    fn herdr(&self) -> &Path {
        self.variable(HERDR_PROGRAM)
            .unwrap_or_else(|| Path::new("herdr"))
    }

    fn variable(&self, name: &str) -> Option<&Path> {
        self.variables.get(name).map(PathBuf::as_path)
    }
}

/// How the preview starts when the plan has nothing to change.
const NOTHING_TO_CHANGE: &str = "Nothing to change";

/// How a note starts that says why the key of the pane is not added, and
/// how one starts that says which key the pane has already.
const KEY_REFUSED: &str = "Key not added: ";
const KEY_KEPT: &str = "Key kept: ";

/// How a report names the part with the copy of the program.
const PROGRAM_PART: &str = "Program";

/// Keys that an install offers in the place of a key that is not added, in
/// this order. Each is checked like the key itself.
const KEY_SUGGESTIONS: [&str; 6] = [
    PaneKey::DEFAULT,
    "prefix+y",
    "prefix+u",
    "f5",
    "f6",
    "prefix+i",
];

/// Most keys that an install offers.
const FREE_KEYS: usize = 3;

/// Which way a plan changes the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Adds the copy of the program and the entries.
    Install,
    /// Removes them.
    Uninstall,
}

/// The changes that an install or an uninstall makes.
#[derive(Debug)]
pub struct Plan {
    action: Action,
    /// The changes, in the order in which they are made.
    changes: Vec<Change>,
    /// The program and the agents, in the order of the changes.
    parts: Vec<PlanPart>,
    /// What the plan does about the key of the pane.
    key: KeyState,
    /// The position in `changes` of the change that adds or removes the key.
    key_change: Option<usize>,
    /// What the user has to know besides the parts and the key.
    notes: Vec<String>,
    /// The program of Herdr, if its configuration changes: the running
    /// server is then asked to read it again.
    reload: Option<PathBuf>,
}

/// One part of a plan: the program, or the settings of one agent.
#[derive(Debug)]
struct PlanPart {
    name: String,
    state: PartState,
    /// The positions in `Plan::changes` of the changes of the part.
    changes: Range<usize>,
}

/// One file that a plan changes.
#[derive(Debug)]
struct Change {
    path: PathBuf,
    /// What is added or removed, in a few words, such as `3 hooks`.
    what: String,
    /// What changes in the file, for the preview.
    lines: Vec<String>,
    effect: Effect,
}

#[derive(Debug)]
enum Effect {
    /// The file gets this text.
    Write(String),
    /// The file becomes a copy of this program file.
    CopyProgram(PathBuf),
    /// The file is removed.
    Remove,
}

/// Reads the settings of the agents and of Herdr and the installed program,
/// and returns what `action` has to change. No file of the user is changed.
///
/// An install binds `key` to the pane in the configuration of Herdr, and
/// none without a key. An uninstall removes the key of the pane. An agent
/// without a settings folder is left out, with a note, and so is a key that
/// Herdr does not take.
///
/// # Errors
///
/// Returns an [`Error`] if a file cannot be read or does not have the form
/// that its agent or Herdr documents, or if another program is at the place
/// of the copy.
pub fn plan(
    action: Action,
    key: Option<&PaneKey>,
    environment: &Environment,
) -> Result<Plan, Error> {
    let installed = environment.installed_program();
    let mut plan = Plan {
        action,
        changes: Vec::new(),
        parts: Vec::new(),
        key: KeyState::NoKey,
        key_change: None,
        notes: Vec::new(),
        reload: None,
    };
    // The hooks never name a program that is not there: it is copied first
    // and removed last.
    if action == Action::Install {
        plan.changes
            .extend(program_change(environment, &installed)?);
        plan.add_part(PROGRAM_PART, PartState::Ready, 0);
    }
    for kind in AgentKind::ALL {
        plan_agent(&mut plan, kind, environment, &installed)?;
    }
    plan_key(&mut plan, key, environment)?;
    if action == Action::Uninstall {
        let first = plan.changes.len();
        match read(&installed)? {
            Some(bytes) if is_conductor(&bytes) => plan.changes.push(Change {
                path: installed,
                what: "the program".to_owned(),
                lines: vec!["the copy of the program".to_owned()],
                effect: Effect::Remove,
            }),
            Some(_) => plan.notes.push(format!(
                "{} is another program and stays.",
                installed.display()
            )),
            None => {}
        }
        plan.add_part(PROGRAM_PART, PartState::Ready, first);
    }
    Ok(plan)
}

/// Adds the change of the configuration of Herdr to `plan`: the entry that
/// binds `key` to the pane, or the removal of the key of the pane.
///
/// Herdr itself says whether it takes the key. The key is left out
/// ([`KeyState::Refused`]) if Herdr reports a problem that its configuration
/// does not have now, or if the key belongs to an action of Herdr. A key
/// that the pane has already stays ([`KeyState::Kept`]).
fn plan_key(
    plan: &mut Plan,
    key: Option<&PaneKey>,
    environment: &Environment,
) -> Result<(), Error> {
    let path = environment.herdr_config();
    let text = read_text(&path)?;
    let settings = |source| Error::Settings {
        path: path.clone(),
        source,
    };
    let file = path.display();
    let (changed, what, lines) = match (plan.action, key) {
        (Action::Install, None) => return Ok(()),
        (Action::Uninstall, _) => (
            without_pane_key(&text).map_err(settings)?,
            "the key of the pane",
            vec!["the key of the Conductor pane".to_owned()],
        ),
        (Action::Install, Some(key)) => {
            // Each of these leaves the configuration as it is.
            if !path.parent().is_some_and(Path::is_dir) {
                plan.key = KeyState::Refused {
                    reason: format!("Herdr has no folder for {file}."),
                    free: Vec::new(),
                };
                return Ok(());
            }
            if let Some(bound) = pane_key(&text).map_err(settings)? {
                plan.key = KeyState::Kept {
                    key: bound,
                    file: file.to_string(),
                };
                return Ok(());
            }
            // What Herdr reports for the configuration as it is: once, as
            // every key that is checked is compared with it.
            let known = herdr_problems(environment, &text);
            let mut refusal = herdr_action(&text, key)
                .map_err(settings)?
                .map(|action| format!("{key} is the key of Herdr for {action}."));
            let mut changed = text.clone();
            if refusal.is_none() {
                changed = with_pane_key(&text, key).map_err(settings)?;
                refusal = new_problem(environment, key, known.as_deref(), &changed);
            }
            if let Some(reason) = refusal {
                plan.key = KeyState::Refused {
                    reason,
                    free: free_keys(environment, &text, known.as_deref(), key),
                };
                return Ok(());
            }
            plan.key = KeyState::Added(key.to_string());
            plan.notes.push(format!(
                "If {key} does not open the Conductor pane after the install, run `herdr \
                 server reload-config` or start Herdr again."
            ));
            // The lines of the entry itself: it is added after the text.
            let entry = changed.strip_prefix(text.as_str()).unwrap_or(&changed);
            let lines = entry.trim().lines().map(str::to_owned).collect();
            (changed, "1 key", lines)
        }
    };
    if changed != text {
        plan.key_change = Some(plan.changes.len());
        plan.changes.push(Change {
            path,
            what: what.to_owned(),
            lines,
            effect: Effect::Write(changed),
        });
        plan.reload = Some(environment.herdr().to_path_buf());
    }
    Ok(())
}

/// Asks Herdr to check `after` as its configuration, and says why `key`
/// cannot be added if `after` has a problem that is not in `known`, what
/// Herdr reported for the configuration before. That Herdr cannot be run is
/// a reason too: the key is then not checked.
fn new_problem(
    environment: &Environment,
    key: &PaneKey,
    known: Option<&[String]>,
    after: &str,
) -> Option<String> {
    let (Some(known), Some(found)) = (known, herdr_problems(environment, after)) else {
        return Some(format!("Herdr could not be run to check {key}."));
    };
    let problem = found.into_iter().find(|problem| !known.contains(problem))?;
    // The two usual lines of the check of Herdr 0.9.5, in plain words
    // (`docs/probes.md`, section 36). Any other line is given as it is.
    let used_for = problem
        .split_once(": kept ")
        .and_then(|(_, rest)| rest.split_once(", disabled "));
    Some(match used_for {
        Some((first, _)) => {
            format!("{key} is already used for {first} in the configuration of Herdr.")
        }
        None if problem.starts_with("invalid keybinding:") => {
            format!("{key} is not a key that Herdr knows.")
        }
        None => format!("Herdr does not take {key}: {problem}"),
    })
}

/// Returns up to [`FREE_KEYS`] keys that `text`, the configuration of Herdr,
/// can bind to the pane in the place of `refused`. `known` is what Herdr
/// reported for `text`.
fn free_keys(
    environment: &Environment,
    text: &str,
    known: Option<&[String]>,
    refused: &PaneKey,
) -> Vec<String> {
    KEY_SUGGESTIONS
        .iter()
        .filter_map(|key| key.parse::<PaneKey>().ok())
        .filter(|key| key != refused)
        .filter(|key| matches!(herdr_action(text, key), Ok(None)))
        .filter(|key| {
            with_pane_key(text, key)
                .is_ok_and(|changed| new_problem(environment, key, known, &changed).is_none())
        })
        .take(FREE_KEYS)
        .map(|key| key.to_string())
        .collect()
}

/// Returns what `herdr config check` reports for `text` as the configuration
/// of Herdr, one problem for each line, or `None` if it cannot be run.
fn herdr_problems(environment: &Environment, text: &str) -> Option<Vec<String>> {
    // A name of its own for each call: two plans can be made at one time.
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let name = format!("herdr-conductor-check-{}-{call}.toml", process::id());
    let file = env::temp_dir().join(name);
    // For the user only, as the configuration itself can be.
    replace(&file, text.as_bytes(), 0o600).ok()?;
    let output = Command::new(environment.herdr())
        .args(["config", "check"])
        .env(HERDR_CONFIG, &file)
        .stdin(Stdio::null())
        .output();
    let _ = fs::remove_file(&file);
    let output = output.ok()?;
    let printed = [output.stdout, output.stderr].concat();
    Some(
        String::from_utf8_lossy(&printed)
            .lines()
            // The first line only says whether there are problems.
            .filter(|line| !line.starts_with("config:") && !line.trim().is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

/// Adds the changes of the settings of one agent to `plan`.
fn plan_agent(
    plan: &mut Plan,
    kind: AgentKind,
    environment: &Environment,
    installed: &Path,
) -> Result<(), Error> {
    let harness = kind.harness();
    let dir = harness.config_dir();
    let dir = dir.resolve(environment.variable(dir.variable()), &environment.home);
    let first = plan.changes.len();
    if !dir.is_dir() {
        let reason = format!("no settings folder at {}", dir.display());
        plan.add_part(harness.name(), PartState::LeftOut(reason), first);
        return Ok(());
    }
    let program = shell_word(utf8(installed)?);

    let path = dir.join(harness.hooks_file());
    let text = read_text(&path)?;
    let (changed, what, lines) = match plan.action {
        Action::Install => (
            with_hooks(&text, &HOOKS, kind, &program),
            format!("{} hooks", HOOKS.len()),
            HOOKS
                .iter()
                .map(|hook| {
                    format!(
                        "hooks.{}: {}",
                        hook.event(),
                        hook.command_line(&program, kind)
                    )
                })
                .collect(),
        ),
        Action::Uninstall => (
            without_hooks(&text, &HOOKS, kind),
            "the hook entries".to_owned(),
            vec!["the hook entries of herdr-conductor".to_owned()],
        ),
    };
    plan.add_text(path, &text, changed, &what, lines)?;

    if let Some(file) = harness.sandbox_file() {
        let state = state_dir(environment.variable(STATE_HOME), &environment.home);
        let state = utf8(&state)?;
        let path = dir.join(file);
        let text = read_text(&path)?;
        let (changed, what) = match plan.action {
            Action::Install => (
                harness.with_writable_folder(&text, state),
                "1 writable folder",
            ),
            Action::Uninstall => (
                harness.without_writable_folder(&text, state),
                "the writable folder",
            ),
        };
        let line = format!("the sandbox may write {state}");
        plan.add_text(path, &text, changed, what, vec![line])?;
    }

    let state = match harness.after_install() {
        Some(note) if plan.action == Action::Install && plan.changes.len() > first => {
            PartState::Todo(note.to_owned())
        }
        _ => PartState::Ready,
    };
    plan.add_part(harness.name(), state, first);
    Ok(())
}

/// Returns the change that makes `installed` a copy of the program of
/// `environment`, or `None` if it is one already.
fn program_change(environment: &Environment, installed: &Path) -> Result<Option<Change>, Error> {
    let source = &environment.program;
    // The installed copy itself runs the command.
    if fs::canonicalize(source).ok() == fs::canonicalize(installed).ok() {
        return Ok(None);
    }
    let new = read(source)?.ok_or_else(|| Error::Io {
        path: source.clone(),
        source: io::ErrorKind::NotFound.into(),
    })?;
    let (what, line) = match read(installed)? {
        Some(old) if !is_conductor(&old) => {
            return Err(Error::OtherProgram(installed.to_path_buf()));
        }
        Some(old) if old == new => return Ok(None),
        Some(_) => (
            "the new version of the program",
            format!("the new version, from {}", source.display()),
        ),
        None => ("the program", format!("a copy of {}", source.display())),
    };
    Ok(Some(Change {
        path: installed.to_path_buf(),
        what: what.to_owned(),
        lines: vec![line],
        effect: Effect::CopyProgram(source.clone()),
    }))
}

/// Replaces the installed copy of the program with the program of
/// `environment` if the copy is there and differs. Returns whether it was
/// replaced.
///
/// Nothing happens if the program is not installed, or if another program
/// is at its place. Herdr runs this when its server starts, from the folder
/// of the plugin: after an update of the plugin, the hooks then run the new
/// version.
///
/// # Errors
///
/// Returns an [`Error`] if a program file cannot be read or written.
pub fn refresh(environment: &Environment) -> Result<bool, Error> {
    let installed = environment.installed_program();
    match read(&installed)? {
        Some(bytes) if is_conductor(&bytes) => {}
        _ => return Ok(false),
    }
    match program_change(environment, &installed)? {
        Some(change) => change.apply().map(|_| true),
        None => Ok(false),
    }
}

impl Plan {
    /// Adds the part `name`, which has the changes from the position
    /// `first` on.
    fn add_part(&mut self, name: &str, state: PartState, first: usize) {
        self.parts.push(PlanPart {
            name: name.to_owned(),
            state,
            changes: first..self.changes.len(),
        });
    }

    /// Adds the change of the file `path` from `before` to `after`, if the
    /// two differ. `what` says in a few words what is added or removed.
    fn add_text(
        &mut self,
        path: PathBuf,
        before: &str,
        after: Result<String, SettingsError>,
        what: &str,
        lines: Vec<String>,
    ) -> Result<(), Error> {
        match after {
            Ok(after) if after == before => {}
            Ok(after) => self.changes.push(Change {
                path,
                what: what.to_owned(),
                lines,
                effect: Effect::Write(after),
            }),
            Err(source) => return Err(Error::Settings { path, source }),
        }
        Ok(())
    }

    /// Tells whether the plan changes nothing.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// Returns what the user has to know besides the changes: an agent that
    /// was left out, what to do after an install, and why the key of the
    /// pane is not added or which key the pane keeps.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        for part in &self.parts {
            match &part.state {
                PartState::LeftOut(reason) => {
                    notes.push(format!("{}: {reason}; left out.", part.name));
                }
                PartState::Todo(text) => notes.push(text.clone()),
                // `Ready`, and a state that a later version adds.
                _ => {}
            }
        }
        match &self.key {
            KeyState::Refused { reason, .. } => notes.push(format!("{KEY_REFUSED}{reason}")),
            KeyState::Kept { key, file } => notes.push(format!("{KEY_KEPT}{key}, from {file}.")),
            // No note for a key that is added or was not asked for.
            _ => {}
        }
        notes.extend(self.notes.iter().cloned());
        notes
    }

    /// Returns the plan as a program reads it: its parts with their files,
    /// and what happens to the key of the pane. `is_done` tells whether the
    /// changes were made.
    pub fn report(&self, is_done: bool) -> Report {
        let file = |change: &Change| {
            let what = &change.what;
            let summary = match (self.action, is_done) {
                (Action::Install, false) => format!("add {what}"),
                (Action::Install, true) => format!("{what} added"),
                (Action::Uninstall, false) => format!("remove {what}"),
                (Action::Uninstall, true) => format!("{what} removed"),
            };
            FileChange::new(
                change.path.display().to_string(),
                summary,
                change.lines.clone(),
            )
        };
        let mut report = Report::new(is_done).with_key(self.key.clone());
        for part in &self.parts {
            let changes = self.changes.get(part.changes.clone()).unwrap_or_default();
            let mut listed = Part::new(part.name.as_str()).with_state(part.state.clone());
            for change in changes {
                listed = listed.with_file(file(change));
            }
            report = report.with_part(listed);
        }
        if let Some(change) = self.key_change.and_then(|index| self.changes.get(index)) {
            report = report.with_key_file(file(change));
        }
        for note in &self.notes {
            report = report.with_note(note.as_str());
        }
        report
    }

    /// Returns the changes as text for the user: each file, and under it
    /// what is added (`+`) or removed (`-`).
    pub fn preview(&self) -> String {
        if self.changes.is_empty() {
            let state = match self.action {
                Action::Install => "installed",
                Action::Uninstall => "not installed",
            };
            return format!("{NOTHING_TO_CHANGE}: herdr-conductor is {state}.\n");
        }
        let sign = match self.action {
            Action::Install => '+',
            Action::Uninstall => '-',
        };
        let mut text = String::new();
        // Writing to a `String` cannot fail.
        for change in &self.changes {
            let _ = writeln!(text, "{}", change.path.display());
            for line in &change.lines {
                let _ = writeln!(text, "  {sign} {line}");
            }
        }
        if self.changes.iter().any(Change::makes_backup) {
            let _ = writeln!(
                text,
                "\nA settings file is first copied to a file with the ending .{BACKUP_ENDING}."
            );
        }
        text
    }

    /// Makes the changes, and asks the running Herdr server to read its
    /// configuration again if that changed. Returns the copies that were
    /// made of the settings files as they were before.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] of the first change that fails. The changes
    /// before it stay; the plan can be made and applied again.
    pub fn apply(&self) -> Result<Vec<PathBuf>, Error> {
        let mut backups = Vec::new();
        for change in &self.changes {
            backups.extend(change.apply()?);
        }
        // Without a running server there is nothing to read again, so a
        // failure of this command is not one of the install.
        if let Some(herdr) = &self.reload {
            let _ = Command::new(herdr)
                .args(["server", "reload-config"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        Ok(backups)
    }
}

impl Change {
    /// Tells whether the change copies the file first: it changes a
    /// settings file that is there.
    fn makes_backup(&self) -> bool {
        matches!(self.effect, Effect::Write(_)) && self.path.exists()
    }

    /// Makes the change. Returns the copy of the file from before, if one
    /// was made.
    fn apply(&self) -> Result<Option<PathBuf>, Error> {
        let failed = |source| Error::Io {
            path: self.path.clone(),
            source,
        };
        match &self.effect {
            Effect::Write(text) => {
                let backup = self.makes_backup().then(|| backup_path(&self.path));
                if let Some(backup) = &backup {
                    fs::copy(&self.path, backup).map_err(failed)?;
                }
                // A new file is for the user only, as the agents make it.
                let mode = fs::metadata(&self.path).map_or(0o600, |file| file.permissions().mode());
                replace(&self.path, text.as_bytes(), mode).map_err(failed)?;
                Ok(backup)
            }
            Effect::CopyProgram(source) => {
                let bytes = fs::read(source).map_err(|source_error| Error::Io {
                    path: source.clone(),
                    source: source_error,
                })?;
                if let Some(folder) = self.path.parent() {
                    fs::create_dir_all(folder).map_err(failed)?;
                }
                replace(&self.path, &bytes, 0o755).map_err(failed)?;
                Ok(None)
            }
            Effect::Remove => fs::remove_file(&self.path).map(|()| None).map_err(failed),
        }
    }
}

/// Returns `text`, what an install command prints, with colours for a
/// terminal: what is added in green, what is removed and why a key is not
/// added in red, and a file in bold.
pub fn colored(text: &str) -> String {
    const GREEN: &str = "\u{1b}[32m";
    const RED: &str = "\u{1b}[31m";
    const BOLD: &str = "\u{1b}[1m";
    const RESET: &str = "\u{1b}[0m";
    let mut colored = String::new();
    for line in text.split_inclusive('\n') {
        let style = match line {
            _ if line.starts_with("  + ") || line.starts_with("Done.") => Some(GREEN),
            _ if line.starts_with("  - ") || line.starts_with(KEY_REFUSED) => Some(RED),
            _ if line.starts_with('/') => Some(BOLD),
            _ => None,
        };
        match style {
            Some(style) => {
                let content = line.trim_end_matches('\n');
                let end = &line[content.len()..];
                colored.push_str(&format!("{style}{content}{RESET}{end}"));
            }
            None => colored.push_str(line),
        }
    }
    colored
}

/// Gives the file `path` the content `bytes` and the permissions `mode`.
///
/// The content is written to a new file that then takes the place of the
/// old one, so a process that runs or reads the old file is not disturbed,
/// and no half-written file is seen.
///
/// The new file is made with `mode`, so no other user can read it at any
/// moment, and never through a file or a link that is already at its place
/// ([`O_EXCL`][open]): its name can be guessed.
///
/// [open]: https://pubs.opengroup.org/onlinepubs/9799919799/functions/open.html
fn replace(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".conductor-new-{}", process::id()));
    let new = path.with_file_name(name);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&new)
        .and_then(|mut file| file.write_all(bytes))
        // The umask can take bits out of the mode of a new file.
        .and_then(|()| fs::set_permissions(&new, fs::Permissions::from_mode(mode)))
        .and_then(|()| fs::rename(&new, path));
    if written.is_err() {
        // The file from before is still in its place.
        let _ = fs::remove_file(&new);
    }
    written
}

/// Returns the place of the copy of `path` from before a change.
fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{BACKUP_ENDING}"));
    path.with_file_name(name)
}

/// Tells whether `bytes` are the file of a `herdr-conductor` program.
fn is_conductor(bytes: &[u8]) -> bool {
    let marker = PROGRAM_MARKER.as_bytes();
    bytes.windows(marker.len()).any(|part| part == marker)
}

/// Returns the content of `path`, or `None` if there is no such file.
fn read(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Returns the text of the settings file `path`. A missing file has none.
fn read_text(path: &Path) -> Result<String, Error> {
    let bytes = read(path)?.unwrap_or_default();
    String::from_utf8(bytes).map_err(|_| Error::NotUtf8(path.to_path_buf()))
}

fn utf8(path: &Path) -> Result<&str, Error> {
    path.to_str()
        .ok_or_else(|| Error::NotUtf8(path.to_path_buf()))
}

/// Error of `herdr-conductor install`, `herdr-conductor uninstall` and
/// `herdr-conductor refresh`.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A file could not be read, written, copied or removed.
    #[error("cannot change or read {}", .path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// What the system reported.
        source: io::Error,
    },
    /// A settings file cannot be changed.
    #[error("cannot change the settings in {}", .path.display())]
    Settings {
        /// The file.
        path: PathBuf,
        /// Why.
        source: SettingsError,
    },
    /// The place of the copy of the program has another program.
    #[error(
        "{} is another program; it was not replaced. Move it away and run the command again",
        .0.display()
    )]
    OtherProgram(PathBuf),
    /// A path, or the text of a settings file, is not valid UTF-8.
    #[error("{} is not valid UTF-8", .0.display())]
    NotUtf8(PathBuf),
}
