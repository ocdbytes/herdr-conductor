//! The keys of the screens: the first screen, and the tabs of one bucket.

use conductor_core::agent::AgentKind;
use conductor_core::bucket::BucketId;
use conductor_core::entry::Scope;
use conductor_core::error::describe;
use conductor_db::Database;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::dialog::{Action, Candidate, Dialog, DocField, candidates};
use super::{App, Handled, MessageKind, PAGE, Screen, Tab};
use crate::contents::{Contents, Item};

/// Returns where the key `code` moves the cursor of a list with `len` lines,
/// or `None` if the key does not move it.
pub(super) fn moved_cursor(code: KeyCode, cursor: usize, len: usize) -> Option<usize> {
    let last = len.saturating_sub(1);
    match code {
        KeyCode::Up => Some(cursor.saturating_sub(1)),
        KeyCode::Down => Some(cursor.saturating_add(1).min(last)),
        KeyCode::PageUp => Some(cursor.saturating_sub(usize::from(PAGE))),
        KeyCode::PageDown => Some(cursor.saturating_add(usize::from(PAGE)).min(last)),
        _ => None,
    }
}

/// Returns the number of the lines that the tab `tab` of `bucket` lists.
pub(super) fn tab_len(contents: &Contents, bucket: BucketId, tab: Tab) -> usize {
    match tab {
        Tab::Entries => contents.entries_of(bucket).len(),
        Tab::Turns => contents.turns_of(bucket).len(),
        Tab::Members => contents
            .bucket(bucket)
            .map_or(0, |bucket| bucket.members().len()),
    }
}

impl App {
    /// Handles a key on the screen that shows the buckets.
    pub(super) fn handle_on_buckets(&mut self, key: KeyEvent, contents: &Contents) -> Handled {
        let items = contents.items();
        let item = items.get(self.cursor);
        let bucket = match item {
            Some(Item::Bucket(bucket)) => Some(bucket),
            _ => None,
        };
        match (key.code, bucket) {
            (KeyCode::Char('q'), _) => return Handled::Quit,
            (KeyCode::Up, _) => {
                self.cursor = self.cursor.saturating_sub(1);
                self.follow = true;
            }
            (KeyCode::Down, _) => {
                if self.cursor + 1 < items.len() {
                    self.cursor += 1;
                }
                self.follow = true;
            }
            // Can go past the last line; drawing brings it back.
            (KeyCode::PageUp, _) => self.scroll = self.scroll.saturating_sub(PAGE),
            (KeyCode::PageDown, _) => self.scroll = self.scroll.saturating_add(PAGE),
            (KeyCode::Enter, Some(bucket)) => {
                self.screen = Screen::Bucket {
                    bucket: bucket.id(),
                    tab: Tab::Entries,
                    cursor: 0,
                };
            }
            (KeyCode::Char('t'), Some(bucket)) => {
                self.screen = Screen::Bucket {
                    bucket: bucket.id(),
                    tab: Tab::Turns,
                    cursor: 0,
                };
                // The turns of the bucket have to be read.
                return Handled::Reload;
            }
            (KeyCode::Char('r'), Some(bucket)) => {
                self.dialog = Some(Dialog::Name {
                    rename: Some(bucket.id()),
                    name: bucket.name().to_owned(),
                    error: None,
                    agent: None,
                });
            }
            (KeyCode::Char('d'), Some(bucket)) => {
                self.dialog = Some(Dialog::Confirm {
                    action: Action::DeleteBucket {
                        bucket: bucket.id(),
                        name: bucket.name().to_owned(),
                    },
                });
            }
            (KeyCode::Enter | KeyCode::Char('t' | 'r' | 'd'), None) => {
                self.message = Some("Move to a bucket first.".into());
            }
            (KeyCode::Char('n'), _) => {
                self.dialog = Some(Dialog::Name {
                    rename: None,
                    name: String::new(),
                    error: None,
                    agent: None,
                });
            }
            (KeyCode::Char('o'), _) => {
                if contents.archived().is_empty() {
                    self.message = Some("No archived bucket of this folder.".into());
                } else {
                    self.dialog = Some(Dialog::Reattach {
                        cursor: 0,
                        error: None,
                    });
                }
            }
            // The caller runs the command; `show_install` opens the box.
            (KeyCode::Char('i'), _) => return Handled::PreviewInstall,
            (KeyCode::Char('a'), _) => match item {
                Some(Item::Agent(agent)) => {
                    match Candidate::new(agent) {
                        // Without a bucket, the box offers a new one.
                        Some(agent) => {
                            self.dialog = Some(Dialog::Choose {
                                agent,
                                cursor: 0,
                                error: None,
                            });
                        }
                        None => {
                            self.message = Some(format!(
                                "Only {} agents can be added to a bucket.",
                                AgentKind::all_names()
                            ));
                        }
                    }
                }
                _ => self.message = Some("Move to an agent that is in no bucket first.".into()),
            },
            _ => return Handled::Ignored,
        }
        Handled::Redraw
    }

    /// Handles a key on the screen that shows the tab `tab` of `bucket`.
    pub(super) fn handle_in_bucket(
        &mut self,
        key: KeyEvent,
        bucket: BucketId,
        tab: Tab,
        cursor: usize,
        contents: &Contents,
        database: &Database,
    ) -> Handled {
        match key.code {
            KeyCode::Char('q') => return Handled::Quit,
            KeyCode::Esc => return self.back_to_buckets(),
            KeyCode::Tab => {
                let (tab, handled) = match tab {
                    // The turns of the bucket have to be read.
                    Tab::Entries => (Tab::Turns, Handled::Reload),
                    Tab::Turns => (Tab::Members, Handled::Redraw),
                    Tab::Members => (Tab::Entries, Handled::Redraw),
                };
                let cursor = 0;
                self.screen = Screen::Bucket {
                    bucket,
                    tab,
                    cursor,
                };
                return handled;
            }
            code => {
                if let Some(cursor) = moved_cursor(code, cursor, tab_len(contents, bucket, tab)) {
                    self.screen = Screen::Bucket {
                        bucket,
                        tab,
                        cursor,
                    };
                    return Handled::Redraw;
                }
            }
        }
        let entry = contents.entries_of(bucket).get(cursor);
        let turn = contents.turns_of(bucket).get(cursor);
        match (tab, key.code) {
            (Tab::Entries, KeyCode::Enter) => match entry {
                Some(entry) => match database.recipients(entry.id()) {
                    Ok(recipients) => {
                        self.dialog = Some(Dialog::Entry {
                            entry: entry.clone(),
                            recipients,
                            scroll: 0,
                        });
                    }
                    Err(error) => {
                        self.message = Some(describe(&error));
                        self.message_kind = MessageKind::Failed;
                    }
                },
                None => self.message = Some("This bucket has no entries.".into()),
            },
            (Tab::Entries, KeyCode::Char('n')) => {
                let whole_bucket = Scope::WHOLE_BUCKET.to_owned();
                self.dialog = Some(Dialog::Doc {
                    bucket,
                    replaces: None,
                    values: [String::new(), String::new(), String::new(), whole_bucket],
                    field: DocField::Document,
                    error: None,
                });
            }
            (Tab::Entries, KeyCode::Char('r')) => {
                match entry.map(|entry| (entry, entry.doc_path())) {
                    Some((entry, Some(document))) => {
                        self.dialog = Some(Dialog::Doc {
                            bucket,
                            replaces: Some(entry.id()),
                            values: [
                                document.to_owned(),
                                entry.title().to_owned(),
                                // A field of the form is one line.
                                entry.statement().replace(['\n', '\t'], " "),
                                entry.scope().join(", "),
                            ],
                            field: DocField::Document,
                            error: None,
                        });
                    }
                    Some((_, None)) => {
                        self.message = Some("Only a doc entry can be replaced here.".into());
                    }
                    None => self.message = Some("This bucket has no entries.".into()),
                }
            }
            (Tab::Turns, KeyCode::Enter) => match turn {
                Some(turn) => {
                    self.dialog = Some(Dialog::Turn {
                        turn: turn.clone(),
                        scroll: 0,
                    });
                }
                None => self.message = Some("This bucket has no turns yet.".into()),
            },
            (Tab::Turns, KeyCode::Char('d')) => {
                match turn.map(|turn| (turn.id(), turn.message())) {
                    Some((turn, Some(_))) => {
                        self.dialog = Some(Dialog::Confirm {
                            action: Action::RemoveMessage { turn },
                        });
                    }
                    Some((_, None)) => {
                        self.message = Some("The message of this turn is removed already.".into());
                    }
                    None => self.message = Some("This bucket has no turns yet.".into()),
                }
            }
            (Tab::Members, KeyCode::Char('a')) => {
                if candidates(contents).is_empty() {
                    self.message = Some("This workspace has no agent that can be added.".into());
                } else {
                    self.dialog = Some(Dialog::AddAgent {
                        bucket,
                        cursor: 0,
                        error: None,
                    });
                }
            }
            _ => return Handled::Ignored,
        }
        Handled::Redraw
    }

    /// Goes back to the screen with the buckets.
    pub(super) fn back_to_buckets(&mut self) -> Handled {
        self.screen = Screen::Buckets;
        // The bucket that was open is brought into view.
        self.follow = true;
        Handled::Redraw
    }
}
