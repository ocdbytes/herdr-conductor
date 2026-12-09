//! What is the same for every run with agents: the Herdr session, the work
//! folder and the database.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use conductor_core::agent::AgentKind;
use conductor_core::bucket::BucketName;
use conductor_core::id::{HerdrWorkspaceId, IdError, PaneId, SessionId, TerminalId};
use conductor_core::member::NewMember;
use conductor_core::time::Timestamp;
use conductor_core::workspace::NewWorkspace;
use conductor_db::{Addition, Database, database_path, state_dir};
use conductor_fixtures::db::rows;
use conductor_herdr::{SocketClient, with_snapshot};

use crate::agent::{Launch, Side};
use crate::conductor_program;
use crate::error::Error;
use crate::herdr::{Herdr, wait_for};

/// Longest time that the agents of one run may take.
const RUN_TIMEOUT: Duration = Duration::from_secs(900);

/// The Herdr session of the harness with one workspace and two panes, and
/// the folder that the runs work in.
#[derive(Debug)]
pub struct Setup {
    herdr: Herdr,
    work: PathBuf,
    /// The folder of the database.
    state: PathBuf,
    socket: PathBuf,
    database: PathBuf,
    workspace: HerdrWorkspaceId,
    /// The two panes, with their terminals. A run with one real agent uses
    /// the second one.
    panes: [(PaneId, TerminalId); 2],
    model: String,
    /// The `herdr-conductor` program that the agents use.
    program: PathBuf,
}

impl Setup {
    /// Starts the Herdr session and makes the work folder `work`. The
    /// Claude Code agents of the runs use `model`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if `herdr-conductor` is not next to this
    /// program, if the folder cannot be made, if a folder above it has an
    /// instructions file, or if Herdr does not do what the setup asks for.
    pub fn new(work: &Path, model: &str) -> Result<Self, Error> {
        let program = conductor_program()?;
        fs::create_dir_all(work).map_err(Error::file("create", work))?;
        let work = work.canonicalize().map_err(Error::file("find", work))?;
        if let Some(file) = instructions_above(&work) {
            return Err(Error::Setup(format!(
                "the agents would read {}, which is above the work folder: give another \
                 folder with --work",
                file.display()
            )));
        }
        let xdg_state = work.join("state");
        let _ = fs::remove_dir_all(&xdg_state);

        let herdr = Herdr::start(&xdg_state)?;
        let folder = work.display().to_string();
        let created = herdr.call(&[
            "workspace",
            "create",
            "--cwd",
            &folder,
            "--label",
            "benchmark",
            "--no-focus",
        ])?;
        let workspace = created["workspace"]["workspace_id"]
            .as_str()
            .ok_or_else(|| Error::Setup("Herdr did not name the new workspace".to_owned()))?
            .to_owned();
        let first = herdr
            .panes(&workspace)?
            .into_iter()
            .next()
            .ok_or_else(|| Error::Setup("the new workspace has no pane".to_owned()))?
            .0;
        herdr.call(&["pane", "split", &first, "--direction", "right"])?;
        let panes = herdr.panes(&workspace)?;
        let [author, agent] = panes.as_slice() else {
            return Err(Error::Setup(format!(
                "the workspace has {} panes, not 2",
                panes.len()
            )));
        };
        let ids = |(pane, terminal): &(String, String)| {
            Ok((
                PaneId::new(pane.as_str())?,
                TerminalId::new(terminal.as_str())?,
            ))
        };
        let bad_id =
            |error: IdError| Error::Setup(format!("Herdr gave an ID that is not valid: {error}"));

        // The hooks name the database by the socket of the session.
        let socket_file = work.join("socket");
        let _ = fs::remove_file(&socket_file);
        let print = work.join("socket.sh");
        let text = format!(
            "#!/bin/sh\nprintenv HERDR_SOCKET_PATH > '{}'\n",
            socket_file.display()
        );
        write_program(&print, &text)?;
        herdr.run_in_pane(&first, &print)?;
        let socket = wait_for(&socket_file, Duration::from_secs(20))
            .map(PathBuf::from)
            .ok_or_else(|| Error::Setup("the pane did not report its socket".to_owned()))?;
        let home = env::var_os("HOME").ok_or_else(|| Error::Setup("HOME is not set".to_owned()))?;
        let database = database_path(&state_dir(Some(&xdg_state), Path::new(&home)), &socket);
        let state = database
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| Error::Setup("the database has no folder".to_owned()))?;

        Ok(Self {
            workspace: HerdrWorkspaceId::new(workspace).map_err(bad_id)?,
            panes: [ids(author).map_err(bad_id)?, ids(agent).map_err(bad_id)?],
            model: model.to_owned(),
            herdr,
            work,
            state,
            socket,
            database,
            program,
        })
    }

    /// Returns the folder that the runs work in.
    pub fn work(&self) -> &Path {
        &self.work
    }

    /// Makes the scratch repository `tag` empty and returns its folder.
    pub(crate) fn empty_repo(&self, tag: &str) -> Result<PathBuf, Error> {
        let repo = self.work.join(format!("repo-{tag}"));
        let _ = fs::remove_dir_all(&repo);
        let marker = repo.join(".git");
        fs::create_dir_all(&marker).map_err(Error::file("create", &marker))?;
        Ok(repo)
    }

    /// Makes a new database with one bucket whose members are in the two
    /// panes. The first member has the session `author`, if one is given:
    /// then entries can be written in its name.
    pub(crate) fn new_bucket(
        &self,
        kinds: [AgentKind; 2],
        author: Option<&SessionId>,
    ) -> Result<Database, Error> {
        let _ = fs::remove_dir_all(&self.state);
        let mut database = Database::open(&self.database)?;
        let client = SocketClient::new(&self.socket);
        let now = Timestamp::from(SystemTime::now());
        let folder = self.work.join("repo-a").display().to_string();
        // invariant: `main` is a valid name of a bucket.
        let name = BucketName::new("main").expect("a valid name");

        let added: Result<(), conductor_db::Error> = with_snapshot(&client, |herdr| {
            let workspace = NewWorkspace::new(&self.workspace, &folder, "benchmark");
            database.create_bucket(&workspace, &name, herdr, now)?;
            let Some(bucket) = database.buckets()?.first().map(|bucket| bucket.id()) else {
                return Ok(());
            };
            // As the pane does it for an agent that the user adds.
            for (index, ((pane, terminal), kind)) in self.panes.iter().zip(kinds).enumerate() {
                let session = author.filter(|_| index == 0);
                let member = NewMember::new(pane, terminal, session, kind);
                let addition = database.add_member(bucket, &member, herdr, now)?;
                debug_assert_eq!(addition, Addition::Added);
            }
            Ok(())
        })?;
        added?;
        Ok(database)
    }

    /// Returns the rows of `sql` on the database, joined with `+`.
    // The harness reads the tables directly: it measures, and is no part of
    // the plugin.
    pub(crate) fn facts(&self, sql: &str) -> Result<String, Error> {
        rows(&self.database, sql)
            .map(|rows| rows.join("+"))
            .map_err(Error::file("read", &self.database))
    }

    /// Describes an agent of `kind` for the repository `repo`, with
    /// herdr-conductor if `side` has it.
    pub(crate) fn launch<'a>(
        &'a self,
        kind: AgentKind,
        tag: &'a str,
        repo: &'a Path,
        prompt: &'a str,
        side: Side,
    ) -> Launch<'a> {
        let launch = Launch::new(kind, tag, repo, prompt, &self.model);
        if side.has_plugin() {
            launch.with_plugin(&self.program, &self.state)
        } else {
            launch
        }
    }

    /// Starts `launch` in the pane `index`.
    pub(crate) fn start(&self, index: usize, launch: &Launch<'_>) -> Result<(), Error> {
        let script = launch.script(&self.work)?;
        self.herdr
            .run_in_pane(self.panes[index].0.as_str(), &script)
    }

    /// Waits until every agent of `tags` has ended. Returns whether all did
    /// in time.
    pub(crate) fn wait(&self, tags: &[&str]) -> bool {
        let deadline = Instant::now() + RUN_TIMEOUT;
        tags.iter().all(|tag| {
            let left = deadline.saturating_duration_since(Instant::now());
            wait_for(&self.work.join(format!("{tag}.done")), left).is_some()
        })
    }
}

/// The files with instructions that an agent reads from the folders above
/// its repository.
const INSTRUCTIONS: [&str; 4] = [
    "CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
    "AGENTS.override.md",
];

/// Returns an instructions file in `folder` or in a folder above it, if
/// there is one. An agent that works below `folder` would read it in every
/// run.
pub fn instructions_above(folder: &Path) -> Option<PathBuf> {
    folder
        .ancestors()
        .flat_map(|above| INSTRUCTIONS.iter().map(move |name| above.join(name)))
        .find(|file| file.is_file())
}

/// Writes the program `text` to `file` and lets its user run it.
fn write_program(file: &Path, text: &str) -> Result<(), Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::write(file, text).map_err(Error::file("write", file))?;
    fs::set_permissions(file, fs::Permissions::from_mode(0o700))
        .map_err(Error::file("change the mode of", file))
}
