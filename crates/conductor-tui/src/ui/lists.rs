//! The lists of one bucket: its entries, its turns and its members.

use conductor_core::bucket::Bucket;
use conductor_core::entry::Entry;
use conductor_core::time::Timestamp;
use conductor_core::turn::Turn;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::buckets::{Columns, member_row};
use super::text::{
    age, dim, entry_count, fitted, on_bar, scope_text, session_name, short_age, strong_if, wrap,
};
use super::{ENTRY_KIND_WIDTH, KIND_WIDTH, MESSAGE_REMOVED, NO_MESSAGE};
use crate::contents::{Contents, Item};
use crate::theme;

/// Lines of one member in the list of members: its agent, and its details.
const MEMBER_LINES: usize = 2;

/// Returns the lines of `entry` in the list, `width` columns wide: its kind,
/// its title and its age, and under them its ID, its scope and its author.
pub(super) fn entry_lines(
    contents: &Contents,
    entry: &Entry,
    is_selected: bool,
    width: usize,
    now: Timestamp,
) -> Vec<Line<'static>> {
    let age = short_age(now, entry.created_at());
    let kind = format!("{:<ENTRY_KIND_WIDTH$}", entry.kind().as_str());
    // A column at each end, the kind, and a space in front of the age.
    let room = width.saturating_sub(ENTRY_KIND_WIDTH + age.chars().count() + 3);
    let title = format!("{:<room$} ", fitted(entry.title(), room));
    let scope = scope_text(entry);
    let author = entry.author().map_or_else(
        || "you".to_owned(),
        |author| format!("{} {}", author.kind(), session_name(contents, author)),
    );
    let details = format!("#{} \u{b7} {scope} \u{b7} {author}", entry.id());
    let indent = ENTRY_KIND_WIDTH + 1;
    let room = width.saturating_sub(indent + 1);
    vec![
        Line::from(vec![
            Span::raw(" "),
            Span::styled(kind, theme::kind(entry.kind())),
            Span::styled(title, strong_if(is_selected)),
            Span::styled(format!("{age} "), dim(is_selected)),
        ]),
        Line::from(vec![
            Span::raw(" ".repeat(indent)),
            Span::styled(
                format!("{:<room$} ", fitted(&details, room)),
                dim(is_selected),
            ),
        ]),
    ]
}

/// Returns the lines of `turn` in the list, `width` columns wide: its agent,
/// how many entries it wrote and its age, and under them the start of its
/// final message.
pub(super) fn turn_lines(
    contents: &Contents,
    turn: &Turn,
    is_selected: bool,
    width: usize,
    now: Timestamp,
) -> Vec<Line<'static>> {
    let age = short_age(now, turn.ended_at());
    let kind = turn.member().kind().as_str();
    let name = session_name(contents, turn.member());
    let wrote = match turn.entries().len() {
        0 => Span::styled("no entry", dim(is_selected)),
        1 => Span::styled("1 entry", theme::GOOD),
        count => Span::styled(format!("{count} entries"), theme::GOOD),
    };
    // A column at each end, the kind, and two spaces after the name.
    let taken = KIND_WIDTH + name.chars().count() + wrote.width() + age.chars().count() + 4;
    let gap = width.saturating_sub(taken);
    let mut lines = vec![Line::from(vec![
        Span::raw(" "),
        Span::styled(format!("{kind:<KIND_WIDTH$}"), theme::agent(kind)),
        Span::styled(format!("{name}  "), strong_if(is_selected)),
        wrote,
        Span::raw(" ".repeat(gap)),
        Span::styled(format!("{age} "), dim(is_selected)),
    ])];

    let message = match turn.message() {
        None => MESSAGE_REMOVED,
        Some(message) if message.trim().is_empty() => NO_MESSAGE,
        Some(message) => message,
    };
    let indent = KIND_WIDTH + 1;
    let room = width.saturating_sub(indent + 1);
    let mut text = wrap(message, room)
        .into_iter()
        .filter(|line| !line.trim().is_empty());
    let (first, second, more) = (text.next(), text.next(), text.next());
    // A longer message ends with the sign that it goes on.
    let second = match (second, more) {
        (Some(second), Some(_)) => Some(fitted(&format!("{second} \u{2026}"), room)),
        (second, _) => second,
    };
    let style = if is_selected {
        Style::new()
    } else {
        theme::DIM
    };
    for line in [first, second] {
        let line = line.unwrap_or_default();
        lines.push(Line::from(vec![
            Span::raw(" ".repeat(indent)),
            Span::styled(format!("{line:<room$} "), style),
        ]));
    }
    lines
}

/// Draws the list of the members of `bucket`, two lines each: the agent
/// with its status and its pane, and under them how many open entries it
/// wrote and when it joined. Returns the position text.
pub(super) fn draw_members(
    frame: &mut Frame<'_>,
    list: &List,
    contents: &Contents,
    bucket: &Bucket,
    now: Timestamp,
) -> String {
    let members = bucket.members();
    let width = usize::from(list.area.width);
    let columns = Columns::new(contents, &[Item::Bucket(bucket)], width);
    let entries = contents.entries_of(bucket.id());
    // The details start under the kind of the agent.
    let indent = Columns::LEAD - KIND_WIDTH;
    let room = width.saturating_sub(indent + 1);
    let empty = " This bucket has no agents.";
    list.draw(frame, members.len(), MEMBER_LINES, empty, |index| {
        let member = &members[index];
        let is_selected = index == list.cursor;
        let wrote = entries
            .iter()
            .filter(|entry| entry.author() == Some(member));
        let details = format!(
            "wrote {} \u{b7} joined {}",
            entry_count(wrote.count()),
            age(now, member.joined_at())
        );
        let details = format!("{:<room$} ", fitted(&details, room));
        vec![
            member_row(contents, member, &columns, is_selected),
            Line::from(vec![
                Span::raw(" ".repeat(indent)),
                Span::styled(details, dim(is_selected)),
            ]),
        ]
    })
}

/// Where a list of a bucket is drawn, and the item that its cursor is on.
pub(super) struct List {
    pub(super) area: Rect,
    pub(super) cursor: usize,
}

impl List {
    /// Draws `count` items, each `lines_each` lines high, with the item at
    /// the cursor in view and on the bar. `item` returns the lines of the
    /// item at an index; they have to take the whole width, so that the bar
    /// does too. A list without items says `empty`. Returns the position
    /// text, which is empty if all items fit.
    pub(super) fn draw(
        &self,
        frame: &mut Frame<'_>,
        count: usize,
        lines_each: usize,
        empty: &str,
        item: impl Fn(usize) -> Vec<Line<'static>>,
    ) -> String {
        if count == 0 {
            let text = Span::styled(empty.to_owned(), theme::DIM);
            frame.render_widget(Line::from(text), self.area);
            return String::new();
        }
        let shown = (usize::from(self.area.height) / lines_each).max(1);
        let first = self.cursor.saturating_sub(shown - 1);
        let last = (first + shown).min(count);
        let lines: Vec<Line<'_>> = (first..last)
            .flat_map(|index| {
                let lines = item(index).into_iter();
                lines.map(move |line| on_bar(line, index == self.cursor))
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), self.area);

        if count <= shown {
            String::new()
        } else {
            format!("{}-{last} of {count}", first + 1)
        }
    }
}
