//! The `herdr-conductor` command: what agents and agent hooks run.
//!
//! A hook command always exits with code 0 and prints no error: an agent
//! reads the output and the exit code of its hooks. Errors go to a log file.

use std::env;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::time::SystemTime;

use clap::{Parser, Subcommand};
use conductor_cli::hook::Invocation;
use conductor_cli::install::{Action, Environment};
use conductor_cli::write::WriteArgs;
use conductor_cli::{get, hook, install, reconcile, write};
use conductor_core::agent::AgentKind;
use conductor_core::entry::EntryId;
use conductor_core::error::describe;
use conductor_core::id::{PaneId, SessionId};
use conductor_core::install::PaneKey;
use conductor_core::member::Caller;
use conductor_core::report;
use conductor_core::time::Timestamp;
use conductor_db::{Database, session_database_path};
use conductor_herdr::SocketClient;

/// Longest hook input that is read, in bytes.
const MAX_INPUT_LEN: u64 = 4 * 1024 * 1024;

/// A shared context layer for the agents of one Herdr workspace.
#[derive(Debug, Parser)]
#[command(name = "herdr-conductor", version, long_version = install::LONG_VERSION)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Commands for agent hooks. They always exit with code 0; an error is
    /// written to the error log.
    Hook(HookArgs),
    /// Brings the database in line with the panes and workspaces that Herdr
    /// has now. Herdr runs this when its server starts.
    Reconcile,
    /// Writes an entry into the bucket of the agent that runs the command.
    /// Prints the ID of the entry. If the entry is not stored, the command
    /// prints one line that says why and fails.
    Write(WriteArgs),
    /// Reads the entries of the bucket of the agent that runs the command.
    /// Without an ID it lists the open entries, one line each: ID, kind,
    /// title and scope. With an ID it prints that entry in full.
    Get {
        /// The ID of the entry to print in full.
        id: Option<EntryId>,
    },
    /// Installs herdr-conductor for the agents of this user: copies this program
    /// to `~/.local/bin/herdr-conductor`, adds its hooks to the settings of
    /// Claude Code and of Codex, and adds a key for the Conductor pane to the
    /// configuration of Herdr. Shows the changes and asks before it makes
    /// them. Only entries of herdr-conductor are changed.
    Install(InstallArgs),
    /// Removes what `herdr-conductor install` added: its hook entries, the folder
    /// that it let the Codex sandbox write, the key of the pane, and the copy
    /// of the program.
    Uninstall(ApplyArgs),
    /// Replaces the installed copy of this program if this one differs, and
    /// does nothing if herdr-conductor is not installed. Herdr runs this when its
    /// server starts.
    Refresh,
    /// Prints numbers about the buckets of this Herdr session: how many
    /// turns wrote an entry, and how many entries reached another agent, as
    /// a title or in full.
    Report,
}

#[derive(Debug, clap::Args)]
struct InstallArgs {
    #[command(flatten)]
    apply: ApplyArgs,
    /// The key that opens and closes the Conductor pane, as the
    /// configuration of Herdr writes a key.
    #[arg(long, default_value = PaneKey::DEFAULT, conflicts_with = "no_key")]
    key: PaneKey,
    /// Adds no key for the pane.
    #[arg(long)]
    no_key: bool,
}

#[derive(Debug, clap::Args)]
struct ApplyArgs {
    /// Makes the changes without asking.
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
    /// Shows the changes and makes none.
    #[arg(long)]
    dry_run: bool,
    /// Prints the changes as records for a program to read, one on each
    /// line, and never asks: without --yes, no change is made.
    #[arg(long)]
    report: bool,
}

#[derive(Debug, clap::Args)]
struct HookArgs {
    /// The event that runs the hook. The hook reads the hook input of the
    /// agent from the standard input.
    event: HookEvent,
    #[arg(long, help = agent_help())]
    agent: AgentKind,
}

/// An event of an agent that runs a hook.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum HookEvent {
    /// The start of an agent session.
    Start,
    /// Before an agent uses a tool.
    Tool,
    /// The end of a turn of an agent. The hook prints nothing.
    Stop,
}

/// Returns the help text of `--agent`, with the names of all kinds.
fn agent_help() -> String {
    let kinds = AgentKind::ALL.map(AgentKind::as_str).join(", ");
    format!("The kind of agent that runs the hook: {kinds}")
}

fn main() -> ExitCode {
    let cli = Cli::try_parse().unwrap_or_else(|error| exit_on_arguments(&error));
    let (command, result) = match cli.command {
        Command::Hook(args) => {
            run_hook(&args);
            return ExitCode::SUCCESS;
        }
        Command::Reconcile => ("reconcile", run_reconcile()),
        Command::Write(args) => ("write", run_write(&args)),
        Command::Get { id } => ("get", run_get(id)),
        Command::Install(args) => {
            let key = (!args.no_key).then_some(&args.key);
            ("install", run_install(Action::Install, key, &args.apply))
        }
        Command::Uninstall(args) => ("uninstall", run_install(Action::Uninstall, None, &args)),
        Command::Refresh => ("refresh", run_refresh()),
        Command::Report => ("report", run_report()),
    };
    // Herdr or the user runs these commands, so an error is printed.
    result.unwrap_or_else(|error| {
        eprintln!("herdr-conductor {command}: {}", describe(error.as_ref()));
        ExitCode::FAILURE
    })
}

/// Ends the process for arguments that clap did not accept.
///
/// Wrong arguments of a hook command go to the error log and exit with code
/// 0: an agent can read another exit code of a hook as "block the action"
/// ([`Harness`](conductor_core::agent::Harness)).
fn exit_on_arguments(error: &clap::Error) -> ! {
    // `args_os`: `args` panics on an argument that is not valid Unicode, and
    // a hook must not fail.
    let is_hook = env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == "hook");
    // `use_stderr` is false for `--help` and `--version`.
    if is_hook && error.use_stderr() {
        if let Some(herdr) = HerdrEnv::read() {
            herdr.log("hook", error);
        }
        process::exit(0);
    }
    error.exit()
}

/// Runs a hook command. An error becomes one line in the error log.
fn run_hook(args: &HookArgs) {
    // Without the Herdr variables the agent is not in a Herdr pane.
    let Some(herdr) = HerdrEnv::read() else {
        return;
    };
    if let Err(error) = hook(&herdr, args) {
        let command = match args.event {
            HookEvent::Start => "hook start",
            HookEvent::Tool => "hook tool",
            HookEvent::Stop => "hook stop",
        };
        herdr.log(command, error.as_ref());
    }
}

/// Runs the reconcile command.
fn run_reconcile() -> Result<ExitCode, Box<dyn Error>> {
    let herdr = HerdrEnv::read().ok_or("the variables that Herdr sets are missing")?;
    let client = SocketClient::new(&herdr.socket);
    let mut database = Database::open(&herdr.database)?;
    reconcile::run(&client, &mut database, now())?;
    Ok(ExitCode::SUCCESS)
}

/// Runs the write command and prints the ID of the stored entry.
fn run_write(args: &WriteArgs) -> Result<ExitCode, Box<dyn Error>> {
    run_for_agent(|caller, database| {
        let cwd = env::current_dir()?;
        let id = write::run(args, caller, &cwd, database, now())?;
        Ok(format!("stored entry {id}\n"))
    })
}

/// Runs the get command: prints the entry list, or `entry` in full.
fn run_get(entry: Option<EntryId>) -> Result<ExitCode, Box<dyn Error>> {
    run_for_agent(|caller, database| Ok(get::run(entry, caller, database, now())?))
}

/// Runs the install or the uninstall command: shows the changes, asks, and
/// makes them. An install binds `key` to the pane.
fn run_install(
    action: Action,
    key: Option<&PaneKey>,
    args: &ApplyArgs,
) -> Result<ExitCode, Box<dyn Error>> {
    let plan = install::plan(action, key, &install_environment()?)?;
    if args.report {
        let is_done = args.yes && !plan.is_empty();
        if is_done {
            plan.apply()?;
        }
        println!("{}", plan.report(is_done));
        return Ok(ExitCode::SUCCESS);
    }
    // Colours only for a person at a terminal (https://no-color.org).
    let is_colored = io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none();
    let show = |text: &str| {
        if is_colored {
            print!("{}", install::colored(text));
        } else {
            print!("{text}");
        }
    };
    show(&plan.preview());
    if !plan.is_empty() && !args.dry_run {
        if !args.yes && !confirmed()? {
            println!("Nothing was changed.");
            return Ok(ExitCode::FAILURE);
        }
        let backups = plan.apply()?;
        show("Done.\n");
        for backup in backups {
            println!("The file from before is {}.", backup.display());
        }
    }
    for note in plan.notes() {
        show(&format!("\n{note}\n"));
    }
    Ok(ExitCode::SUCCESS)
}

/// Asks the user whether to make the changes. Without a terminal there is
/// nobody to ask, and the answer is no.
fn confirmed() -> io::Result<bool> {
    if !io::stdin().is_terminal() {
        println!("\nRun the command with --yes to make these changes.");
        return Ok(false);
    }
    print!("\nMake these changes? [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes"))
}

/// Runs the refresh command.
fn run_refresh() -> Result<ExitCode, Box<dyn Error>> {
    install::refresh(&install_environment()?)?;
    Ok(ExitCode::SUCCESS)
}

/// Runs the report command and prints its text.
fn run_report() -> Result<ExitCode, Box<dyn Error>> {
    let herdr = HerdrEnv::read().ok_or("the variables that Herdr sets are missing")?;
    let database = Database::open(&herdr.database)?;
    print!("{}", report::text(&database.report()?));
    Ok(ExitCode::SUCCESS)
}

/// Reads what the install commands need from the environment.
fn install_environment() -> Result<Environment, Box<dyn Error>> {
    let home = env::var_os("HOME").ok_or("HOME is not set")?;
    let mut environment = Environment::new(home, env::current_exe()?);
    // The install looks up the names that it knows. An empty value counts as
    // not set.
    for (name, value) in env::vars_os() {
        if let Some(name) = name.to_str().filter(|_| !value.is_empty()) {
            environment = environment.with_variable(name, value);
        }
    }
    Ok(environment)
}

/// Runs `run` for the agent that started the process and prints its text.
fn run_for_agent(
    run: impl FnOnce(&Caller<'_>, &mut Database) -> Result<String, Box<dyn Error>>,
) -> Result<ExitCode, Box<dyn Error>> {
    let herdr = HerdrEnv::read().ok_or("the variables that Herdr sets are missing")?;
    // Each agent kind gives its session ID in a variable of its own.
    let session = AgentKind::ALL
        .iter()
        .find_map(|kind| env::var(kind.harness().session_variable()).ok())
        .and_then(|id| SessionId::new(id).ok());
    let pane = herdr.pane.as_deref().and_then(|id| PaneId::new(id).ok());
    let caller = Caller::new(session.as_ref(), pane.as_ref());
    let mut database = Database::open(&herdr.database)?;
    print!("{}", run(&caller, &mut database)?);
    Ok(ExitCode::SUCCESS)
}

/// Reads the input and the environment of a hook, runs it and prints its
/// answer.
///
/// The stop hook prints nothing, which changes nothing for the agent
/// ([`Harness`](conductor_core::agent::Harness)).
fn hook(herdr: &HerdrEnv, args: &HookArgs) -> Result<(), Box<dyn Error>> {
    // An agent always runs in a pane, so no pane ID means no agent.
    let Some(pane) = &herdr.pane else {
        return Ok(());
    };
    let mut input = String::new();
    io::stdin().take(MAX_INPUT_LEN).read_to_string(&mut input)?;
    let pane = PaneId::new(pane.as_str())?;
    // The text names this program by its path, so it need not be on `PATH`.
    let program = env::current_exe()?;
    let invocation = Invocation::new(&pane, args.agent, &program);
    let mut database = Database::open(&herdr.database)?;
    let answer = match args.event {
        HookEvent::Start => {
            // Set when another agent started this process in its shell tool.
            let outer_session = AgentKind::ALL
                .iter()
                .filter_map(|kind| kind.harness().inherited_session_variable())
                .find_map(|name| env::var(name).ok())
                .and_then(|id| SessionId::new(id).ok());
            let invocation = invocation.with_outer_session(outer_session.as_ref());
            let client = SocketClient::new(&herdr.socket);
            let start = hook::start(&input, &invocation, &client, &mut database, now())?;
            start.answer().map(str::to_owned)
        }
        HookEvent::Tool => hook::tool(&input, &invocation, &mut database, now())?,
        HookEvent::Stop => {
            hook::stop(&input, &invocation, &mut database, now())?;
            None
        }
    };
    if let Some(answer) = answer {
        // `print!` would panic if the agent has closed the pipe.
        io::stdout().write_all(answer.as_bytes())?;
    }
    Ok(())
}

/// What a command reads from the environment that Herdr gives it.
struct HerdrEnv {
    /// `HERDR_SOCKET_PATH`: the socket of the Herdr server.
    socket: PathBuf,
    /// `HERDR_PANE_ID` at process start. A plugin command can have none.
    pane: Option<String>,
    /// The database file of the Herdr session.
    database: PathBuf,
    /// The error log of the Herdr session, next to the database.
    log: PathBuf,
}

impl HerdrEnv {
    /// Returns the environment, or `None` if Herdr did not start the process.
    fn read() -> Option<Self> {
        if env::var_os("HERDR_ENV")? != "1" {
            return None;
        }
        let socket = PathBuf::from(env::var_os("HERDR_SOCKET_PATH")?);
        let pane = env::var("HERDR_PANE_ID").ok();
        let database = session_database_path(&socket)?;
        Some(Self {
            socket,
            pane,
            log: database.with_extension("log"),
            database,
        })
    }

    /// Appends one line about `error` to the error log. A failure is ignored.
    fn log(&self, command: &str, error: &(dyn Error + 'static)) {
        // The log has one line per error.
        let message = describe(error).replace('\n', " ");
        let line = format!("{} {command}: {message}\n", now().as_unix_millis());
        let _ = append(&self.log, &line);
    }
}

/// Appends `text` to the file at `path`. Creates the file and its folder.
/// Only the user can read and write a file that is created here, as for the
/// database next to it.
fn append(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

fn now() -> Timestamp {
    Timestamp::from(SystemTime::now())
}
