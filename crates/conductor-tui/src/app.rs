//! What the pane remembers between two key presses, and what a key does.

use conductor_core::bucket::BucketId;
use conductor_core::install::{KeyState, PaneKey, Report};
use conductor_core::time::Timestamp;
use conductor_db::Database;
use conductor_herdr::Client;
use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers};

use crate::actions::{Io, add_agent, reattach_bucket, write_doc};
use crate::contents::Contents;
use dialog::{Step, choose_step, confirm_step, form_step, list_step, name_step, text_step, typed};
use screens::tab_len;

mod dialog;
mod screens;

pub(crate) use dialog::candidates;
pub use dialog::{Action, Candidate, Dialog, DocField};

/// Number of lines that the Page Up and Page Down keys scroll.
const PAGE: u16 = 10;

/// What the user types in the box of the install to get no key for the pane.
pub const NO_KEY: &str = "none";

/// The state of the pane.
#[derive(Debug, Default)]
pub struct App {
    screen: Screen,
    /// First line of the first screen that is shown.
    scroll: u16,
    /// Position of the cursor in [`Contents::items`].
    cursor: usize,
    /// Whether the cursor has moved since the pane was drawn.
    follow: bool,
    dialog: Option<Dialog>,
    message: Option<String>,
    message_kind: MessageKind,
    /// The home folder of the user, which a path is shown from.
    home: Option<String>,
    /// Whether the install has something to change.
    install_needed: bool,
    /// What the user has typed as the key that the install binds to the
    /// pane. Empty for the usual key.
    typed_key: String,
}

/// What the message of the pane is about.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MessageKind {
    /// A key did nothing, and the message says what to do first.
    #[default]
    Hint,
    /// An action was done.
    Done,
    /// An action was not done.
    Failed,
}

/// Which of its screens the pane shows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Screen {
    /// The buckets of the workspace and the agents that are in no bucket.
    #[default]
    Buckets,
    /// One tab of one bucket.
    Bucket {
        /// The bucket.
        bucket: BucketId,
        /// The tab that is open.
        tab: Tab,
        /// Position of the cursor in the list of the tab.
        cursor: usize,
    },
}

/// A tab of the screen of one bucket, in the order of the Tab key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Tab {
    /// Its open entries ([`Contents::entries_of`]).
    Entries,
    /// Its turns ([`Contents::turns_of`]).
    Turns,
    /// Its members.
    Members,
}

/// What the caller must do after [`App::handle`].
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handled {
    /// End the program.
    Quit,
    /// Draw again. What was read from Herdr and the database is still right.
    Redraw,
    /// Read again, then draw: the database was changed, or the pane shows a
    /// list that was not read.
    Reload,
    /// Run the install command so that it only reports its changes, give
    /// what it prints to [`App::show_install`], then draw.
    PreviewInstall,
    /// Run the install command so that it makes its changes, give what it
    /// prints to [`App::show_install`], then draw.
    Install,
    /// Nothing.
    Ignored,
}

impl App {
    /// Creates the state of a pane that was just opened.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the screen that the pane shows.
    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Returns the first line of the first screen that is shown, counted
    /// from 0.
    pub fn scroll(&self) -> u16 {
        self.scroll
    }

    /// Returns the bucket whose turns the pane shows. Only its turns have to
    /// be read ([`Contents::read`]).
    pub fn bucket_with_turns(&self) -> Option<BucketId> {
        match self.screen {
            Screen::Bucket {
                bucket,
                tab: Tab::Turns,
                ..
            } => Some(bucket),
            _ => None,
        }
    }

    /// Returns the position of the cursor in [`Contents::items`].
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Tells whether the cursor has moved since the first screen was drawn, so
    /// that the next drawing must bring it into view.
    pub fn follows_cursor(&self) -> bool {
        self.follow
    }

    /// Records the scroll position at which the first screen was drawn.
    pub(crate) fn buckets_drawn(&mut self, scroll: u16) {
        self.scroll = scroll;
        self.follow = false;
    }

    /// Records the scroll position at which a box with a text was drawn.
    pub(crate) fn text_drawn(&mut self, scroll: u16) {
        if let Some(
            Dialog::Entry { scroll: shown, .. }
            | Dialog::Turn { scroll: shown, .. }
            | Dialog::Help { scroll: shown }
            | Dialog::Install { scroll: shown, .. },
        ) = &mut self.dialog
        {
            *shown = scroll;
        }
    }

    /// Tells whether the install has something to change, so that the pane
    /// says how to run it.
    pub fn install_is_needed(&self) -> bool {
        self.install_needed
    }

    /// Returns the key that the install binds to the pane: what the user
    /// has typed in the box of the install, or the usual key. [`NO_KEY`]
    /// stands for no key.
    pub fn install_key(&self) -> &str {
        if self.typed_key.is_empty() {
            PaneKey::DEFAULT
        } else {
            &self.typed_key
        }
    }

    /// Returns what the user has typed as the key of the pane.
    pub fn typed_key(&self) -> &str {
        &self.typed_key
    }

    /// Sets whether the install has something to change.
    pub fn set_install_needed(&mut self, needed: bool) {
        self.install_needed = needed;
    }

    /// Sets the home folder of the user. The box of the install shows a
    /// path in it from `~`.
    pub fn set_home(&mut self, home: impl Into<String>) {
        self.home = Some(home.into());
    }

    /// Returns the home folder of the user, if it was set.
    pub(crate) fn home(&self) -> Option<&str> {
        self.home.as_deref()
    }

    /// Opens the box of the install with `output`, what the install command
    /// printed for a program (`--report`).
    ///
    /// The box shows the changes and asks whether to make them, or shows
    /// what was done. An output that is no report is shown as it is, from
    /// its end: it says why the command failed.
    pub fn show_install(&mut self, output: impl Into<String>) {
        let output = output.into();
        let report = match output.parse::<Report>() {
            Ok(report) => Ok(report),
            Err(_) => Err(output),
        };
        self.dialog = Some(Dialog::Install {
            // Drawing brings it back to the last position.
            scroll: if report.is_ok() { 0 } else { u16::MAX },
            report,
            is_exact: false,
        });
    }

    /// Brings the state in line with `contents`, which can have changed
    /// since the last key: a list can be shorter, and the pane can have
    /// moved to a workspace that does not show the bucket of a list.
    pub(crate) fn sync(&mut self, contents: &Contents) {
        let last = |len: usize| len.saturating_sub(1);
        if let Screen::Bucket { bucket, .. } = self.screen
            && contents.bucket(bucket).is_none()
        {
            self.screen = Screen::Buckets;
        }
        self.cursor = self.cursor.min(last(contents.items().len()));
        if let Screen::Bucket {
            bucket,
            tab,
            cursor,
        } = &mut self.screen
        {
            *cursor = (*cursor).min(last(tab_len(contents, *bucket, *tab)));
        }
        match &mut self.dialog {
            // The position after the last bucket stands for a new bucket.
            Some(Dialog::Choose { cursor, .. }) => {
                *cursor = (*cursor).min(contents.buckets().count());
            }
            Some(Dialog::Reattach { cursor, .. }) => {
                *cursor = (*cursor).min(last(contents.archived().len()));
            }
            _ => {}
        }
    }

    /// Returns the result of the last action, or a hint about a key that did
    /// nothing, to show until the next key.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Returns what the message is about.
    pub fn message_kind(&self) -> MessageKind {
        self.message_kind
    }

    /// Returns the box that is open, if one is open.
    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref()
    }

    /// Changes the state for one event from the terminal.
    ///
    /// Keys on the screen with the buckets, while no box is open:
    ///
    /// | Key | Effect |
    /// |---|---|
    /// | `q`, Ctrl-C | quit |
    /// | Up, Down | move the cursor over buckets and agents in no bucket |
    /// | Page Up, Page Down | scroll the first screen |
    /// | Enter | on a bucket: show its entries |
    /// | `t` | on a bucket: show its turns |
    /// | `n` | ask for the name of a new bucket |
    /// | `o` | ask which archived bucket of the folder comes back; `d` in that box asks whether to dismiss one |
    /// | `i` | show what the install changes, and ask whether to run it |
    /// | `a` | on an agent: ask which bucket it goes to, or whether to a new one |
    /// | `r` | on a bucket: ask for its new name |
    /// | `d` | on a bucket: ask whether to delete it |
    ///
    /// Keys on the screen with the entries, the turns or the members of a
    /// bucket:
    ///
    /// | Key | Effect |
    /// |---|---|
    /// | `q`, Ctrl-C | quit |
    /// | Up, Down, Page Up, Page Down | move the cursor over the list |
    /// | Enter | show the entry or the turn in full, in a box |
    /// | `n` | on the entries: ask for the values of a new `doc` entry |
    /// | `r` | on a `doc` entry: ask for the values of its replacement |
    /// | `d` | on a turn: ask whether to remove its final message |
    /// | `a` | on the members: ask which agent of the workspace goes to the bucket |
    /// | Tab | go from the entries to the turns, then to the members, then to the entries again |
    /// | Esc | go back to the buckets |
    ///
    /// On every screen, `?` lists all keys in a box.
    ///
    /// An open box takes all keys: Enter (`y` in a box that asks) does what
    /// the box asks for, Esc closes it, Ctrl-C quits. In a box with a text
    /// (an entry, a turn, the install), the arrow and page keys scroll the
    /// text. Enter closes such a box too, unless the box asks whether to
    /// install. In that box, typed characters change the key that the
    /// install binds to the pane, and Tab shows the exact lines that the
    /// install adds, or the files again. In the box of a turn, `d` asks
    /// whether to remove its final message. In the form for a `doc` entry, Tab,
    /// Shift-Tab and the arrow keys move between the fields.
    ///
    /// `contents` is what the pane shows now, if it could be read. While it
    /// cannot be read, the pane shows only the reason, and only `q` and
    /// Ctrl-C do something. `now` is the time stored with a change. Only a
    /// key that does what a box asks for calls `herdr` and writes to
    /// `database`. Enter on an entry reads from `database` which members the
    /// entry reached.
    pub fn handle(
        &mut self,
        event: &Event,
        contents: Option<&Contents>,
        herdr: &impl Client,
        database: &mut Database,
        now: Timestamp,
    ) -> Handled {
        let Some(key) = event.as_key_press_event() else {
            return if matches!(event, Event::Resize(..)) {
                Handled::Redraw
            } else {
                Handled::Ignored
            };
        };
        // In raw mode, Ctrl-C arrives as a key, not as a signal.
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Handled::Quit;
        }
        // A message is about the key before this one.
        let had_message = self.message.take().is_some();
        self.message_kind = MessageKind::Hint;

        // No box is drawn then, so no key may open one or reach one.
        let Some(contents) = contents else {
            return match key.code {
                KeyCode::Char('q') => Handled::Quit,
                _ if had_message => Handled::Redraw,
                _ => Handled::Ignored,
            };
        };
        self.sync(contents);

        let handled = match self.dialog.take() {
            None if key.code == KeyCode::Char('?') => {
                self.dialog = Some(Dialog::Help { scroll: 0 });
                Handled::Redraw
            }
            None => match self.screen {
                Screen::Buckets => self.handle_on_buckets(key, contents),
                Screen::Bucket {
                    bucket,
                    tab,
                    cursor,
                } => self.handle_in_bucket(key, bucket, tab, cursor, contents, database),
            },
            Some(mut dialog) => {
                let mut io = Io {
                    herdr,
                    database,
                    workspace: contents.workspace(),
                    now,
                };
                let step = match &mut dialog {
                    Dialog::Name {
                        rename,
                        name,
                        error,
                        agent,
                    } => name_step(key, *rename, name, error, agent.as_ref(), &mut io),
                    Dialog::Choose {
                        agent,
                        cursor,
                        error,
                    } => choose_step(key, agent, cursor, error, contents, &mut io),
                    Dialog::Reattach { cursor, error } => {
                        let archived = contents.archived();
                        match (key.code, archived.get(*cursor)) {
                            (KeyCode::Char('d'), Some(bucket)) => {
                                Step::Open(Box::new(Dialog::Confirm {
                                    action: Action::DismissBucket {
                                        bucket: bucket.id(),
                                        name: bucket.name().to_owned(),
                                    },
                                }))
                            }
                            (_, chosen) => {
                                list_step(key, cursor, error, archived.len(), |_| match chosen {
                                    Some(bucket) => reattach_bucket(bucket, &mut io),
                                    None => {
                                        Err("Not re-attached: no bucket is archived.".to_owned())
                                    }
                                })
                            }
                        }
                    }
                    Dialog::AddAgent {
                        bucket,
                        cursor,
                        error,
                    } => {
                        let agents = candidates(contents);
                        let bucket = contents.bucket(*bucket);
                        list_step(key, cursor, error, agents.len(), |chosen| {
                            match (agents.get(chosen), bucket) {
                                (Some(agent), Some(bucket)) => add_agent(agent, bucket, &mut io),
                                _ => Err("Not added: the agent or the bucket is gone.".to_owned()),
                            }
                        })
                    }
                    Dialog::Confirm { action } => confirm_step(key, action, &mut io),
                    Dialog::Doc {
                        bucket,
                        replaces,
                        values,
                        field,
                        error,
                    } => match key.code {
                        KeyCode::Enter => {
                            let folder = contents.folder();
                            match write_doc(*bucket, *replaces, values, folder, &mut io) {
                                Ok(message) => Step::Done(message),
                                Err(reason) => {
                                    *error = Some(reason);
                                    Step::Stay(Handled::Redraw)
                                }
                            }
                        }
                        _ => form_step(key, values, field),
                    },
                    Dialog::Entry { scroll, .. } => text_step(key, scroll),
                    Dialog::Turn { turn, scroll } => match key.code {
                        KeyCode::Char('d') if turn.message().is_some() => {
                            Step::Open(Box::new(Dialog::Confirm {
                                action: Action::RemoveMessage { turn: turn.id() },
                            }))
                        }
                        _ => text_step(key, scroll),
                    },
                    Dialog::Help { scroll } => match key.code {
                        KeyCode::Char('?' | 'q') => Step::Cancel,
                        _ => text_step(key, scroll),
                    },
                    Dialog::Install {
                        report,
                        is_exact,
                        scroll,
                    } => {
                        // The changes are not made yet.
                        let planned = report.as_ref().ok().filter(|report| !report.is_done());
                        let has_changes = planned.is_some_and(|report| !report.is_empty());
                        // The box has a field for the key of the pane.
                        let has_field = planned
                            .is_some_and(|report| !matches!(report.key(), KeyState::Kept { .. }));
                        let typed = typed(key).filter(|character| !character.is_whitespace());
                        match key.code {
                            // The box stays until the caller has the result.
                            KeyCode::Enter if has_changes => Step::Stay(Handled::Install),
                            KeyCode::Tab if has_changes => {
                                *is_exact = !*is_exact;
                                *scroll = 0;
                                Step::Stay(Handled::Redraw)
                            }
                            // From the exact lines, back to the files.
                            KeyCode::Esc if *is_exact => {
                                *is_exact = false;
                                *scroll = 0;
                                Step::Stay(Handled::Redraw)
                            }
                            // Typing changes the key of the pane, and the
                            // caller shows the changes for it.
                            KeyCode::Backspace if has_field => match self.typed_key.pop() {
                                Some(_) => Step::Stay(Handled::PreviewInstall),
                                None => Step::Stay(Handled::Ignored),
                            },
                            _ => match typed.filter(|_| has_field) {
                                Some(character) => {
                                    if self.typed_key.chars().count() < PaneKey::MAX_CHARS {
                                        self.typed_key.push(character);
                                    }
                                    Step::Stay(Handled::PreviewInstall)
                                }
                                None => text_step(key, scroll),
                            },
                        }
                    }
                };
                match step {
                    Step::Stay(handled) => {
                        self.dialog = Some(dialog);
                        handled
                    }
                    Step::Done(message) => {
                        self.message = Some(message);
                        self.message_kind = MessageKind::Done;
                        Handled::Reload
                    }
                    Step::Failed(message) => {
                        self.message = Some(message);
                        self.message_kind = MessageKind::Failed;
                        // What the pane shows can be the reason.
                        Handled::Reload
                    }
                    Step::Cancel => Handled::Redraw,
                    Step::Open(next) => {
                        self.dialog = Some(*next);
                        Handled::Redraw
                    }
                }
            }
        };
        if handled == Handled::Ignored && had_message {
            Handled::Redraw
        } else {
            handled
        }
    }
}
