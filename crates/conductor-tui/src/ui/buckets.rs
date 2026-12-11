//! The first screen: the buckets of the workspace with their agents, the
//! agents that are in no bucket, the steps of the set-up, and what the pane
//! says while it cannot read its data.

use conductor_core::agent::{AgentKind, HOOKS};
use conductor_core::id::PaneId;
use conductor_core::member::Member;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::text::{
    bucket_facts, dim, fitted, key_spans, labelled_lines, on_bar, rule, strong_if, styled_lines,
};
use super::{ALL_KEYS, Footer, KIND_WIDTH, Key, MISSING, MOVE, QUIT, key};
use crate::app::App;
use crate::contents::{Contents, Item};
use crate::theme;

/// Most columns that the name of an agent takes in a row.
const NAME_WIDTH: usize = 32;

/// The dot in front of an agent, in the colour of its status.
const DOT: &str = "\u{25cf} ";

/// Columns of the status of an agent.
const STATUS_WIDTH: usize = 10;

/// What the pane says to try while it cannot read its data.
const TRY_STEPS: [&str; 2] = [
    "Wait. The pane reads again every second.",
    "Close this pane and open it again.",
];

/// The keys while the cursor is on a bucket, on an agent, and on nothing.
const BUCKET_KEYS: [Key; 6] = [
    MOVE,
    key("enter", "open", 0),
    key("t", "turns", 4),
    key("n", "new", 5),
    ALL_KEYS,
    QUIT,
];
const AGENT_KEYS: [Key; 5] = [
    MOVE,
    key("a", "add to a bucket", 0),
    key("n", "new", 5),
    ALL_KEYS,
    QUIT,
];
const EMPTY_KEYS: [Key; 4] = [
    key("n", "new bucket", 0),
    key("i", "install", 2),
    ALL_KEYS,
    QUIT,
];

/// Draws the first screen, or the reason why it cannot be read. Returns its
/// last line.
pub(super) fn draw_buckets(
    frame: &mut Frame<'_>,
    area: Rect,
    contents: &Result<Contents, String>,
    app: &mut App,
) -> Footer {
    // One empty column on each side.
    let width = usize::from(area.width).saturating_sub(2);
    let lines = match contents {
        Ok(contents) => {
            let items = contents.items();
            if !items.is_empty() {
                let columns = Columns::new(contents, &items, usize::from(area.width));
                let keys = match items.get(app.cursor()) {
                    Some(Item::Bucket(_)) => BUCKET_KEYS.to_vec(),
                    Some(Item::Agent(_)) => AGENT_KEYS.to_vec(),
                    None => EMPTY_KEYS.to_vec(),
                };
                let sections = sections(contents, &items, app.cursor(), &columns);
                return Footer {
                    keys,
                    position: draw_sections(frame, area, sections, app),
                };
            }
            if is_new(contents) {
                setup_lines(app.install_is_needed(), width)
            } else {
                let text = "No buckets and no agents in this workspace.";
                vec![Line::from(Span::styled(text, theme::DIM))]
            }
        }
        Err(message) => {
            let mut lines = vec![
                Line::from(Span::styled("Cannot read the buckets", theme::BAD.bold())),
                Line::default(),
            ];
            lines.extend(styled_lines(message, width, Style::new()));
            lines.push(Line::default());
            lines.push(Line::styled("Try", theme::STRONG));
            for (number, step) in TRY_STEPS.iter().enumerate() {
                let label = vec![Span::styled(format!("{}  ", number + 1), theme::DIM)];
                lines.extend(labelled_lines(label, step, Style::new(), width));
            }
            lines
        }
    };
    // One empty column on each side, as every line of the pane has.
    frame.render_widget(Paragraph::new(lines), area.inner(Margin::new(1, 0)));
    Footer {
        keys: match contents {
            Ok(_) => EMPTY_KEYS.to_vec(),
            // No other key does something while the read fails.
            Err(_) => vec![QUIT],
        },
        position: String::new(),
    }
}

/// Tells whether the pane shows the steps of the set-up for `contents`: the
/// workspace has no bucket and no agent, and no archived bucket of its
/// folder waits for the user. While one waits, the notice above says so,
/// and no agent joins a bucket by itself.
pub(super) fn is_new(contents: &Contents) -> bool {
    contents.items().is_empty() && contents.archived.is_empty()
}

/// Returns the steps of the set-up for a workspace without buckets and
/// without agents, `width` columns wide. The step to do now stands out:
/// the install while it has something to change, and then the start of an
/// agent.
fn setup_lines(install_needed: bool, width: usize) -> Vec<Line<'static>> {
    // A step: its number, its title, and at the end of the line `end`.
    let step = |number: &str, is_now: bool, title: &str, end: Vec<Span<'static>>| {
        let (number_style, title_style) = if is_now {
            (theme::ACCENT.bold(), theme::STRONG)
        } else {
            (theme::DIM, Style::new())
        };
        let end_width: usize = end.iter().map(Span::width).sum();
        // Three columns for the number, and one in front of the end.
        let room = width.saturating_sub(end_width + 4);
        let title = format!("{:<room$} ", fitted(title, room));
        let mut spans = vec![
            Span::styled(format!("{number}  "), number_style),
            Span::styled(title, title_style),
        ];
        spans.extend(end);
        Line::from(spans)
    };
    let hint = |text: &str| labelled_lines(vec![Span::raw("   ")], text, theme::DIM, width);
    let install = if install_needed {
        key_spans("i", "install").to_vec()
    } else {
        vec![Span::styled("done", theme::GOOD)]
    };
    let hooks = format!(
        "{} get {} hooks each. Nothing is written before you confirm.",
        AgentKind::all_names(),
        HOOKS.len()
    );

    let mut lines = vec![Line::styled("Set up", theme::STRONG), Line::default()];
    lines.push(step(
        "1",
        install_needed,
        "Install the agent hooks",
        install,
    ));
    // A step that is done needs no explanation.
    if install_needed {
        lines.extend(hint(&hooks));
    }
    lines.push(Line::default());
    let start = "Start an agent in this workspace";
    lines.push(step("2", !install_needed, start, Vec::new()));
    lines.extend(hint(
        "The first agent of a new workspace joins a bucket called main by itself.",
    ));
    lines.push(Line::default());
    let add = key_spans("a", "add").to_vec();
    lines.push(step("3", false, "Add your other agents", add));
    lines.extend(hint(
        "A later agent is listed as not in a bucket until you add it.",
    ));
    lines
}

/// Draws `sections` in `area`, one under the other with a rule between
/// two, and gives `app` the scroll position that was used. Returns the
/// position text.
fn draw_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    sections: Vec<Section>,
    app: &mut App,
) -> String {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut cursor_lines = None;
    for section in sections {
        if !lines.is_empty() {
            lines.push(rule(usize::from(area.width)));
        }
        let top = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        if let Some((first, last)) = section.cursor_lines {
            cursor_lines = Some((top.saturating_add(first), top.saturating_add(last)));
        }
        lines.extend(section.lines);
    }
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    // Lines that do not fit; also the last scroll position.
    let hidden = height.saturating_sub(area.height);
    let mut scroll = app.scroll();
    if let (true, Some((first, last))) = (app.follows_cursor(), cursor_lines) {
        let last_shown = scroll.saturating_add(area.height).saturating_sub(1);
        if first < scroll {
            scroll = first;
        } else if last > last_shown {
            scroll = last.saturating_sub(area.height.saturating_sub(1));
        }
    }
    let scroll = scroll.min(hidden);
    let shown = area.height.min(height);
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), area);

    app.buckets_drawn(scroll);
    if hidden == 0 {
        String::new()
    } else {
        format!("PgUp/PgDn  {}-{} of {height}", scroll + 1, scroll + shown)
    }
}

/// One part of the first screen: a bucket with its agents, or the agents
/// that are in no bucket.
struct Section {
    lines: Vec<Line<'static>>,
    /// First and last line to keep in view, counted from the first line.
    cursor_lines: Option<(u16, u16)>,
}

/// Returns the parts to draw for `items`, with the item at `cursor` on the
/// bar.
fn sections(
    contents: &Contents,
    items: &[Item<'_>],
    cursor: usize,
    columns: &Columns,
) -> Vec<Section> {
    let mut sections = Vec::new();
    let mut others = Section {
        lines: vec![Line::from(Span::styled(" not in a bucket", theme::DIM))],
        cursor_lines: None,
    };
    for (index, item) in items.iter().enumerate() {
        let is_selected = index == cursor;
        match item {
            Item::Bucket(bucket) => {
                let from = if bucket.workspace.as_ref() == Some(&contents.workspace) {
                    ""
                } else {
                    " \u{b7} from another workspace"
                };
                let facts = format!("{}{from}", bucket_facts(contents, bucket));
                let mut lines = vec![columns.head(&bucket.name, &facts, is_selected)];
                lines.extend(
                    bucket
                        .members
                        .iter()
                        .map(|member| member_row(contents, member, columns, false)),
                );
                if bucket.members.is_empty() {
                    lines.push(Line::from(Span::styled("   no agents yet", theme::DIM)));
                }
                sections.push(Section {
                    lines,
                    cursor_lines: is_selected.then_some((0, 0)),
                });
            }
            Item::Agent(agent) => {
                if is_selected {
                    let line = u16::try_from(others.lines.len()).unwrap_or(u16::MAX);
                    // On the first agent, the line above it stays in view.
                    let first = if line == 1 { 0 } else { line };
                    others.cursor_lines = Some((first, line));
                }
                others.lines.push(columns.row(
                    is_selected,
                    agent.kind.as_deref().unwrap_or(MISSING),
                    agent.title.as_deref().unwrap_or(MISSING),
                    &agent.status,
                    agent.pane_id.as_str(),
                ));
            }
        }
    }
    if others.lines.len() > 1 {
        sections.push(others);
    }
    sections
}

/// Returns the row of `member`, with the status and the name of the agent
/// in its pane. `is_selected` puts it on the bar of the cursor.
pub(super) fn member_row(
    contents: &Contents,
    member: &Member,
    columns: &Columns,
    is_selected: bool,
) -> Line<'static> {
    let ids = &member.ids;
    let agent = ids
        .pane_id
        .as_ref()
        .and_then(|pane| contents.agent_in(pane));
    let status = match ids.pane_id.as_ref() {
        None => "no pane",
        Some(_) => agent.map_or("no agent", |agent| &agent.status),
    };
    columns.row(
        is_selected,
        member.kind.as_str(),
        agent
            .and_then(|agent| agent.title.as_deref())
            .unwrap_or(MISSING),
        status,
        ids.pane_id.as_ref().map_or(MISSING, PaneId::as_str),
    )
}

/// The columns of the rows with agents, in a pane that is `width` columns
/// wide.
///
/// A narrow pane leaves out the pane of an agent first, then the word of
/// its status: its colour is still on the dot in front of the agent.
pub(super) struct Columns {
    width: usize,
    /// Columns of the name of an agent.
    name: usize,
    has_status: bool,
    has_pane: bool,
}

impl Columns {
    /// Columns in front of the name: three empty ones, the dot, the kind.
    pub(super) const LEAD: usize = 5 + KIND_WIDTH;

    /// Columns of the pane, with the space in front of it.
    const PANE: usize = 10;

    /// Returns the columns for the agents of `items`: the name takes the
    /// width of the longest one, and at most [`NAME_WIDTH`].
    pub(super) fn new(contents: &Contents, items: &[Item<'_>], width: usize) -> Self {
        let chars = |title: Option<&str>| title.map_or(0, |title| title.chars().count());
        let longest = items
            .iter()
            .map(|item| match item {
                Item::Bucket(bucket) => bucket
                    .members
                    .iter()
                    .filter_map(|member| contents.agent_in(member.ids.pane_id.as_ref()?))
                    .map(|agent| chars(agent.title.as_deref()))
                    .max()
                    .unwrap_or(0),
                Item::Agent(agent) => chars(agent.title.as_deref()),
            })
            .max()
            .unwrap_or(0);
        let name = longest.clamp(MISSING.len(), NAME_WIDTH);
        // Two columns between the name and the status, and one at the end.
        let with_status = Self::LEAD + name + 2 + STATUS_WIDTH + 1;
        let has_status = width >= with_status;
        Self {
            width,
            name: if has_status {
                name
            } else {
                name.min(width.saturating_sub(Self::LEAD + 1))
            },
            has_status,
            has_pane: width >= with_status + Self::PANE,
        }
    }

    /// Returns the line of a bucket: its name, and at the end of the line
    /// `facts` about it.
    fn head(&self, name: &str, facts: &str, is_selected: bool) -> Line<'static> {
        // One empty column at each end, and one between the two.
        let room = self.width.saturating_sub(3);
        let name = fitted(name, room);
        let room = room.saturating_sub(name.chars().count());
        let facts = fitted(facts, room);
        let line = Line::from(vec![
            Span::raw(" "),
            Span::styled(name, theme::STRONG),
            Span::styled(format!(" {facts:>room$} "), dim(is_selected)),
        ]);
        on_bar(line, is_selected)
    }

    /// Returns the row of an agent of `kind` with the name `name` and the
    /// status `status` in the pane `pane`. It takes the whole width, so
    /// that the bar of the cursor does too.
    fn row(
        &self,
        is_selected: bool,
        kind: &str,
        name: &str,
        status: &str,
        pane: &str,
    ) -> Line<'static> {
        let name = format!("{:<width$}", fitted(name, self.name), width = self.name);
        let mut spans = vec![
            Span::raw("   "),
            Span::styled(DOT, theme::status(status)),
            Span::styled(format!("{kind:<KIND_WIDTH$}"), theme::agent(kind)),
            Span::styled(name, strong_if(is_selected)),
        ];
        let mut taken = Self::LEAD + self.name;
        if self.has_status {
            let word = format!("  {status:<STATUS_WIDTH$}");
            taken += word.chars().count();
            // The word of a quiet status is not grey on the bar.
            let style = match theme::status(status) {
                style if style == theme::DIM => dim(is_selected),
                style => style,
            };
            spans.push(Span::styled(word, style));
        }
        // One empty column at the end.
        let gap = self.width.saturating_sub(taken + 1);
        if self.has_pane {
            spans.push(Span::styled(format!("{pane:>gap$} "), dim(is_selected)));
        } else {
            spans.push(Span::raw(" ".repeat(gap + 1)));
        }
        let line = Line::from(spans);
        on_bar(line, is_selected)
    }
}
