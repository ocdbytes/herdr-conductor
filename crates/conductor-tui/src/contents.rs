//! What the pane shows: the agents, panes, buckets, entries and turns of one
//! workspace, as Herdr and the database report them.

use std::path::{Path, PathBuf};

use conductor_core::bucket::{ArchivedBucket, Bucket, BucketId};
use conductor_core::entry::Entry;
use conductor_core::error::describe;
use conductor_core::id::{HerdrWorkspaceId, PaneId};
use conductor_core::turn::Turn;
use conductor_core::workspace::OpenWorkspace;
use conductor_db::Database;
use conductor_herdr::{Agent, Client, Pane};

use crate::toggle::TERMINAL_TITLE;

/// Most turns of a bucket that the pane shows.
// ponytail: older turns cannot be seen. Add paging if they matter.
const TURNS_SHOWN: usize = 200;

/// What the pane shows about one workspace. It is read again on every pass.
#[derive(Debug)]
pub struct Contents {
    /// The workspace that the contents are of.
    pub workspace: HerdrWorkspaceId,
    /// The name of the workspace that Herdr reports, or its ID if that name
    /// is empty.
    pub name: String,
    /// The agents of the whole Herdr session.
    pub agents: Vec<Agent>,
    /// The panes of the workspace.
    pub panes: Vec<Pane>,
    /// Every bucket of the Herdr session. [`Contents::buckets`] gives
    /// those that the pane shows.
    pub all_buckets: Vec<Bucket>,
    /// The open entries of each bucket that has some.
    pub entries: Vec<(BucketId, Vec<Entry>)>,
    /// The newest turns of the one bucket whose turns were read.
    pub turns: Option<(BucketId, Vec<Turn>)>,
    /// The other open workspaces in the folder of the workspace.
    pub same_folder: Vec<OpenWorkspace>,
    /// The buckets of closed workspaces that were in that folder.
    pub archived: Vec<ArchivedBucket>,
    /// The folder of the workspace: that of its Git worktree, or else the
    /// working directory of a pane in it. Paths that the user types are
    /// named from it.
    pub folder: Option<PathBuf>,
}

/// One thing in the pane that the cursor can be on.
#[derive(Debug, Clone, Copy)]
pub enum Item<'a> {
    /// A bucket.
    Bucket(&'a Bucket),
    /// An agent that is in no bucket.
    Agent(&'a Agent),
}

impl Contents {
    /// Creates the contents of `workspace` from what Herdr and the database
    /// report.
    ///
    /// `agents` and `buckets` are those of the whole Herdr session, `panes`
    /// those of `workspace`. No bucket has entries or turns.
    pub fn new(
        workspace: HerdrWorkspaceId,
        agents: Vec<Agent>,
        panes: Vec<Pane>,
        buckets: Vec<Bucket>,
    ) -> Self {
        Self {
            name: workspace.to_string(),
            workspace,
            agents,
            panes,
            all_buckets: buckets,
            entries: Vec::new(),
            turns: None,
            same_folder: Vec::new(),
            archived: Vec::new(),
            folder: None,
        }
    }

    /// Sets the open entries of `bucket`, in the order in which they are
    /// listed.
    #[must_use]
    pub fn with_entries(mut self, bucket: BucketId, entries: Vec<Entry>) -> Self {
        self.entries.retain(|(id, _)| *id != bucket);
        self.entries.push((bucket, entries));
        self
    }

    /// Returns the open entries of `bucket`, in the order in which they are
    /// listed.
    pub fn entries_of(&self, bucket: BucketId) -> &[Entry] {
        self.entries
            .iter()
            .find(|(id, _)| *id == bucket)
            .map_or(&[], |(_, entries)| entries)
    }

    /// Returns the turns of `bucket`, newest first. It has none if the
    /// turns of another bucket were read.
    pub fn turns_of(&self, bucket: BucketId) -> &[Turn] {
        match &self.turns {
            Some((id, turns)) if *id == bucket => turns,
            _ => &[],
        }
    }

    /// Asks Herdr for its agents and for the panes and the folder of
    /// `workspace`, and the database for its buckets, their open entries,
    /// and the archived buckets of the folder. The newest turns are read
    /// for the bucket `with_turns` only.
    ///
    /// # Errors
    ///
    /// Returns the message to show if Herdr or the database cannot be asked.
    pub fn read(
        client: &impl Client,
        database: &Database,
        workspace: &HerdrWorkspaceId,
        with_turns: Option<BucketId>,
    ) -> Result<Self, String> {
        let agents = client.agent_list().map_err(|error| describe(&error))?;
        let panes = client
            .pane_list(Some(workspace))
            .map_err(|error| describe(&error))?;
        let buckets = database.buckets().map_err(|error| describe(&error))?;
        // ponytail: reads the entries of every bucket on every pass. Read
        // only those of the shown buckets if a pass gets slow.
        let entries = buckets
            .iter()
            .map(|bucket| Ok((bucket.id, database.entries(bucket.id)?)))
            .collect::<Result<_, conductor_db::Error>>()
            .map_err(|error| describe(&error))?;
        let turns = with_turns
            .map(|bucket| Ok((bucket, database.turns(bucket, TURNS_SHOWN)?)))
            .transpose()
            .map_err(|error: conductor_db::Error| describe(&error))?;
        let same_folder = database
            .same_folder_workspaces(workspace)
            .map_err(|error| describe(&error))?;
        let info = client
            .workspace_get(workspace)
            .map_err(|error| describe(&error))?;
        let stored = info.to_new_workspace(first_cwd(&panes)).ok();
        let archived = match &stored {
            Some(stored) => database
                .archived_buckets(stored.folder)
                .map_err(|error| describe(&error))?,
            // No bucket is of a workspace without a folder.
            None => Vec::new(),
        };
        let folder = stored.map(|stored| PathBuf::from(stored.folder));
        // Asked again on every pass, because the user can rename a workspace.
        let name = match info.label.as_str() {
            "" => workspace.to_string(),
            label => label.to_owned(),
        };
        Ok(Self {
            name,
            workspace: workspace.clone(),
            agents,
            panes,
            all_buckets: buckets,
            entries,
            turns,
            same_folder,
            archived,
            folder,
        })
    }

    /// Returns the buckets that the pane shows: those of the workspace, and
    /// every bucket that has a member in one of its panes.
    pub fn buckets(&self) -> impl Iterator<Item = &Bucket> {
        self.all_buckets.iter().filter(|bucket| {
            bucket.workspace.as_ref() == Some(&self.workspace)
                || bucket.members.iter().any(|member| {
                    member
                        .ids
                        .pane_id
                        .as_ref()
                        .is_some_and(|pane| self.has_pane(pane))
                })
        })
    }

    /// Returns the bucket `id`, if the pane shows it.
    pub fn bucket(&self, id: BucketId) -> Option<&Bucket> {
        self.buckets().find(|bucket| bucket.id == id)
    }

    /// Returns what the cursor can be on, in the order shown: the buckets,
    /// then the agents of the workspace that are in no bucket.
    pub fn items(&self) -> Vec<Item<'_>> {
        let buckets: Vec<&Bucket> = self.buckets().collect();
        let member_panes: Vec<&PaneId> = buckets
            .iter()
            .flat_map(|bucket| &bucket.members)
            .filter_map(|member| member.ids.pane_id.as_ref())
            .collect();
        let others = self.agents.iter().filter(|agent| {
            agent.workspace_id == self.workspace && !member_panes.contains(&&agent.pane_id)
        });
        buckets
            .iter()
            .map(|bucket| Item::Bucket(bucket))
            .chain(others.map(Item::Agent))
            .collect()
    }

    /// Returns the agent that Herdr reports in `pane`.
    pub(crate) fn agent_in(&self, pane: &PaneId) -> Option<&Agent> {
        self.agents.iter().find(|agent| &agent.pane_id == pane)
    }

    /// Tells whether `pane` is a pane of the workspace that is shown.
    fn has_pane(&self, pane: &PaneId) -> bool {
        self.panes.iter().any(|known| &known.pane_id == pane)
    }
}

/// Returns the working directory that stands for the folder of a workspace
/// without a worktree: that of its first pane that has one. The pane of the
/// UI does not count, because Herdr starts it in the folder of the plugin.
// ponytail: the hook stores such a workspace with the directory of its
// first agent, which can be another one. Then the buckets are not matched.
pub(crate) fn first_cwd(panes: &[Pane]) -> Option<&Path> {
    panes
        .iter()
        .filter(|pane| pane.terminal_title.as_deref() != Some(TERMINAL_TITLE))
        .find_map(|pane| pane.cwd.as_deref())
}
