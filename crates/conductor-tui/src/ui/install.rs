//! The views of the box of the install: the files that change with the key
//! of the pane, the exact lines, and what was done.

use conductor_core::install::{KeyState, PaneKey, PartState, Report};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};

use super::text::{fitted, labelled_lines, styled_lines, tail};
use crate::app::NO_KEY;
use crate::theme;

/// What stands in front of the key of the pane in the box of the install.
const KEY_LABEL: &str = "Key   ";

/// What the box of the install says above the files that change.
const INSTALL_NOTE: &str =
    "Nothing is written before you confirm. A copy of each settings file is kept.";

/// Columns of the state of a part, and of its name, in the box that says
/// what the install did.
const STATE_COLUMN: usize = 10;
const PART_COLUMN: usize = 13;

/// Returns `path` from `~` if it is in `home`, the home folder of the user.
fn short_path(path: &str, home: Option<&str>) -> String {
    let rest = home
        .and_then(|home| path.strip_prefix(home))
        .filter(|rest| rest.starts_with('/'));
    rest.map_or_else(|| path.to_owned(), |rest| format!("~{rest}"))
}

/// Returns the lines of the box that asks whether to install, `width`
/// columns wide: the files that `report` changes, each with its change in a
/// few words, and the field for the key of the pane with `typed` in it.
pub(super) fn install_lines(
    report: &Report,
    typed: &str,
    width: usize,
    home: Option<&str>,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if report.is_empty() {
        lines.push(Line::from("Nothing to change."));
    } else {
        lines.extend(styled_lines(INSTALL_NOTE, width, theme::DIM));
        lines.push(Line::default());
        lines.extend(file_lines(report, width, home));
    }
    for part in &report.parts {
        if let PartState::LeftOut(reason) = &part.state {
            let text = format!("{} is left out: {reason}.", part.name);
            lines.extend(styled_lines(&text, width, theme::DIM));
        }
    }
    lines.push(Line::default());
    lines.extend(key_lines(&report.key, typed, width, home));
    lines
}

/// Returns one line for each file that `report` changes: its path, and its
/// change in a few words.
fn file_lines(report: &Report, width: usize, home: Option<&str>) -> Vec<Line<'static>> {
    let files: Vec<(String, &str)> = report
        .files()
        .map(|file| (short_path(&file.path, home), file.summary.as_str()))
        .collect();
    let summaries = files.iter().map(|(_, summary)| summary.chars().count());
    // Two columns are between a path and its change.
    let room = width.saturating_sub(summaries.max().unwrap_or(0) + 2);
    let paths = files.iter().map(|(path, _)| path.chars().count());
    let path_width = paths.max().unwrap_or(0).min(room);
    files
        .into_iter()
        .map(|(path, summary)| {
            // The end of a path says which file it is.
            let path = format!("{:<path_width$}  ", tail(&path, path_width));
            Line::from(vec![
                Span::raw(path),
                Span::styled(summary.to_owned(), theme::GOOD),
            ])
        })
        .collect()
}

/// Returns the lines about the key of the pane in the box that asks whether
/// to install: a field with `typed`, or with the usual key in grey, and
/// under it what the install says about the key. A pane that has a key
/// already has no field.
fn key_lines(key: &KeyState, typed: &str, width: usize, home: Option<&str>) -> Vec<Line<'static>> {
    let label = Span::styled(KEY_LABEL, theme::STRONG);
    // Under the field, in line with its value.
    let under = || vec![Span::raw(" ".repeat(KEY_LABEL.len()))];
    if let KeyState::Kept { key, file } = key {
        let mut lines = vec![Line::from(vec![label, Span::raw(key.clone())])];
        let from = format!("kept, from {}", short_path(file, home));
        lines.extend(labelled_lines(under(), &from, theme::DIM, width));
        return lines;
    }
    let cursor = Span::from(" ").reversed();
    // One column is the cursor.
    let room = width.saturating_sub(KEY_LABEL.len() + 1);
    let field = if typed.is_empty() {
        let usual = format!("{}   default", PaneKey::DEFAULT);
        vec![
            label,
            cursor,
            Span::styled(fitted(&usual, room), theme::DIM),
        ]
    } else {
        vec![
            label,
            Span::styled(tail(typed, room), theme::STRONG),
            cursor,
        ]
    };
    let mut lines = vec![Line::from(field)];
    match key {
        KeyState::Refused { reason, free } => {
            lines.extend(labelled_lines(under(), reason, theme::BAD, width));
            if !free.is_empty() {
                let mut offer = under();
                offer.push(Span::styled("Free: ", theme::DIM));
                for (index, key) in free.iter().enumerate() {
                    if index > 0 {
                        offer.push(Span::styled(", ", theme::DIM));
                    }
                    offer.push(Span::styled(key.clone(), theme::ACCENT));
                }
                lines.push(Line::from(offer));
            }
        }
        KeyState::Added(_) if typed.is_empty() => {
            let hint = format!("Type another key, or {NO_KEY} for no key.");
            lines.extend(labelled_lines(under(), &hint, theme::DIM, width));
        }
        KeyState::Added(key) => {
            let taken = format!("Herdr takes {key}.");
            lines.extend(labelled_lines(under(), &taken, theme::GOOD, width));
        }
        // No key was asked for, or a state that a later version adds.
        _ => {
            let none = "The pane gets no key.";
            lines.extend(labelled_lines(under(), none, theme::DIM, width));
        }
    }
    lines
}

/// Returns the lines of the box with the exact lines of the install: each
/// file that `report` changes, and under it the lines that it gets.
pub(super) fn exact_lines(report: &Report, width: usize, home: Option<&str>) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for file in report.files() {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        let path = short_path(&file.path, home);
        lines.extend(styled_lines(&path, width, theme::STRONG));
        for line in &file.lines {
            // A long line goes on under its text, not under the sign.
            let sign = vec![Span::styled("+ ", theme::GOOD)];
            lines.extend(labelled_lines(sign, line, theme::GOOD, width));
        }
    }
    lines
}

/// Returns the lines of the box that says what the install did, `width`
/// columns wide: one row for each part of `report` and one for the key of
/// the pane, each with its state, then what to do next.
pub(super) fn done_lines(report: &Report, width: usize) -> Vec<Line<'static>> {
    let row = |state: &str, style: Style, name: &str, detail: &str, detail_style: Style| {
        let label = vec![
            Span::styled(format!("{state:<STATE_COLUMN$}"), style),
            Span::raw(format!("{name:<PART_COLUMN$}")),
        ];
        labelled_lines(label, detail, detail_style, width)
    };
    let mut lines = Vec::new();
    for part in &report.parts {
        let changes: Vec<&str> = part
            .files
            .iter()
            .map(|file| file.summary.as_str())
            .collect();
        let changes = if changes.is_empty() {
            "no change".to_owned()
        } else {
            changes.join(", ")
        };
        match &part.state {
            PartState::Todo(step) => {
                lines.extend(row("to do", theme::WARN, &part.name, step, Style::new()));
                lines.extend(row("", theme::DIM, "", &changes, theme::DIM));
            }
            PartState::LeftOut(reason) => {
                lines.extend(row("left out", theme::DIM, &part.name, reason, theme::DIM));
            }
            // Nothing stands in the way, or a state that a later version adds.
            _ => lines.extend(row("done", theme::GOOD, &part.name, &changes, theme::DIM)),
        }
    }
    let (state, style, detail) = match &report.key {
        KeyState::Added(key) => (
            "done",
            theme::GOOD,
            format!("{key} opens and closes the pane"),
        ),
        KeyState::Kept { key, .. } => (
            "done",
            theme::GOOD,
            format!("{key} opens and closes the pane, as before"),
        ),
        KeyState::Refused { reason, .. } => (
            "to do",
            theme::WARN,
            format!("{reason} Press i to add another key."),
        ),
        // No key was asked for, or a state that a later version adds.
        _ => ("left out", theme::DIM, "the pane has no key".to_owned()),
    };
    lines.extend(row(state, style, "Key", &detail, Style::new()));

    lines.push(Line::default());
    let next = vec![Span::styled("Next  ", theme::STRONG)];
    let start = "Start an agent in this workspace.";
    lines.extend(labelled_lines(next, start, Style::new(), width));
    let under = vec![Span::raw("      ")];
    let joins = "The first one joins a bucket called main.";
    lines.extend(labelled_lines(under, joins, theme::DIM, width));
    for note in &report.notes {
        lines.push(Line::default());
        lines.extend(styled_lines(note, width, theme::DIM));
    }
    lines
}
