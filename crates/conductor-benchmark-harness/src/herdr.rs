//! The Herdr session that the harness starts for itself.

use std::env;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::Error;

/// The Herdr session that the harness starts and deletes.
pub const SESSION: &str = "conductor-benchmark";

/// The variables that Herdr sets in its panes. A `herdr` command of the
/// harness must not go to the session that the harness itself runs in.
const HERDR_VARIABLES: [&str; 7] = [
    "HERDR_ENV",
    "HERDR_PANE_ID",
    "HERDR_TAB_ID",
    "HERDR_WORKSPACE_ID",
    "HERDR_SOCKET_PATH",
    "HERDR_SESSION",
    "HERDR_BIN_PATH",
];

/// The Herdr session of the harness. It is stopped and deleted on drop.
#[derive(Debug)]
pub struct Herdr {
    server: Child,
}

impl Herdr {
    /// Starts the server, with `state` as the folder for state files.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if `herdr` cannot be started, or if its server
    /// does not answer in time.
    pub fn start(state: &Path) -> Result<Self, Error> {
        let mut command = Command::new("herdr");
        command
            .args(["--session", SESSION, "server"])
            .env_clear()
            .env("XDG_STATE_HOME", state)
            .env("TERM", "xterm-256color")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for name in ["HOME", "USER", "LOGNAME", "SHELL", "PATH", "LANG", "TMPDIR"] {
            if let Some(value) = env::var_os(name) {
                command.env(name, value);
            }
        }
        let server = command.spawn().map_err(spawn_error("herdr"))?;
        // From here on, a failure stops and deletes the session.
        let herdr = Self { server };
        let deadline = Instant::now() + Duration::from_secs(20);
        while !session_command(&["pane", "list"])
            .output()
            .is_ok_and(|output| output.status.success())
        {
            if Instant::now() >= deadline {
                return Err(Error::Setup("the Herdr server does not answer".to_owned()));
            }
            thread::sleep(Duration::from_millis(300));
        }
        Ok(herdr)
    }

    /// Runs `herdr` with `arguments` in the session and returns the `result`
    /// of its reply. A command that prints no JSON has the result `null`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the command cannot be started or fails.
    pub fn call(&self, arguments: &[&str]) -> Result<Value, Error> {
        let output = session_command(arguments)
            .output()
            .map_err(spawn_error("herdr"))?;
        if !output.status.success() {
            return Err(Error::Herdr {
                arguments: arguments.join(" "),
                message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        Ok(reply["result"].clone())
    }

    /// Returns the ID and the terminal ID of each pane of `workspace`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if Herdr cannot be asked, or if its reply has no
    /// list of panes.
    pub fn panes(&self, workspace: &str) -> Result<Vec<(String, String)>, Error> {
        let reply = self.call(&["pane", "list"])?;
        let text = |value: &Value| value.as_str().map(str::to_owned);
        reply["panes"]
            .as_array()
            .ok_or_else(|| Error::Setup("Herdr listed no panes".to_owned()))?
            .iter()
            .filter(|pane| pane["workspace_id"] == workspace)
            .map(|pane| Some((text(&pane["pane_id"])?, text(&pane["terminal_id"])?)))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| Error::Setup("a pane of Herdr has no ID".to_owned()))
    }

    /// Runs the program `script` in `pane`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the command cannot be started or fails.
    pub fn run_in_pane(&self, pane: &str, script: &Path) -> Result<(), Error> {
        let script = script.display().to_string();
        self.call(&["pane", "run", pane, &script]).map(drop)
    }
}

impl Drop for Herdr {
    fn drop(&mut self) {
        let _ = plain_command().args(["session", "stop", SESSION]).output();
        // The server of this session ends after the stop; if it does not, it
        // is ended here.
        let deadline = Instant::now() + Duration::from_secs(10);
        while matches!(self.server.try_wait(), Ok(None)) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(200));
        }
        let _ = self.server.kill();
        let _ = self.server.wait();
        let _ = plain_command()
            .args(["session", "delete", SESSION])
            .output();
    }
}

/// Returns the conversion of the error of a program that did not start.
pub(crate) fn spawn_error(program: &str) -> impl FnOnce(std::io::Error) -> Error {
    let program = program.to_owned();
    move |source| Error::Spawn { program, source }
}

/// Returns a `herdr` command that does not see the session of this process.
fn plain_command() -> Command {
    let mut command = Command::new("herdr");
    for name in HERDR_VARIABLES {
        command.env_remove(name);
    }
    command
}

/// Returns a `herdr` command for the session of the harness.
fn session_command(arguments: &[&str]) -> Command {
    let mut command = plain_command();
    command.args(["--session", SESSION]).args(arguments);
    command
}

/// Waits until the file `path` has content, and returns it without the
/// spaces around it. Returns `None` after `timeout`.
pub fn wait_for(path: &Path, timeout: Duration) -> Option<String> {
    let deadline = Instant::now() + timeout;
    loop {
        match fs::read_to_string(path) {
            Ok(text) if !text.trim().is_empty() => return Some(text.trim().to_owned()),
            _ if Instant::now() >= deadline => return None,
            _ => thread::sleep(Duration::from_millis(300)),
        }
    }
}
