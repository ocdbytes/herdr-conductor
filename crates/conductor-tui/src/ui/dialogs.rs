//! The boxes over the screen: a question, a form, or a text to read.

use conductor_core::delivery::{Form, Recipient};
use conductor_core::entry::{Entry, EntryKind};
use conductor_core::install::KeyState;
use conductor_core::time::Timestamp;
use conductor_core::turn::Turn;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Padding, Paragraph};

use super::install::{done_lines, exact_lines, install_lines};
use super::text::{
    age, bucket_facts, dim, entry_count, fitted, key_spans, labelled_lines, on_bar, scope_text,
    session_name, strong_if, styled_lines, tail,
};
use super::{ENTRY_KIND_WIDTH, MESSAGE_REMOVED, MISSING, NO_MESSAGE, RULE};
use crate::app::{Action, App, Dialog, DocField, candidates};
use crate::contents::Contents;
use crate::theme;

/// Most buckets that a box for choosing a bucket shows at once.
const CHOICES_SHOWN: usize = 8;

/// Most columns that a box with a text takes: one entry, one turn, the keys,
/// the install.
const ENTRY_BOX_WIDTH: u16 = 84;

/// Most columns that a box with fields or choices takes.
const POPUP_WIDTH: u16 = 64;

/// Columns of a field of a form before its value: the mark, a space, and
/// the label.
const VALUE_COLUMN: usize = 13;

/// Columns of the label of a field in the box of an entry.
const LABEL_WIDTH: usize = 10;

/// The line of the box for the bucket of an agent that makes a new bucket.
const NEW_BUCKET: &str = "+ new bucket";

/// What a box says about an agent that the user adds to a bucket.
const ADDED_NOTE: &str = "It gets the open entries at its next tool call.";

/// All keys, for the box that lists them: a name of a group, then its keys.
const HELP: [(&str, &[(&str, &str)]); 3] = [
    (
        "Buckets",
        &[
            ("enter", "open the entries"),
            ("t", "open the turns"),
            ("n", "new bucket"),
            ("r", "rename"),
            ("d", "delete"),
            ("a", "add an agent to a bucket"),
            ("o", "re-attach a bucket"),
            ("i", "install the agent hooks"),
        ],
    ),
    (
        "In a bucket",
        &[
            ("tab", "entries, turns, members"),
            ("enter", "read in full"),
            ("n", "new doc entry"),
            ("r", "replace a doc entry"),
            ("d", "remove a turn's message"),
            ("a", "add an agent (members)"),
            ("esc", "back to the buckets"),
        ],
    ),
    (
        "Everywhere",
        &[
            ("\u{2191}\u{2193}", "move"),
            ("PgUp PgDn", "scroll"),
            ("?", "this list"),
            ("q", "quit"),
        ],
    ),
];

/// Draws the box of `dialog`. Returns the scroll used if the box shows a
/// text that can be longer than the box.
pub(super) fn draw_dialog(
    frame: &mut Frame<'_>,
    area: Rect,
    dialog: &Dialog,
    contents: &Contents,
    app: &App,
    now: Timestamp,
) -> Option<u16> {
    const CANCEL: (&str, &str) = ("esc", "cancel");
    const CLOSE: (&str, &str) = ("esc", "close");
    // Columns of a line in a box for a question, and in one for a text.
    let width = Popup::text_width(area, POPUP_WIDTH);
    let wide = Popup::text_width(area, ENTRY_BOX_WIDTH);
    // The box, where the cursor of the terminal is in its lines (a column
    // and a line), and its scroll position if it scrolls.
    let (popup, cursor, scroll) = match dialog {
        Dialog::Name {
            rename,
            name,
            error,
            agent,
        } => {
            const LABEL: &str = "Name  ";
            let (title, does) = if rename.is_some() {
                ("Rename bucket", "rename")
            } else {
                ("New bucket", "create")
            };
            // One column stays free for the cursor of the terminal.
            let shown = tail(name, width.saturating_sub(LABEL.len() + 1));
            let cursor = (LABEL.len() + shown.chars().count(), 0);
            let mut lines = vec![Line::from(vec![
                Span::styled(LABEL, theme::DIM),
                Span::styled(shown, theme::STRONG),
            ])];
            if let Some(agent) = agent {
                let pane = &agent.pane;
                let title = contents
                    .agent_in(pane)
                    .and_then(|agent| agent.title.as_deref());
                let note = format!(
                    "{} {} becomes its first member.",
                    agent.kind,
                    title.unwrap_or(pane.as_str())
                );
                lines.push(Line::default());
                lines.extend(styled_lines(&note, width, theme::DIM));
            }
            lines.extend(error_lines(error.as_deref(), width));
            let keys = vec![("enter", does), CANCEL];
            (
                Popup::new(vec![title.into()], lines, keys),
                Some(cursor),
                None,
            )
        }
        Dialog::Choose {
            agent,
            cursor,
            error,
        } => {
            let kind = agent.kind.as_str();
            let pane = &agent.pane;
            let name = contents
                .agent_in(pane)
                .and_then(|agent| agent.title.as_deref());
            let title = vec![
                Span::raw("Add "),
                Span::styled(kind, theme::agent(kind)),
                Span::raw(format!(" {} to", name.unwrap_or(pane.as_str()))),
            ];
            let buckets = contents
                .buckets()
                .map(|bucket| (bucket.name.to_owned(), bucket_facts(contents, bucket)));
            // The last line makes a bucket for the agent.
            let new_bucket = (NEW_BUCKET.to_owned(), String::new());
            let choices: Vec<(String, String)> = buckets.chain([new_bucket]).collect();
            let mut lines = choice_lines(&choices, *cursor, width);
            lines.push(Line::default());
            lines.extend(styled_lines(ADDED_NOTE, width, theme::DIM));
            lines.extend(error_lines(error.as_deref(), width));
            let keys = vec![("\u{2191}\u{2193}", "move"), ("enter", "add"), CANCEL];
            (Popup::new(title, lines, keys), None, None)
        }
        Dialog::AddAgent {
            bucket,
            cursor,
            error,
        } => {
            let name = contents.bucket(*bucket).map_or("", |bucket| &bucket.name);
            let agents: Vec<(String, String)> = candidates(contents)
                .iter()
                .map(|agent| {
                    let pane = &agent.pane;
                    let found = contents.agent_in(pane);
                    let title = found
                        .and_then(|agent| agent.title.as_deref())
                        .unwrap_or(MISSING);
                    let status = found.map_or(MISSING, |agent| &agent.status);
                    (
                        format!("{} {title}", agent.kind),
                        format!("{status} \u{b7} {pane}"),
                    )
                })
                .collect();
            let mut lines = choice_lines(&agents, *cursor, width);
            lines.push(Line::default());
            lines.extend(styled_lines(ADDED_NOTE, width, theme::DIM));
            lines.extend(error_lines(error.as_deref(), width));
            let title = vec![format!("Add an agent to {name}").into()];
            let keys = vec![("\u{2191}\u{2193}", "move"), ("enter", "add"), CANCEL];
            (Popup::new(title, lines, keys), None, None)
        }
        Dialog::Reattach { cursor, error } => {
            let buckets: Vec<(String, String)> = contents
                .archived
                .iter()
                .map(|bucket| {
                    let facts = format!(
                        "{} \u{b7} closed {}",
                        entry_count(bucket.entries),
                        age(now, bucket.closed_at)
                    );
                    (bucket.name.to_owned(), facts)
                })
                .collect();
            let mut lines = choice_lines(&buckets, *cursor, width);
            lines.push(Line::default());
            let note = "The bucket comes to this workspace with its entries.";
            lines.extend(styled_lines(note, width, theme::DIM));
            lines.extend(error_lines(error.as_deref(), width));
            let title = vec!["Archived buckets of this folder".into()];
            let keys = vec![("enter", "re-attach"), ("d", "dismiss"), CANCEL];
            (Popup::new(title, lines, keys), None, None)
        }
        Dialog::Doc {
            bucket,
            replaces,
            values,
            field,
            error,
        } => {
            let name = contents.bucket(*bucket).map_or("", |bucket| &bucket.name);
            let doc = Span::styled("doc", theme::kind(EntryKind::Doc));
            let (title, does) = match replaces {
                Some(replaced) => (
                    vec![
                        "Replace ".into(),
                        doc,
                        format!(" entry {replaced} in {name}").into(),
                    ],
                    "replace",
                ),
                None => (
                    vec!["New ".into(), doc, format!(" entry in {name}").into()],
                    "store",
                ),
            };
            // One column stays free for the cursor of the terminal.
            let room = width.saturating_sub(VALUE_COLUMN + 1);
            let shown: Vec<String> = values.iter().map(|value| tail(value, room)).collect();
            let mut lines: Vec<Line<'_>> = DocField::ALL
                .iter()
                .zip(&shown)
                .map(|(listed, value)| {
                    let (mark, label) = if listed == field {
                        (Span::styled("> ", theme::ACCENT), theme::STRONG)
                    } else {
                        (Span::raw("  "), theme::DIM)
                    };
                    let value = if value.is_empty() {
                        Span::styled(fitted(doc_hint(*listed), room), theme::DIM)
                    } else {
                        Span::raw(value.clone())
                    };
                    let label = Span::styled(format!("{:<11}", listed.label()), label);
                    Line::from(vec![mark, label, value])
                })
                .collect();
            lines.extend(error_lines(error.as_deref(), width));
            let cursor = (
                VALUE_COLUMN + shown[field.index()].chars().count(),
                field.index(),
            );
            let keys = vec![("tab", "next field"), ("enter", does), CANCEL];
            (Popup::new(title, lines, keys), Some(cursor), None)
        }
        Dialog::Confirm { action } => {
            let (question, note, does) = match action {
                Action::DeleteBucket { name, .. } => {
                    (format!("Delete the bucket {name}?"), None, "delete")
                }
                Action::DismissBucket { name, .. } => (
                    format!("Dismiss the archived bucket {name}?"),
                    Some("It is not offered again."),
                    "dismiss",
                ),
                Action::RemoveMessage { .. } => (
                    "Remove the final message of this turn?".to_owned(),
                    Some("The turn and its entries stay."),
                    "remove",
                ),
            };
            let mut lines = Vec::new();
            if let Some(note) = note {
                lines.extend(styled_lines(note, width, Style::new()));
                lines.push(Line::default());
            }
            lines.push(Line::styled("This cannot be undone.", theme::BAD));
            let title = vec![Span::styled(fitted(&question, width), theme::BAD)];
            let popup = Popup {
                is_destructive: true,
                ..Popup::new(title, lines, vec![("y", does), CANCEL])
            };
            (popup, None, None)
        }
        Dialog::Entry {
            entry,
            recipients,
            scroll,
        } => {
            let kind = entry.kind;
            let title = vec![
                Span::styled(kind.as_str(), theme::kind(kind)),
                Span::raw(format!(" #{}", entry.id)),
            ];
            let lines = entry_text(contents, entry, recipients, wide, now);
            (Popup::new(title, lines, vec![CLOSE]), None, Some(*scroll))
        }
        Dialog::Turn { turn, scroll } => {
            let kind = turn.member.kind.as_str();
            let name = session_name(contents, &turn.member);
            let title = vec![
                Span::raw("Turn \u{b7} "),
                Span::styled(kind, theme::agent(kind)),
                Span::raw(format!(" {name} \u{b7} {}", age(now, turn.ended_at))),
            ];
            let mut keys = vec![CLOSE];
            if turn.message.is_some() {
                keys.insert(0, ("d", "remove message"));
            }
            let lines = turn_text(turn, wide);
            (Popup::new(title, lines, keys), None, Some(*scroll))
        }
        Dialog::Help { scroll } => {
            let title = vec!["Keys".into()];
            let popup = Popup::new(title, help_lines(wide), vec![CLOSE]);
            (popup, None, Some(*scroll))
        }
        Dialog::Install {
            report,
            is_exact,
            scroll,
        } => {
            let home = app.home();
            let (title, lines, keys) = match report {
                // The command failed, and this is what it said.
                Err(text) => (
                    "Install".into(),
                    styled_lines(text.trim_end(), wide, Style::new()).collect(),
                    vec![CLOSE],
                ),
                Ok(report) if report.is_done => (
                    Span::styled("Installed", theme::GOOD),
                    done_lines(report, wide),
                    vec![("enter", "close")],
                ),
                Ok(report) if *is_exact => (
                    "Install \u{b7} exact lines".into(),
                    exact_lines(report, wide, home),
                    vec![("enter", "install"), ("esc", "back")],
                ),
                Ok(report) => {
                    // The keys have to fit a narrow pane.
                    let keys = match report.key {
                        _ if report.is_empty() => vec![CLOSE],
                        KeyState::Refused { .. } => {
                            vec![("enter", "install without a key"), CANCEL]
                        }
                        _ => vec![("enter", "install"), ("tab", "exact lines"), CANCEL],
                    };
                    let lines = install_lines(report, app.typed_key(), wide, home);
                    ("Install".into(), lines, keys)
                }
            };
            (Popup::new(vec![title], lines, keys), None, Some(*scroll))
        }
    };
    // A box that scrolls shows a text, and has the width for one.
    let popup = Popup {
        width: if scroll.is_some() {
            ENTRY_BOX_WIDTH
        } else {
            POPUP_WIDTH
        },
        ..popup
    };
    let (lines_area, used) = popup.draw(frame, area, scroll.unwrap_or(0));
    if let Some((column, line)) = cursor {
        // The cursor of the terminal shows where the next character goes.
        let column = u16::try_from(column).unwrap_or(u16::MAX);
        let line = u16::try_from(line).unwrap_or(u16::MAX);
        if column < lines_area.width && line < lines_area.height {
            frame.set_cursor_position((lines_area.x + column, lines_area.y + line));
        }
    }
    scroll.map(|_| used)
}

/// A box over the screen: a question, a form, or a text to read.
struct Popup<'a> {
    /// What the top border names.
    title: Vec<Span<'a>>,
    lines: Vec<Line<'a>>,
    /// The keys that the last line names: a key, and what it does.
    keys: Vec<(&'static str, &'static str)>,
    /// Most columns that the box takes.
    width: u16,
    /// Whether the box asks before something that cannot be undone.
    is_destructive: bool,
}

impl<'a> Popup<'a> {
    /// Columns of a box that its lines do not take: the border, and two
    /// empty columns on each side.
    const SIDES: u16 = 6;

    /// Returns a box of at most [`POPUP_WIDTH`] columns.
    fn new(
        title: Vec<Span<'a>>,
        lines: Vec<Line<'a>>,
        keys: Vec<(&'static str, &'static str)>,
    ) -> Self {
        Self {
            title,
            lines,
            keys,
            width: POPUP_WIDTH,
            is_destructive: false,
        }
    }

    /// Returns the columns of a line in a box of at most `width` columns
    /// that is drawn in `area`.
    fn text_width(area: Rect, width: u16) -> usize {
        // One empty column between the box and each edge of the pane.
        let columns = area.width.saturating_sub(2).min(width);
        usize::from(columns.saturating_sub(Self::SIDES))
    }

    /// Draws the box in the middle of `area`, from the line `scroll` of its
    /// lines. Returns the area of the lines, and the scroll used.
    fn draw(self, frame: &mut Frame<'_>, area: Rect, scroll: u16) -> (Rect, u16) {
        let line_count = u16::try_from(self.lines.len()).unwrap_or(u16::MAX);
        // 5 more lines: the border, an empty line above the lines and one
        // below them, and the keys.
        let place = area.inner(Margin::new(1, 0)).centered(
            Constraint::Max(self.width),
            Constraint::Max(line_count.saturating_add(5)),
        );
        let border = if self.is_destructive {
            theme::BAD
        } else {
            theme::ACCENT
        };
        let mut title = vec![Span::styled(RULE, border), Span::raw(" ")];
        title.extend(self.title);
        title.push(Span::raw(" "));
        let block = Block::bordered()
            .border_style(border)
            .title(Line::from(title).style(theme::STRONG))
            .padding(Padding::horizontal(2));
        let inner = block.inner(place);
        // A box that is too low for its lines has no empty line at its top.
        let gap = u16::from(inner.height >= line_count.saturating_add(3));
        let [_, lines_area, _, keys_area] = Layout::vertical([
            Constraint::Length(gap),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(inner);

        // Lines that do not fit; also the last scroll position.
        let hidden = line_count.saturating_sub(lines_area.height);
        let scroll = scroll.min(hidden);
        let last = scroll.saturating_add(lines_area.height).min(line_count);

        frame.render_widget(Clear, place);
        frame.render_widget(block, place);
        let lines = Paragraph::new(self.lines).scroll((scroll, 0));
        frame.render_widget(lines, lines_area);
        let mut keys = self.keys;
        if hidden > 0 {
            keys.insert(0, ("\u{2191}\u{2193}", "scroll"));
        }
        let mut spans = Vec::new();
        for (index, (key, does)) in keys.into_iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw("   "));
            }
            spans.extend(key_spans(key, does));
        }
        frame.render_widget(Line::from(spans), keys_area);
        if hidden > 0 {
            let position = format!("{}-{last} of {line_count}", scroll + 1);
            let position = Span::styled(position, theme::DIM);
            frame.render_widget(Line::from(position).right_aligned(), keys_area);
        }
        (lines_area, scroll)
    }
}

/// Returns the lines that say why the last Enter changed nothing: an empty
/// line, then `error`. Without an error, there is no line.
fn error_lines(error: Option<&str>, width: usize) -> Vec<Line<'static>> {
    let Some(error) = error else {
        return Vec::new();
    };
    [Line::default()]
        .into_iter()
        .chain(styled_lines(error, width, theme::BAD))
        .collect()
}

/// Returns what the form for a `doc` entry shows in `field` while the field
/// is empty.
fn doc_hint(field: DocField) -> &'static str {
    match field {
        DocField::Document => "path of the file",
        DocField::Title => "one line",
        DocField::Statement => "what the document says",
        DocField::Scope => "* or paths, separated by commas",
    }
}

/// Returns the lines of the box for `entry`, `width` columns wide: its
/// title, its statement, one labelled line for each other field, and the
/// members that it reached, `recipients`.
fn entry_text(
    contents: &Contents,
    entry: &Entry,
    recipients: &[Recipient],
    width: usize,
    now: Timestamp,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = styled_lines(&entry.title, width, theme::STRONG).collect();
    lines.push(Line::default());
    lines.extend(styled_lines(&entry.statement, width, Style::new()));
    lines.push(Line::default());
    if let Some(reason) = entry.reason.as_deref() {
        lines.extend(field_lines("Reason", reason, width));
    }
    lines.extend(field_lines("Scope", &scope_text(entry), width));
    if let Some(path) = entry.doc_path.as_deref() {
        lines.extend(field_lines("Document", path, width));
    }
    let mut by = vec![Span::styled(format!("{:<LABEL_WIDTH$}", "By"), theme::DIM)];
    match entry.author.as_ref() {
        Some(author) => {
            let kind = author.kind.as_str();
            by.push(Span::styled(kind, theme::agent(kind)));
            by.push(Span::raw(format!(" {}", session_name(contents, author))));
        }
        None => by.push(Span::raw("you")),
    }
    let written = format!(" \u{b7} {}", age(now, entry.created_at));
    by.push(Span::styled(written, theme::DIM));
    lines.push(Line::from(by));
    // One line for each member that the entry reached.
    let label = |index: usize| {
        let label = if index == 0 { "Read by" } else { "" };
        Span::styled(format!("{label:<LABEL_WIDTH$}"), theme::DIM)
    };
    for (index, recipient) in recipients.iter().enumerate() {
        let member = &recipient.member;
        let kind = member.kind.as_str();
        let how = match recipient.form {
            Form::Title => "saw its title",
            Form::Pushed => "got it from a hook",
            Form::Fetched => "fetched it",
        };
        lines.push(Line::from(vec![
            label(index),
            Span::styled(kind, theme::agent(kind)),
            Span::raw(format!(" {}", session_name(contents, member))),
            Span::styled(format!(" \u{b7} {how}"), theme::DIM),
        ]));
    }
    if recipients.is_empty() {
        let nobody = Span::styled("no agent yet", theme::DIM);
        lines.push(Line::from(vec![label(0), nobody]));
    }
    if entry.is_closed {
        let status = match entry.replaced_by {
            Some(newer) => format!("closed, replaced by entry {newer}"),
            None => "closed".to_owned(),
        };
        lines.extend(field_lines("Status", &status, width));
    }
    lines
}

/// Returns a field of the box of an entry: `label`, then `value` in lines
/// that fit a box of `width` columns.
fn field_lines(label: &str, value: &str, width: usize) -> Vec<Line<'static>> {
    let label = vec![Span::styled(format!("{label:<LABEL_WIDTH$}"), theme::DIM)];
    labelled_lines(label, value, Style::new(), width)
}

/// Returns the lines of the box for `turn`, `width` columns wide: its final
/// message, then the entries that were written in it, one line each.
fn turn_text(turn: &Turn, width: usize) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = match turn.message.as_deref().map(str::trim_end) {
        None => vec![Line::styled(MESSAGE_REMOVED, theme::DIM)],
        Some("") => vec![Line::styled(NO_MESSAGE, theme::DIM)],
        Some(message) => styled_lines(message, width, Style::new()).collect(),
    };
    lines.push(Line::default());
    let heading = if turn.entries.is_empty() {
        "No entry was written in this turn."
    } else {
        "Wrote in this turn"
    };
    lines.push(Line::styled(heading, theme::DIM));
    for entry in &turn.entries {
        let kind = entry.kind;
        let id = format!(" \u{b7} #{}", entry.id);
        let room = width.saturating_sub(ENTRY_KIND_WIDTH + id.chars().count());
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<ENTRY_KIND_WIDTH$}", kind.as_str()),
                theme::kind(kind),
            ),
            Span::raw(fitted(&entry.title, room)),
            Span::styled(id, theme::DIM),
        ]));
    }
    lines
}

/// Returns the lines of a box that lists `choices`, each a name and what
/// the box says about it, `width` columns wide. The one at `cursor` is on
/// the bar. At most [`CHOICES_SHOWN`] are shown.
fn choice_lines(choices: &[(String, String)], cursor: usize, width: usize) -> Vec<Line<'static>> {
    /// Most columns of a name.
    const NAME: usize = 24;
    let longest = choices.iter().map(|(name, _)| name.chars().count()).max();
    let name_width = longest.unwrap_or(0).min(NAME);
    // Two columns are between a name and what is said about it.
    let room = width.saturating_sub(name_width + 2);
    choices
        .iter()
        .enumerate()
        .skip(cursor.saturating_sub(CHOICES_SHOWN - 1))
        .take(CHOICES_SHOWN)
        .map(|(index, (name, facts))| {
            let is_selected = index == cursor;
            let name = format!("{:<name_width$}  ", fitted(name, name_width));
            let facts = format!("{:<room$}", fitted(facts, room));
            let line = Line::from(vec![
                Span::styled(name, strong_if(is_selected)),
                Span::styled(facts, dim(is_selected)),
            ]);
            on_bar(line, is_selected)
        })
        .collect()
}

/// Returns the lines of the box that lists all keys, `width` columns wide:
/// two keys on a line if there is room.
fn help_lines(width: usize) -> Vec<Line<'static>> {
    /// Columns of a key, and of what the key does.
    const KEY: usize = 11;
    const DOES: usize = 27;
    let per_line = if width >= 2 * (KEY + DOES) { 2 } else { 1 };
    let mut lines = Vec::new();
    for (index, (group, keys)) in HELP.iter().enumerate() {
        if index > 0 {
            lines.push(Line::default());
        }
        lines.push(Line::from(Span::styled(*group, theme::DIM)));
        for pair in keys.chunks(per_line) {
            let mut spans = Vec::new();
            for (key, does) in pair {
                spans.push(Span::styled(format!("{key:<KEY$}"), theme::ACCENT));
                spans.push(Span::raw(format!("{does:<DOES$}")));
            }
            lines.push(Line::from(spans));
        }
    }
    lines
}
