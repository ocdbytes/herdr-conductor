//! The colours and the text styles of the pane.
//!
//! The colours are from the palette of 256 colours, which the terminals of
//! Herdr have. Colour is on text only; the one background is the bar of
//! the cursor, which sets its text colour too, so that it can be read in a
//! light and in a dark terminal.

use conductor_core::entry::EntryKind;
use ratatui::style::{Color, Modifier, Style};

/// Returns the style of text in the colour `colour` of the palette.
const fn text(colour: u8) -> Style {
    Style::new().fg(Color::Indexed(colour))
}

/// Text that the eye may pass over: details, hints, what a key does.
pub(crate) const DIM: Style = text(245);

/// Text that the eye may pass over, on the bar of the cursor.
pub(crate) const DIM_ON_BAR: Style = text(250);

/// Text that stands out: a title, the name of a bucket.
pub(crate) const STRONG: Style = text(255).add_modifier(Modifier::BOLD);

/// The name of the program, a key that the user can press, a note.
pub(crate) const ACCENT: Style = text(75);

/// Something is as it should be, or is added.
pub(crate) const GOOD: Style = text(77);

/// Something needs the user.
pub(crate) const WARN: Style = text(179);

/// Something is wrong, or is removed.
pub(crate) const BAD: Style = text(203);

/// The line at the cursor: a bar over the whole width of the pane.
pub(crate) const BAR: Style = Style::new().fg(Color::Indexed(255)).bg(Color::Indexed(24));

/// A rule between two parts of a screen.
pub(crate) const RULE: Style = text(239);

/// The screen behind a box: grey text, and no bar.
pub(crate) const BEHIND: Style = Style::new()
    .fg(Color::Indexed(240))
    .bg(Color::Reset)
    .remove_modifier(Modifier::BOLD.union(Modifier::UNDERLINED));

/// Returns the style of the kind of an agent, as Herdr names it.
pub(crate) fn agent(kind: &str) -> Style {
    match kind {
        "claude" => text(215),
        "codex" => text(80),
        _ => Style::new(),
    }
}

/// Returns the style of the status of an agent, as Herdr names it, or as
/// the pane names a member without a pane or without an agent.
pub(crate) fn status(status: &str) -> Style {
    match status {
        "working" => GOOD,
        "blocked" => WARN,
        "done" => ACCENT,
        "no pane" | "no agent" => BAD,
        _ => DIM,
    }
}

/// Returns the style of the word for the kind of an entry.
pub(crate) fn kind(kind: EntryKind) -> Style {
    match kind {
        EntryKind::Decision => text(75),
        EntryKind::Finding => text(183),
        EntryKind::Claim => text(179),
        EntryKind::Open => text(215),
        EntryKind::Doc => text(79),
        // A kind that a later version adds.
        _ => Style::new(),
    }
}
