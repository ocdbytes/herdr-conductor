//! Drawing of the plugin pane.
//!
//! The pane has no boxes around its lists: thin rules part them, and the
//! line at the cursor is a bar over the whole width.

use conductor_core::agent::listed;
use conductor_core::bucket::{ArchivedBucket, Bucket};
use conductor_core::time::Timestamp;
use conductor_core::workspace::OpenWorkspace;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, MessageKind, Screen, Tab};
use crate::contents::Contents;
use crate::theme;
use buckets::{draw_buckets, is_new};
use dialogs::draw_dialog;
use lists::{List, draw_members, entry_lines, turn_lines};
use text::{fitted, key_spans, rule};

mod buckets;
mod dialogs;
mod install;
mod lists;
mod text;

/// What stands for the final message of a turn that has none.
const NO_MESSAGE: &str = "(no message)";

/// What stands for the final message of a turn once it was removed.
const MESSAGE_REMOVED: &str = "(message removed)";

/// What a row has in the place of a value that is missing.
const MISSING: &str = "-";

/// The character of a rule.
const RULE: &str = "\u{2500}";

/// Columns of the kind of an agent, and of the kind of an entry, each with
/// the space after it.
const KIND_WIDTH: usize = 8;
const ENTRY_KIND_WIDTH: usize = 10;

/// Lines of one entry in the list of entries: its title, and its details.
const ENTRY_LINES: usize = 2;

/// Lines of one turn in the list of turns: its agent, and two lines of its
/// final message.
const TURN_LINES: usize = 3;

/// One key that the last line names.
#[derive(Debug, Clone, Copy)]
struct Key {
    key: &'static str,
    does: &'static str,
    /// When the key is left out of a line that is too short for all keys:
    /// the highest rank goes first, and rank 0 stays.
    rank: u8,
}

/// Returns a key for the last line.
const fn key(key: &'static str, does: &'static str, rank: u8) -> Key {
    Key { key, does, rank }
}

const MOVE: Key = key("\u{2191}\u{2193}", "move", 3);
const ALL_KEYS: Key = key("?", "keys", 0);
const QUIT: Key = key("q", "quit", 1);

/// The keys on the screens with the entries, with the turns and with the
/// members of a bucket.
const ENTRY_KEYS: [Key; 7] = [
    MOVE,
    key("enter", "read", 0),
    key("n", "new doc", 5),
    key("r", "replace", 6),
    key("tab", "turns", 1),
    key("esc", "back", 1),
    key("?", "keys", 2),
];
const TURN_KEYS: [Key; 6] = [
    MOVE,
    key("enter", "read", 0),
    key("d", "remove message", 5),
    key("tab", "members", 1),
    key("esc", "back", 1),
    key("?", "keys", 2),
];
const MEMBER_KEYS: [Key; 5] = [
    MOVE,
    key("a", "add agent", 0),
    key("tab", "entries", 1),
    key("esc", "back", 1),
    key("?", "keys", 2),
];

/// The last line of a screen.
struct Footer {
    /// The keys that the screen takes.
    keys: Vec<Key>,
    /// Which part of a long list is shown. Empty if all of it is shown.
    position: String,
}

/// What the end of the first line says.
#[derive(Clone, Copy)]
enum Hooks {
    /// The hooks of the agents are installed.
    On,
    /// The install has something to change.
    Off,
    /// The pane could not read its data.
    NoData,
}

/// Draws the screen that `app` shows: the buckets of the workspace, or the
/// entries or the turns of one bucket, with the box that `app` has open
/// over it.
///
/// If `contents` is an error, its message is drawn, and no box.
/// `workspace_name` is shown in the first line, and `now` is the time from
/// which the age of an entry or a turn is counted.
///
/// `app` is first brought in line with `contents`, and afterwards has the
/// scroll positions that the drawing used.
pub fn draw(
    frame: &mut Frame<'_>,
    workspace_name: &str,
    contents: &Result<Contents, String>,
    app: &mut App,
    now: Timestamp,
) {
    if let Ok(contents) = contents {
        app.sync(contents);
    }
    let screen = app.screen();
    let width = usize::from(frame.area().width);
    // The bucket of a list.
    let bucket = match (contents, screen) {
        (Ok(contents), Screen::Bucket { bucket, .. }) => contents.bucket(bucket),
        _ => None,
    };
    // The notices are on the first screen only, and take no line otherwise.
    // The steps of the set-up say themselves that the hooks are missing.
    let mut notices = if screen == Screen::Buckets {
        let shown = contents.as_ref().ok();
        let needs_install = app.install_is_needed() && !shown.is_some_and(is_new);
        notices(shown, needs_install, width)
    } else {
        Vec::new()
    };
    if !notices.is_empty() {
        notices.push(rule(width));
    }
    let [
        top_area,
        _,
        notices_area,
        tabs_area,
        body_area,
        message_area,
        rule_area,
        keys_area,
    ] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(u16::try_from(notices.len()).unwrap_or(u16::MAX)),
        // The tabs, and a rule under them.
        Constraint::Length(if bucket.is_some() { 2 } else { 0 }),
        Constraint::Fill(1),
        Constraint::Length(u16::from(app.message().is_some())),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let hooks = match contents {
        Err(_) => Hooks::NoData,
        Ok(_) if app.install_is_needed() => Hooks::Off,
        Ok(_) => Hooks::On,
    };
    let top = top_line(
        workspace_name,
        bucket.map(|bucket| bucket.name.as_str()),
        hooks,
        width,
    );
    frame.render_widget(top, top_area);
    frame.render_widget(Paragraph::new(notices), notices_area);

    let footer = match (contents, screen, bucket) {
        (Ok(contents), Screen::Bucket { tab, cursor, .. }, Some(bucket)) => {
            let tabs = tab_lines(tab, contents, bucket, width);
            frame.render_widget(Paragraph::new(tabs), tabs_area);
            let list = List {
                area: body_area,
                cursor,
            };
            let (keys, position) = match tab {
                Tab::Entries => {
                    let entries = contents.entries_of(bucket.id);
                    let empty = " This bucket has no entries.";
                    let position = list.draw(frame, entries.len(), ENTRY_LINES, empty, |index| {
                        entry_lines(contents, &entries[index], index == cursor, width, now)
                    });
                    (ENTRY_KEYS.to_vec(), position)
                }
                Tab::Turns => {
                    let turns = contents.turns_of(bucket.id);
                    let empty = " This bucket has no turns yet.";
                    let position = list.draw(frame, turns.len(), TURN_LINES, empty, |index| {
                        turn_lines(contents, &turns[index], index == cursor, width, now)
                    });
                    (TURN_KEYS.to_vec(), position)
                }
                Tab::Members => (
                    MEMBER_KEYS.to_vec(),
                    draw_members(frame, &list, contents, bucket, now),
                ),
            };
            Footer { keys, position }
        }
        _ => draw_buckets(frame, body_area, contents, app),
    };
    if let Some(message) = app.message() {
        let style = match app.message_kind() {
            MessageKind::Done => theme::GOOD,
            MessageKind::Failed => theme::BAD,
            MessageKind::Hint => Style::new(),
        };
        let message = Span::styled(format!(" {message}"), style);
        frame.render_widget(Line::from(message), message_area);
    }
    frame.render_widget(rule(width), rule_area);
    draw_keys(frame, keys_area, &footer);

    if let (Some(dialog), Ok(contents)) = (app.dialog(), contents) {
        // The screen behind a box is grey, so that the box stands out.
        let whole = frame.area();
        frame.buffer_mut().set_style(whole, theme::BEHIND);
        let area = tabs_area.union(body_area);
        if let Some(scroll) = draw_dialog(frame, area, dialog, contents, app, now) {
            app.text_drawn(scroll);
        }
    }
}

/// Returns the first line, `width` columns wide: the name of the program,
/// the workspace with the bucket of a list, and whether the hooks are
/// installed, with rules between the three.
///
/// A narrow pane cuts the name of the workspace first, then the bucket.
fn top_line(
    workspace_name: &str,
    bucket: Option<&str>,
    hooks: Hooks,
    width: usize,
) -> Line<'static> {
    const NAME: &str = "Conductor";
    /// What stands between the workspace and the bucket.
    const INSIDE: &str = " \u{203a} ";
    /// Columns below which the state of the hooks is said in fewer words.
    const WIDE: usize = 60;
    let (state, style) = match (hooks, width >= WIDE) {
        (Hooks::On, true) => ("hooks installed", theme::GOOD),
        (Hooks::On, false) => ("hooks on", theme::GOOD),
        (Hooks::Off, true) => ("hooks not installed", theme::WARN),
        (Hooks::Off, false) => ("hooks off", theme::WARN),
        (Hooks::NoData, _) => ("no data", theme::BAD),
    };
    // The name and the state have a space on each side.
    let taken = NAME.chars().count() + state.chars().count() + 4;
    // The place has a space on each side too.
    let room = width.saturating_sub(taken + 2);
    let mut place = Vec::new();
    let mut place_width = 2;
    match bucket {
        Some(bucket) => {
            let bucket = fitted(bucket, room);
            let room = room.saturating_sub(bucket.chars().count() + INSIDE.chars().count());
            let workspace = match fitted(workspace_name, room) {
                name if name.is_empty() => name,
                name => format!("{name}{INSIDE}"),
            };
            place_width += workspace.chars().count() + bucket.chars().count();
            place.push(Span::styled(workspace, theme::DIM));
            place.push(Span::styled(bucket, theme::STRONG));
        }
        None => {
            let workspace = fitted(workspace_name, room);
            place_width += workspace.chars().count();
            place.push(Span::styled(workspace, theme::DIM));
        }
    }
    let rules = width.saturating_sub(taken + place_width);
    let (first, second) = (rules / 2, rules - rules / 2);
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(NAME, theme::ACCENT.bold()),
        Span::raw(" "),
        Span::styled(RULE.repeat(first), theme::RULE),
        Span::raw(" "),
    ];
    spans.extend(place);
    spans.extend([
        Span::raw(" "),
        Span::styled(RULE.repeat(second), theme::RULE),
        Span::raw(" "),
        Span::styled(state, style),
    ]);
    Line::from(spans)
}

/// Returns the tabs of `bucket` and the rule under them: its entries, its
/// turns and its members, each with its number if it is known. `open` is
/// the tab that is shown.
fn tab_lines(open: Tab, contents: &Contents, bucket: &Bucket, width: usize) -> Vec<Line<'static>> {
    let tab = |name: String, is_open: bool| {
        if is_open {
            Span::styled(name, theme::STRONG.underlined())
        } else {
            Span::styled(name, theme::DIM)
        }
    };
    let entries = format!("Entries {}", contents.entries_of(bucket.id).len());
    // The turns are read only while their tab is open.
    let turns = match open {
        Tab::Turns => format!("Turns {}", contents.turns_of(bucket.id).len()),
        Tab::Entries | Tab::Members => "Turns".to_owned(),
    };
    let members = format!("Members {}", bucket.members.len());
    let tabs = Line::from(vec![
        Span::raw(" "),
        tab(entries, open == Tab::Entries),
        Span::raw("   "),
        tab(turns, open == Tab::Turns),
        Span::raw("   "),
        tab(members, open == Tab::Members),
    ]);
    vec![tabs, rule(width)]
}

/// Draws the last line: the keys of `footer`, and its position text at the
/// end. In a narrow pane, keys are left out by their rank.
fn draw_keys(frame: &mut Frame<'_>, area: Rect, footer: &Footer) {
    let position = footer.position.chars().count();
    let room = usize::from(area.width).saturating_sub(position + 2);
    // A key, a space, what it does, and two spaces to the next key.
    let width_of = |keys: &[Key]| -> usize {
        let one = |key: &Key| key.key.chars().count() + key.does.chars().count() + 3;
        keys.iter().map(one).sum::<usize>().saturating_sub(1)
    };
    let mut keys = footer.keys.clone();
    while width_of(&keys) > room {
        // The last one of the keys with the highest rank.
        let rank = keys.iter().map(|key| key.rank).max().unwrap_or(0);
        match keys.iter().rposition(|key| key.rank == rank) {
            Some(index) if rank > 0 => keys.remove(index),
            _ => break,
        };
    }
    let mut spans = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        spans.push(Span::raw(if index == 0 { " " } else { "  " }));
        spans.extend(key_spans(key.key, key.does));
    }
    frame.render_widget(Line::from(spans), area);
    // Drawn second, so that it is not cut off in a narrow pane.
    let position = Span::styled(format!("{} ", footer.position), theme::DIM);
    frame.render_widget(Line::from(position).right_aligned(), area);
}

/// Returns the notices of the first screen, one line each: what the user
/// has to decide, with the key for it, and what the user should know.
fn notices(contents: Option<&Contents>, install_needed: bool, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if install_needed {
        let text = "The hooks of the agents are not installed.".to_owned();
        lines.push(notice(true, text, Some(("i", "install")), width));
    }
    if let Some(contents) = contents {
        if let Some(text) = archived_note(&contents.archived) {
            lines.push(notice(true, text, Some(("o", "re-attach")), width));
        }
        if let Some(text) = same_folder_note(&contents.same_folder) {
            lines.push(notice(false, text, None, width));
        }
    }
    lines
}

/// Returns one notice that is `width` columns wide: a mark, `text`, and at
/// its end the key that acts on it. `needs_user` tells whether the user has
/// to decide something.
fn notice(
    needs_user: bool,
    text: String,
    key: Option<(&str, &str)>,
    width: usize,
) -> Line<'static> {
    let mark = if needs_user {
        Span::styled("!", theme::WARN.bold())
    } else {
        Span::styled("i", theme::ACCENT.bold())
    };
    // A key, a space, what it does, and a space in front of the key.
    let hint = key.map_or(0, |(key, does)| {
        key.chars().count() + does.chars().count() + 2
    });
    // One empty column at each end, the mark, and two spaces after it.
    let room = width.saturating_sub(hint + 5);
    let text = fitted(&text, room);
    let mut spans = vec![Span::raw(" "), mark, Span::raw(format!("  {text:<room$}"))];
    if let Some((key, does)) = key {
        spans.push(Span::raw(" "));
        spans.extend(key_spans(key, does));
    }
    Line::from(spans)
}

/// Returns the notice that names `others`, the other open workspaces in the
/// folder of the workspace, or `None` if there is none. Agents there work on
/// the same files without the buckets that the pane shows.
fn same_folder_note(others: &[OpenWorkspace]) -> Option<String> {
    let names: Vec<String> = others
        .iter()
        .map(|other| match other.label.as_str() {
            "" => other.herdr_id.to_string(),
            label => format!("{label} ({})", other.herdr_id),
        })
        .collect();
    Some(match names.as_slice() {
        [] => return None,
        [only] => {
            format!("Workspace {only} is open in the same folder. Its buckets are separate.")
        }
        _ => format!(
            "Workspaces {} are open in the same folder. Their buckets are separate.",
            listed(&names)
        ),
    })
}

/// Returns the notice that offers `archived`, the buckets of closed
/// workspaces that were in the folder of the workspace, or `None` if there
/// is none.
fn archived_note(archived: &[ArchivedBucket]) -> Option<String> {
    match archived {
        [] => None,
        [bucket] => Some(format!(
            "The archived bucket {} of this folder can be re-attached.",
            bucket.name
        )),
        _ => Some(format!(
            "{} archived buckets of this folder can be re-attached.",
            archived.len()
        )),
    }
}
