//! The boxes of the pane: what each one holds, and what a key does in it.

use conductor_core::agent::AgentKind;
use conductor_core::bucket::{Bucket, BucketId, BucketName};
use conductor_core::delivery::Recipient;
use conductor_core::entry::{Entry, EntryId};
use conductor_core::id::{PaneId, SessionId, TerminalId};
use conductor_core::install::Report;
use conductor_core::member::NewMember;
use conductor_core::turn::{Turn, TurnId};
use conductor_herdr::{Agent, Client};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{Handled, PAGE};
use crate::actions::{
    Io, add_agent, add_agent_to_named, create_bucket, delete_bucket, dismiss_bucket,
    remove_message, rename_bucket,
};
use crate::contents::{Contents, Item};

/// A box that is open over the pane and takes the keys.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dialog {
    /// Asks for the name of a bucket.
    Name {
        /// The bucket that gets the name. Without it, a bucket is created.
        rename: Option<BucketId>,
        /// What the user has typed.
        name: String,
        /// Why the last Enter changed nothing.
        error: Option<String>,
        /// An agent that becomes a member of the bucket once it is created.
        agent: Option<Candidate>,
    },
    /// Asks which bucket an agent goes to.
    Choose {
        /// The agent.
        agent: Candidate,
        /// Position of the cursor in [`Contents::buckets`]. The position
        /// after the last bucket stands for a new bucket.
        cursor: usize,
        /// Why the last Enter changed nothing.
        error: Option<String>,
    },
    /// Asks which agent of the workspace goes to a bucket.
    AddAgent {
        /// The bucket.
        bucket: BucketId,
        /// Position of the cursor in the agents that can be added.
        cursor: usize,
        /// Why the last Enter changed nothing.
        error: Option<String>,
    },
    /// Asks which archived bucket comes back to the workspace.
    Reattach {
        /// Position of the cursor in [`Contents::archived`].
        cursor: usize,
        /// Why the last Enter changed nothing.
        error: Option<String>,
    },
    /// Asks whether to do something that cannot be undone.
    Confirm {
        /// What `y` does.
        action: Action,
    },
    /// Asks for the values of a `doc` entry of the user.
    Doc {
        /// The bucket that gets the entry.
        bucket: BucketId,
        /// The entry that the new one replaces, if any.
        replaces: Option<EntryId>,
        /// What the user has typed, in the order of [`DocField::ALL`].
        values: [String; 4],
        /// The field that takes the typed characters.
        field: DocField,
        /// Why the last Enter changed nothing.
        error: Option<String>,
    },
    /// Shows one entry in full, as it was when the box was opened.
    Entry {
        /// The entry.
        entry: Entry,
        /// The members that the entry reached.
        recipients: Vec<Recipient>,
        /// First line of its text that is shown, counted from 0. It can be
        /// past the last position that still fills the box.
        scroll: u16,
    },
    /// Shows one turn in full, as it was when the box was opened: its final
    /// message and its entries.
    Turn {
        /// The turn.
        turn: Turn,
        /// First line of its text that is shown, as for an entry.
        scroll: u16,
    },
    /// Lists all keys of the pane.
    Help {
        /// First line of the list that is shown, as for an entry.
        scroll: u16,
    },
    /// Shows what the install changes and asks whether to make the changes,
    /// or shows what the install did.
    Install {
        /// What the install command reported: the changes that it would
        /// make, or those that it made. If it printed no report, this is
        /// what it printed, which says why it failed.
        report: Result<Report, String>,
        /// Whether the box shows the exact lines of each file, and not the
        /// files with the key of the pane.
        is_exact: bool,
        /// First line of the box that is shown, as for an entry.
        scroll: u16,
    },
}

/// Something that the user has to confirm, because it cannot be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Action {
    /// Delete a bucket.
    DeleteBucket {
        /// The bucket.
        bucket: BucketId,
        /// The name of the bucket.
        name: String,
    },
    /// Dismiss an archived bucket: it is not offered again.
    DismissBucket {
        /// The bucket.
        bucket: BucketId,
        /// The name of the bucket.
        name: String,
    },
    /// Remove the final message of a turn.
    RemoveMessage {
        /// The turn.
        turn: TurnId,
    },
}

/// A field of the form for a `doc` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocField {
    /// The path of the document.
    Document,
    /// The title.
    Title,
    /// The statement.
    Statement,
    /// The scope.
    Scope,
}

impl DocField {
    /// The fields, in the order in which the form shows them.
    pub const ALL: [Self; 4] = [Self::Document, Self::Title, Self::Statement, Self::Scope];

    /// Returns how the form names the field.
    pub fn label(self) -> &'static str {
        match self {
            Self::Document => "Document",
            Self::Title => "Title",
            Self::Statement => "Statement",
            Self::Scope => "Scope",
        }
    }

    /// Returns the position of the field in [`DocField::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// An agent that the user wants to add to a bucket, as Herdr reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pane: PaneId,
    terminal: TerminalId,
    session: Option<SessionId>,
    kind: AgentKind,
    /// How a message names the agent.
    label: String,
}

/// What a key did in a box.
pub(super) enum Step {
    /// The box stays open.
    Stay(Handled),
    /// The box closes, and the pane shows this text about what was done.
    Done(String),
    /// The box closes, and the pane shows this text about what was not done.
    Failed(String),
    /// The box closes, and nothing was done.
    Cancel,
    /// This box takes the place of the box. Boxed: it is much larger than
    /// the other variants.
    Open(Box<Dialog>),
}

impl Candidate {
    /// Returns how a message names the agent: its pane and its kind.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Returns the pane of the agent.
    pub(crate) fn pane(&self) -> &PaneId {
        &self.pane
    }

    /// Returns the kind of the agent.
    pub(crate) fn kind(&self) -> AgentKind {
        self.kind
    }

    /// Returns the agent as the member that it becomes.
    pub(crate) fn member(&self) -> NewMember<'_> {
        NewMember::new(&self.pane, &self.terminal, self.session.as_ref(), self.kind)
    }

    /// Returns `agent` as a candidate, if its kind can be a member.
    pub(super) fn new(agent: &Agent) -> Option<Self> {
        let kind: AgentKind = agent.kind()?.parse().ok()?;
        Some(Self {
            pane: agent.pane_id().clone(),
            terminal: agent.terminal_id().clone(),
            session: agent.session_id().cloned(),
            kind,
            label: format!("{} ({kind})", agent.pane_id()),
        })
    }
}

/// Returns the agents of the workspace that can be added to a bucket: those
/// that are in none, and whose kind can be a member.
pub(crate) fn candidates(contents: &Contents) -> Vec<Candidate> {
    let items = contents.items();
    let agents = items.iter().filter_map(|item| match item {
        Item::Agent(agent) => Candidate::new(agent),
        Item::Bucket(_) => None,
    });
    agents.collect()
}

/// Handles a key in the box that asks for the name of a bucket. A new
/// bucket gets `agent` as its member, if there is one.
pub(super) fn name_step(
    key: KeyEvent,
    rename: Option<BucketId>,
    name: &mut String,
    error: &mut Option<String>,
    agent: Option<&Candidate>,
    io: &mut Io<'_, impl Client>,
) -> Step {
    match key.code {
        KeyCode::Esc => return Step::Cancel,
        KeyCode::Backspace => {
            name.pop();
        }
        KeyCode::Enter => {
            let result = match rename {
                Some(bucket) => rename_bucket(bucket, name, io),
                None => create_bucket(name, io),
            };
            match (result, agent) {
                // The bucket is there, whether or not the agent joins it.
                (Ok(created), Some(agent)) => {
                    return match add_agent_to_named(agent, name, io) {
                        Ok(added) => Step::Done(format!("{created} {added}")),
                        Err(reason) => Step::Failed(format!("{created} {reason}")),
                    };
                }
                (Ok(message), None) => return Step::Done(message),
                (Err(reason), _) => *error = Some(reason),
            }
        }
        _ => match typed(key) {
            Some(character) => {
                if name.chars().count() < BucketName::MAX_CHARS {
                    name.push(character);
                }
            }
            None => return Step::Stay(Handled::Ignored),
        },
    }
    Step::Stay(Handled::Redraw)
}

/// Returns the character that `key` types. A key with Ctrl or Alt is a
/// command, not a character.
pub(super) fn typed(key: KeyEvent) -> Option<char> {
    let is_command = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match key.code {
        KeyCode::Char(character) if !is_command => Some(character),
        _ => None,
    }
}

/// Handles a key in the form for a `doc` entry, other than Enter: it moves
/// between the fields or changes the text of `field`.
// ponytail: a value has no length limit while it is typed, and the cursor is
// always at its end. Enter names a value that is too long.
pub(super) fn form_step(key: KeyEvent, values: &mut [String; 4], field: &mut DocField) -> Step {
    let (at, count) = (field.index(), DocField::ALL.len());
    match key.code {
        KeyCode::Esc => return Step::Cancel,
        KeyCode::Tab => *field = DocField::ALL[(at + 1) % count],
        KeyCode::BackTab => *field = DocField::ALL[(at + count - 1) % count],
        KeyCode::Down => *field = DocField::ALL[(at + 1).min(count - 1)],
        KeyCode::Up => *field = DocField::ALL[at.saturating_sub(1)],
        KeyCode::Backspace => {
            values[at].pop();
        }
        _ => match typed(key) {
            Some(character) => values[at].push(character),
            None => return Step::Stay(Handled::Ignored),
        },
    }
    Step::Stay(Handled::Redraw)
}

/// Handles a key in the box that asks which bucket `agent` goes to.
pub(super) fn choose_step(
    key: KeyEvent,
    agent: &Candidate,
    cursor: &mut usize,
    error: &mut Option<String>,
    contents: &Contents,
    io: &mut Io<'_, impl Client>,
) -> Step {
    let buckets: Vec<&Bucket> = contents.buckets().collect();
    // The line after the buckets stands for a new bucket.
    if key.code == KeyCode::Enter && *cursor == buckets.len() {
        return Step::Open(Box::new(Dialog::Name {
            rename: None,
            name: String::new(),
            error: None,
            agent: Some(agent.clone()),
        }));
    }
    list_step(
        key,
        cursor,
        error,
        buckets.len() + 1,
        |chosen| match buckets.get(chosen) {
            Some(bucket) => add_agent(agent, bucket, io),
            None => Err("Not added: there is no bucket.".to_owned()),
        },
    )
}

/// Handles a key in a box that lists `len` choices. Enter calls `choose`
/// with the position of the cursor, and the box stays open with the reason
/// if that fails.
pub(super) fn list_step(
    key: KeyEvent,
    cursor: &mut usize,
    error: &mut Option<String>,
    len: usize,
    choose: impl FnOnce(usize) -> Result<String, String>,
) -> Step {
    match key.code {
        KeyCode::Esc => return Step::Cancel,
        KeyCode::Up => *cursor = cursor.saturating_sub(1),
        KeyCode::Down => {
            if *cursor + 1 < len {
                *cursor += 1;
            }
        }
        KeyCode::Enter => match choose(*cursor) {
            Ok(message) => return Step::Done(message),
            Err(reason) => *error = Some(reason),
        },
        _ => return Step::Stay(Handled::Ignored),
    }
    Step::Stay(Handled::Redraw)
}

/// Handles a key in the box that asks whether to do `action`.
pub(super) fn confirm_step(key: KeyEvent, action: &Action, io: &mut Io<'_, impl Client>) -> Step {
    if key.code != KeyCode::Char('y') {
        return Step::Cancel;
    }
    let result = match action {
        Action::DeleteBucket { bucket, name } => delete_bucket(*bucket, name, io),
        Action::DismissBucket { bucket, name } => dismiss_bucket(*bucket, name, io),
        Action::RemoveMessage { turn } => remove_message(*turn, io),
    };
    match result {
        Ok(message) => Step::Done(message),
        Err(message) => Step::Failed(message),
    }
}

/// Handles a key in a box that shows a text in full.
pub(super) fn text_step(key: KeyEvent, scroll: &mut u16) -> Step {
    // Can go past the end of the text; drawing brings it back.
    match key.code {
        KeyCode::Esc | KeyCode::Enter => return Step::Cancel,
        KeyCode::Up => *scroll = scroll.saturating_sub(1),
        KeyCode::Down => *scroll = scroll.saturating_add(1),
        KeyCode::PageUp => *scroll = scroll.saturating_sub(PAGE),
        KeyCode::PageDown => *scroll = scroll.saturating_add(PAGE),
        _ => return Step::Stay(Handled::Ignored),
    }
    Step::Stay(Handled::Redraw)
}
