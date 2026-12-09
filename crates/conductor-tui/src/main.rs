//! Terminal UI of herdr-conductor, shown in a Herdr plugin pane.
//!
//! Herdr starts it from `herdr-plugin.toml`: `herdr-conductor-tui` runs the
//! UI, and `herdr-conductor-tui toggle` opens or closes the UI pane.

use std::env;
use std::io;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime};

use conductor_core::error::describe;
use conductor_core::id::{HerdrWorkspaceId, PaneId};
use conductor_core::install::Report;
use conductor_core::time::Timestamp;
use conductor_db::{Database, session_database_path};
use conductor_herdr::{Client, SocketClient};
use conductor_tui::app::{App, Handled, NO_KEY};
use conductor_tui::contents::{self, Contents};
use conductor_tui::{toggle, ui};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event;
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::SetTitle;

/// Time between two passes. Each pass asks Herdr and the database.
const REFRESH: Duration = Duration::from_secs(1);

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("herdr-conductor-tui: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the UI, or the command that the first argument names.
fn start() -> Result<(), String> {
    let socket = env::var_os("HERDR_SOCKET_PATH").ok_or_else(|| not_set("HERDR_SOCKET_PATH"))?;
    let client = SocketClient::new(&socket);
    let workspace = HerdrWorkspaceId::new(herdr_var("HERDR_WORKSPACE_ID")?)
        .map_err(|error| format!("HERDR_WORKSPACE_ID is not valid: {error}"))?;
    // The pane of the UI itself, or the focused pane for an action.
    let pane = PaneId::new(herdr_var("HERDR_PANE_ID")?)
        .map_err(|error| format!("HERDR_PANE_ID is not valid: {error}"))?;

    match env::args().nth(1).as_deref() {
        None => {
            let mut database = open_database(Path::new(&socket))?;
            ratatui::run(|terminal| run(terminal, &client, &mut database, &pane, &workspace))
                .map_err(|error| format!("the terminal failed: {error}"))
        }
        Some("toggle") => {
            let plugin_id = herdr_var("HERDR_PLUGIN_ID")?;
            toggle::toggle(&client, &plugin_id, &workspace, &pane).map_err(|error| describe(&error))
        }
        Some(other) => Err(format!(
            "unknown command `{other}`; usage: herdr-conductor-tui [toggle]"
        )),
    }
}

/// Opens the database of the Herdr session whose server listens on `socket`.
fn open_database(socket: &Path) -> Result<Database, String> {
    let file = session_database_path(socket).ok_or("HOME is not set")?;
    Database::open(&file).map_err(|error| {
        format!(
            "cannot open the database {}: {}",
            file.display(),
            describe(&error)
        )
    })
}

/// Returns the value of an environment variable that Herdr sets.
fn herdr_var(name: &str) -> Result<String, String> {
    env::var(name).map_err(|_| not_set(name))
}

fn not_set(name: &str) -> String {
    format!("{name} is not set; Herdr sets it for its panes and plugin commands")
}

/// Draws the pane and handles its keys until the user quits.
fn run(
    terminal: &mut DefaultTerminal,
    client: &impl Client,
    database: &mut Database,
    pane: &PaneId,
    launch_workspace: &HerdrWorkspaceId,
) -> io::Result<()> {
    // The toggle finds the UI pane by this title.
    execute!(io::stdout(), SetTitle(toggle::TERMINAL_TITLE))?;
    let mut app = App::new();
    // Checked once: the install changes only when the user runs it.
    app.set_install_needed(install_is_needed());
    if let Ok(home) = env::var("HOME") {
        app.set_home(home);
    }
    loop {
        // ponytail: the requests block the UI for up to the client timeout
        // each. Move them to a thread if key presses feel slow.
        //
        // The user can move the pane to another workspace.
        let workspace = client.pane_get(pane).map_or_else(
            |_| launch_workspace.clone(),
            |pane| pane.workspace_id().clone(),
        );
        // Asked again on every pass, because the user can rename a workspace.
        let name = contents::workspace_name(client, &workspace);
        let contents = Contents::read(client, database, &workspace, app.bucket_with_turns());
        let mut draw = |app: &mut App| {
            terminal
                .draw(|frame| ui::draw(frame, &name, &contents, app, now()))
                .map(|_| ())
        };
        draw(&mut app)?;

        // Only a key that needs a new read ends the wait, so a held key
        // cannot flood Herdr with requests.
        let next_pass = Instant::now() + REFRESH;
        while event::poll(next_pass.saturating_duration_since(Instant::now()))? {
            let event = event::read()?;
            let shown = contents.as_ref().ok();
            match app.handle(&event, shown, client, database, now()) {
                Handled::Quit => return Ok(()),
                Handled::Reload => break,
                Handled::Redraw => {
                    draw(&mut app)?;
                }
                Handled::PreviewInstall => {
                    let changes = install("--dry-run", app.install_key());
                    app.show_install(changes);
                    draw(&mut app)?;
                }
                Handled::Install => {
                    let result = install("--yes", app.install_key());
                    app.show_install(result);
                    app.set_install_needed(install_is_needed());
                    draw(&mut app)?;
                }
                Handled::Ignored => {}
            }
        }
    }
}

/// Runs `herdr-conductor install` with `option` and returns what it prints:
/// its report for a program, or why it failed. The install binds `key` to
/// the pane, and no key if `key` is [`NO_KEY`].
///
/// The program is the one in the folder of this program, which is the
/// folder of the plugin. It is the same command that the user can run in a
/// shell.
fn install(option: &str, key: &str) -> String {
    let key: &[&str] = if key == NO_KEY {
        &["--no-key"]
    } else {
        &["--key", key]
    };
    let output = env::current_exe().and_then(|pane_program| {
        Command::new(pane_program.with_file_name("herdr-conductor"))
            .args(["install", option, "--report"])
            .args(key)
            .stdin(Stdio::null())
            .output()
    });
    match output {
        Ok(output) => format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(error) => format!("The install command cannot be run: {error}."),
    }
}

/// Tells whether the install of the hooks has something to change. It asks
/// the install command, which then changes nothing. The key of the pane
/// does not count: the user can do without one.
fn install_is_needed() -> bool {
    let report = install("--dry-run", NO_KEY).parse::<Report>();
    // A command that fails is not installed either.
    !report.is_ok_and(|report| report.is_empty())
}

fn now() -> Timestamp {
    Timestamp::from(SystemTime::now())
}
