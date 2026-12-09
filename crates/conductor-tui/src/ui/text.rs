//! Text that several screens share: cutting and wrapping, ages and counts,
//! and the styles of the line at the cursor.

use conductor_core::bucket::Bucket;
use conductor_core::entry::Entry;
use conductor_core::id::PaneId;
use conductor_core::member::Member;
use conductor_core::time::Timestamp;
use conductor_herdr::Agent;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::RULE;
use crate::contents::Contents;
use crate::theme;

/// Returns a rule over a pane that is `width` columns wide, with one empty
/// column at each end.
pub(super) fn rule(width: usize) -> Line<'static> {
    let line = RULE.repeat(width.saturating_sub(2));
    Line::from(vec![Span::raw(" "), Span::styled(line, theme::RULE)])
}

/// Returns a key and what it does, as they are named on a line.
pub(super) fn key_spans(key: &str, does: &str) -> [Span<'static>; 2] {
    [
        Span::styled(key.to_owned(), theme::ACCENT),
        Span::styled(format!(" {does}"), theme::DIM),
    ]
}

/// Returns the name of the session of `member`, or else its pane.
pub(super) fn session_name(contents: &Contents, member: &Member) -> String {
    let pane = member.ids().pane_id();
    pane.and_then(|pane| contents.agent_in(pane))
        .and_then(Agent::title)
        .or(pane.map(PaneId::as_str))
        .unwrap_or("no pane")
        .to_owned()
}

/// Returns the style of the main text of a line.
pub(super) fn strong_if(is_selected: bool) -> Style {
    if is_selected {
        theme::STRONG
    } else {
        Style::new()
    }
}

/// Returns the style of text that the eye may pass over.
pub(super) fn dim(is_selected: bool) -> Style {
    if is_selected {
        theme::DIM_ON_BAR
    } else {
        theme::DIM
    }
}

/// Returns `line` on the bar of the cursor, if `is_selected`.
pub(super) fn on_bar(line: Line<'static>, is_selected: bool) -> Line<'static> {
    if is_selected {
        line.style(theme::BAR)
    } else {
        line
    }
}

/// Returns how long before `now` the time `then` was, in a few characters,
/// for a list.
pub(super) fn short_age(now: Timestamp, then: Timestamp) -> String {
    match minutes_between(now, then) {
        minutes @ 1..60 => format!("{minutes}m"),
        ..1 => "now".to_owned(),
        minutes @ 60..1440 => format!("{}h", minutes / 60),
        minutes => format!("{}d", minutes / 1440),
    }
}

/// Returns the whole minutes from `then` to `now`: 0 if `then` is later.
fn minutes_between(now: Timestamp, then: Timestamp) -> i64 {
    let millis = now.as_unix_millis().saturating_sub(then.as_unix_millis());
    millis.max(0) / 60_000
}

/// Returns `text` in lines of at most `width` columns, in `style`.
pub(super) fn styled_lines(
    text: &str,
    width: usize,
    style: Style,
) -> impl Iterator<Item = Line<'static>> {
    wrap(text, width)
        .into_iter()
        .map(move |line| Line::styled(line, style))
}

/// Returns the scope of `entry` as a list shows it.
pub(super) fn scope_text(entry: &Entry) -> String {
    if entry.is_for_whole_bucket() {
        "whole bucket".to_owned()
    } else {
        entry.scope().join(", ")
    }
}

/// Returns `text` in lines of `width` columns behind `label`: the label is
/// on the first line, and the other lines start under the text.
pub(super) fn labelled_lines(
    label: Vec<Span<'static>>,
    text: &str,
    style: Style,
    width: usize,
) -> Vec<Line<'static>> {
    let indent: usize = label.iter().map(Span::width).sum();
    let mut label = Some(label);
    wrap(text, width.saturating_sub(indent))
        .into_iter()
        .map(|line| {
            let blank = || vec![Span::raw(" ".repeat(indent))];
            let mut spans = label.take().unwrap_or_else(blank);
            spans.push(Span::styled(line, style));
            Line::from(spans)
        })
        .collect()
}

/// Returns the end of `text` that fits in `room` columns, after `…` if its
/// start is cut off.
pub(super) fn tail(text: &str, room: usize) -> String {
    let count = text.chars().count();
    if count <= room {
        return text.to_owned();
    }
    let kept = room.saturating_sub(1);
    let end: String = text.chars().skip(count - kept).collect();
    format!("\u{2026}{end}")
}

/// Returns how a line names the number `count` of the open entries of a
/// bucket.
pub(super) fn entry_count(count: usize) -> String {
    match count {
        0 => "no entries".to_owned(),
        1 => "1 entry".to_owned(),
        count => format!("{count} entries"),
    }
}

/// Returns what a line says about `bucket`: the number of its agents and of
/// its open entries.
pub(super) fn bucket_facts(contents: &Contents, bucket: &Bucket) -> String {
    let agents = match bucket.members().len() {
        0 => "no agents".to_owned(),
        1 => "1 agent".to_owned(),
        count => format!("{count} agents"),
    };
    let entries = entry_count(contents.entries_of(bucket.id()).len());
    format!("{agents} \u{b7} {entries}")
}

/// Returns how long before `now` the time `then` was, in words.
pub(super) fn age(now: Timestamp, then: Timestamp) -> String {
    match minutes_between(now, then) {
        ..1 => "just now".to_owned(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes @ 60..1440 => format!("{} h ago", minutes / 60),
        minutes => format!("{} d ago", minutes / 1440),
    }
}

/// Returns `text` broken at spaces into lines of at most `width` characters.
// ponytail: counts characters, not columns, so wide characters are cut off
// by the border. Use the `unicode-width` crate if such scripts matter.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        // `end` is the position after the first `width` characters.
        while let Some((end, _)) = rest.char_indices().nth(width) {
            let cut = rest[..end].rfind(' ').map_or(end, |space| space + 1);
            lines.push(rest[..cut].trim_end().to_owned());
            rest = &rest[cut..];
        }
        lines.push(rest.to_owned());
    }
    lines
}

/// Returns the start of `text` that fits in `room` columns, before `…` if
/// its end is cut off. Nothing fits in no room.
pub(super) fn fitted(text: &str, room: usize) -> String {
    match room {
        0 => String::new(),
        room if text.chars().count() <= room => text.to_owned(),
        room => {
            let start: String = text.chars().take(room - 1).collect();
            format!("{start}\u{2026}")
        }
    }
}
