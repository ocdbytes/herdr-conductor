//! The delivery report of a bucket: what its agents wrote, and what reached
//! the other agents.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::delivery::Form;
use crate::entry::{EntryId, EntryKind};
use crate::time::Timestamp;

/// Most IDs of entries that the report names in one line.
const IDS_NAMED: usize = 10;

/// A member of the bucket: a value that is the same for the same member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MemberKey(i64);

impl MemberKey {
    /// Wraps the row ID that the database gave a member.
    pub const fn from_row_id(id: i64) -> Self {
        Self(id)
    }
}

/// An entry of the bucket, open or closed, as the report needs it.
#[derive(Debug, Clone, Copy)]
pub struct Written {
    id: EntryId,
    kind: EntryKind,
    author: Option<MemberKey>,
    at: Timestamp,
}

impl Written {
    /// Describes the entry `id` that `author` wrote at `at`. The user is the
    /// author if it is `None`.
    pub fn new(id: EntryId, kind: EntryKind, author: Option<MemberKey>, at: Timestamp) -> Self {
        Self {
            id,
            kind,
            author,
            at,
        }
    }
}

/// One row of the delivery log: an entry reached a member.
#[derive(Debug, Clone, Copy)]
pub struct Delivered {
    entry: EntryId,
    member: MemberKey,
    form: Form,
    at: Timestamp,
}

impl Delivered {
    /// Describes that `entry` reached `member` as `form` at `at`.
    pub fn new(entry: EntryId, member: MemberKey, form: Form, at: Timestamp) -> Self {
        Self {
            entry,
            member,
            form,
            at,
        }
    }
}

/// The end of a turn of a member.
#[derive(Debug, Clone, Copy)]
pub struct TurnEnd {
    member: MemberKey,
    at: Timestamp,
}

impl TurnEnd {
    /// Describes that a turn of `member` ended at `at`.
    pub fn new(member: MemberKey, at: Timestamp) -> Self {
        Self { member, at }
    }
}

/// The numbers of one bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BucketReport {
    name: String,
    /// The name of the workspace, and whether it is open.
    workspace: Option<(String, bool)>,
    members: usize,
    turns: usize,
    turns_with_entries: usize,
    /// The number of entries of each kind that has some.
    kinds: Vec<(EntryKind, usize)>,
    /// Entries that have a member other than their author to reach.
    reachable: usize,
    as_title: usize,
    pushed: usize,
    fetched: usize,
    unreached: Vec<EntryId>,
    titles: usize,
    titles_read: usize,
    /// Median time from the writing of an entry to its first delivery, in
    /// milliseconds.
    delay: Option<i64>,
}

impl BucketReport {
    /// Counts what the bucket `name` with `members` members has stored.
    ///
    /// The rules:
    ///
    /// | Number | Rule |
    /// |---|---|
    /// | Turns that wrote an entry | The member wrote an entry after its turn before and up to the end of the turn |
    /// | Reached another agent | A delivery to a member that is not the author; an entry of the user can reach every member |
    /// | Reached nobody | No such delivery, although the bucket has such a member |
    /// | Titles read in full | The member got the title of an entry and fetched the entry at that time or later |
    /// | Time to first delivery | The median, over the entries that reached another agent |
    pub fn new(
        name: impl Into<String>,
        members: usize,
        entries: &[Written],
        deliveries: &[Delivered],
        turns: &[TurnEnd],
    ) -> Self {
        let mut report = Self {
            name: name.into(),
            workspace: None,
            members,
            turns: turns.len(),
            turns_with_entries: turns_with_entries(entries, turns),
            kinds: EntryKind::ALL
                .into_iter()
                .map(|kind| {
                    let count = entries.iter().filter(|entry| entry.kind == kind).count();
                    (kind, count)
                })
                .filter(|(_, count)| *count > 0)
                .collect(),
            reachable: 0,
            as_title: 0,
            pushed: 0,
            fetched: 0,
            unreached: Vec::new(),
            titles: 0,
            titles_read: 0,
            delay: None,
        };

        let mut delays = Vec::new();
        for entry in entries {
            // The author is one of the members, the user is not.
            let others = members.saturating_sub(usize::from(entry.author.is_some()));
            if others == 0 {
                continue;
            }
            report.reachable += 1;
            // ponytail: scans every delivery for each entry. Group the
            // deliveries by entry first if a report of thousands of entries
            // gets slow.
            let reached: Vec<&Delivered> = deliveries
                .iter()
                .filter(|delivery| {
                    delivery.entry == entry.id && Some(delivery.member) != entry.author
                })
                .collect();
            let has = |form| reached.iter().any(|delivery| delivery.form == form);
            report.as_title += usize::from(has(Form::Title));
            report.pushed += usize::from(has(Form::Pushed));
            report.fetched += usize::from(has(Form::Fetched));
            match reached.iter().map(|delivery| delivery.at).min() {
                Some(first) => {
                    let delay = first.as_unix_millis() - entry.at.as_unix_millis();
                    delays.push(delay.max(0));
                }
                None => report.unreached.push(entry.id),
            }

            // The first title of each member that got one, and whether that
            // member fetched the entry then or later.
            let mut first_titles: BTreeMap<MemberKey, Timestamp> = BTreeMap::new();
            for delivery in reached
                .iter()
                .filter(|delivery| delivery.form == Form::Title)
            {
                let first = first_titles.entry(delivery.member).or_insert(delivery.at);
                *first = (*first).min(delivery.at);
            }
            report.titles += first_titles.len();
            report.titles_read += first_titles
                .iter()
                .filter(|&(member, title_at)| {
                    reached.iter().any(|delivery| {
                        delivery.form == Form::Fetched
                            && delivery.member == *member
                            && delivery.at >= *title_at
                    })
                })
                .count();
        }
        delays.sort_unstable();
        report.delay = delays.get(delays.len() / 2).copied();
        report
    }

    /// Sets the name of the workspace of the bucket, and whether it is open.
    #[must_use]
    pub fn in_workspace(mut self, label: impl Into<String>, is_open: bool) -> Self {
        self.workspace = Some((label.into(), is_open));
        self
    }
}

/// Returns the number of `turns` in which the member wrote one of `entries`:
/// after its turn before, and up to the end of the turn.
fn turns_with_entries(entries: &[Written], turns: &[TurnEnd]) -> usize {
    let mut ends: BTreeMap<MemberKey, BTreeSet<Timestamp>> = BTreeMap::new();
    for turn in turns {
        ends.entry(turn.member).or_default().insert(turn.at);
    }
    // An entry belongs to the first turn of its author that ended at its time
    // or later.
    let mut with_entries: BTreeSet<(MemberKey, Timestamp)> = BTreeSet::new();
    for entry in entries {
        let turn = entry
            .author
            .and_then(|author| Some((author, *ends.get(&author)?.range(entry.at..).next()?)));
        with_entries.extend(turn);
    }
    // Two turns of a member that ended at the same time count as one here.
    with_entries.len()
}

/// Returns `millis` in words, such as `4 min`.
fn in_words(millis: i64) -> String {
    let minutes = millis / 60_000;
    match minutes {
        0 => "under 1 min".to_owned(),
        1..60 => format!("{minutes} min"),
        60..2880 => format!("{} h", minutes / 60),
        _ => format!("{} d", minutes / 1440),
    }
}

impl fmt::Display for BucketReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.workspace {
            Some((label, true)) => writeln!(f, "Bucket {} (workspace {label})", self.name)?,
            Some((label, false)) => {
                writeln!(f, "Bucket {} (workspace {label}, closed)", self.name)?;
            }
            None => writeln!(f, "Bucket {}", self.name)?,
        }
        writeln!(f, "  agents   {}", self.members)?;
        writeln!(
            f,
            "  turns    {}, of which {} wrote an entry",
            self.turns, self.turns_with_entries
        )?;
        let total: usize = self.kinds.iter().map(|(_, count)| count).sum();
        if total == 0 {
            return writeln!(f, "  entries  0");
        }
        let kinds: Vec<String> = self
            .kinds
            .iter()
            .map(|(kind, count)| format!("{count} {kind}"))
            .collect();
        writeln!(f, "  entries  {total}: {}", kinds.join(", "))?;

        writeln!(f)?;
        if self.reachable == 0 {
            return writeln!(f, "  No other agent is in the bucket to get these entries.");
        }
        writeln!(f, "  Reached another agent")?;
        writeln!(
            f,
            "    as a title             {} of {}",
            self.as_title, self.reachable
        )?;
        writeln!(f, "    in full before a tool  {}", self.pushed)?;
        writeln!(f, "    in full with get       {}", self.fetched)?;
        write!(f, "    reached nobody         {}", self.unreached.len())?;
        if !self.unreached.is_empty() {
            let ids: Vec<String> = self
                .unreached
                .iter()
                .take(IDS_NAMED)
                .map(EntryId::to_string)
                .collect();
            write!(f, ": entries {}", ids.join(", "))?;
            if self.unreached.len() > IDS_NAMED {
                write!(f, " and {} more", self.unreached.len() - IDS_NAMED)?;
            }
        }
        writeln!(f)?;

        if self.titles > 0 || self.delay.is_some() {
            writeln!(f)?;
        }
        if self.titles > 0 {
            writeln!(
                f,
                "  Titles that were then read in full  {} of {}",
                self.titles_read, self.titles
            )?;
        }
        if let Some(delay) = self.delay {
            writeln!(
                f,
                "  Time from write to first delivery   median {}",
                in_words(delay)
            )?;
        }
        Ok(())
    }
}

/// Returns the text of the report for `buckets`: one block for each.
pub fn text(buckets: &[BucketReport]) -> String {
    if buckets.is_empty() {
        return "No buckets in this Herdr session.\n".to_owned();
    }
    let blocks: Vec<String> = buckets.iter().map(BucketReport::to_string).collect();
    blocks.join("\n")
}
