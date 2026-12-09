//! Checks the numbers of the delivery report, and its text.

use conductor_core::delivery::Form;
use conductor_core::entry::{EntryId, EntryKind};
use conductor_core::report::{self, BucketReport, Delivered, MemberKey, TurnEnd, Written};
use conductor_core::time::Timestamp;

/// Returns the time `minute` minutes after 0.
fn at(minute: i64) -> Timestamp {
    Timestamp::from_unix_millis(minute * 60_000)
}

/// Returns the entry `id` that the member `author`, or the user, wrote at
/// `minute`.
fn entry(id: i64, kind: EntryKind, author: Option<i64>, minute: i64) -> Written {
    Written::new(
        EntryId::from_row_id(id),
        kind,
        author.map(MemberKey::from_row_id),
        at(minute),
    )
}

/// Returns that the entry `entry` reached `member` as `form` at `minute`.
fn delivery(entry: i64, member: i64, form: Form, minute: i64) -> Delivered {
    Delivered::new(
        EntryId::from_row_id(entry),
        MemberKey::from_row_id(member),
        form,
        at(minute),
    )
}

/// Returns that a turn of `member` ended at `minute`.
fn turn(member: i64, minute: i64) -> TurnEnd {
    TurnEnd::new(MemberKey::from_row_id(member), at(minute))
}

/// Returns the line of `report` that starts with `start`, without the spaces
/// around it.
#[track_caller]
fn line(report: &BucketReport, start: &str) -> String {
    let text = report.to_string();
    text.lines()
        .map(str::trim)
        .find(|line| line.starts_with(start))
        .unwrap_or_else(|| panic!("no line starts with `{start}`:\n{text}"))
        .to_owned()
}

/// A finding of the member 1, written at minute 10 in a bucket of two.
fn one_finding(deliveries: &[Delivered]) -> BucketReport {
    let entries = [entry(1, EntryKind::Finding, Some(1), 10)];
    BucketReport::new("main", 2, &entries, deliveries, &[])
}

#[test]
fn report_of_a_bucket_is_written_as_text() {
    let entries = [
        entry(1, EntryKind::Decision, Some(1), 10),
        entry(2, EntryKind::Finding, Some(1), 20),
        entry(3, EntryKind::Finding, Some(2), 30),
        // The user wrote this one in the pane.
        entry(4, EntryKind::Doc, None, 40),
    ];
    let deliveries = [
        delivery(1, 2, Form::Title, 12),
        delivery(1, 2, Form::Fetched, 15),
        delivery(1, 3, Form::Title, 14),
        delivery(2, 2, Form::Pushed, 25),
        // The author got its own entry again in a new conversation.
        delivery(3, 2, Form::Title, 31),
        delivery(4, 1, Form::Title, 45),
    ];
    let turns = [
        turn(1, 15),
        turn(1, 50),
        turn(2, 28),
        turn(2, 35),
        turn(3, 60),
    ];

    let report = BucketReport::new("main", 3, &entries, &deliveries, &turns)
        .in_workspace("my project", true);

    assert_eq!(
        report.to_string(),
        "\
Bucket main (workspace my project)
  agents   3
  turns    5, of which 3 wrote an entry
  entries  4: 1 decision, 2 finding, 1 doc

  Reached another agent
    as a title             2 of 4
    in full before a tool  1
    in full with get       1
    reached nobody         1: entries 3

  Titles that were then read in full  1 of 3
  Time from write to first delivery   median 5 min
"
    );
}

#[test]
fn turn_has_the_entries_that_its_member_wrote_after_the_turn_before() {
    let entries = [
        // At the end of the first turn, to the millisecond.
        entry(1, EntryKind::Finding, Some(1), 10),
        // After the last turn of the member.
        entry(2, EntryKind::Finding, Some(1), 40),
        // An entry of the user is in no turn.
        entry(3, EntryKind::Doc, None, 15),
        // Two entries in one turn count that turn once.
        entry(4, EntryKind::Finding, Some(2), 3),
        entry(5, EntryKind::Finding, Some(2), 4),
    ];
    let turns = [turn(1, 10), turn(1, 20), turn(2, 5)];

    let report = BucketReport::new("main", 2, &entries, &[], &turns);

    assert_eq!(
        line(&report, "turns"),
        "turns    3, of which 2 wrote an entry"
    );
}

#[test]
fn title_counts_as_read_only_if_the_entry_was_fetched_at_that_time_or_later() {
    let before = one_finding(&[
        delivery(1, 2, Form::Fetched, 11),
        delivery(1, 2, Form::Title, 12),
    ]);
    let after = one_finding(&[
        delivery(1, 2, Form::Title, 12),
        delivery(1, 2, Form::Title, 20),
        delivery(1, 2, Form::Fetched, 12),
    ]);

    assert_eq!(
        line(&before, "Titles"),
        "Titles that were then read in full  0 of 1"
    );
    // Two titles for one agent are one title.
    assert_eq!(
        line(&after, "Titles"),
        "Titles that were then read in full  1 of 1"
    );
}

#[test]
fn bucket_with_one_agent_has_nobody_to_reach_but_an_entry_of_the_user_has_that_agent() {
    let own = [entry(1, EntryKind::Finding, Some(1), 10)];
    let of_the_user = [entry(1, EntryKind::Doc, None, 10)];

    let alone = BucketReport::new("main", 1, &own, &[], &[]);
    let with_a_document = BucketReport::new("main", 1, &of_the_user, &[], &[]);

    assert!(
        alone
            .to_string()
            .ends_with("\n  No other agent is in the bucket to get these entries.\n"),
        "{alone}"
    );
    assert_eq!(
        line(&with_a_document, "reached nobody"),
        "reached nobody         1: entries 1"
    );
}

#[test]
fn bucket_without_entries_has_three_lines_after_its_name() {
    let report = BucketReport::new("old", 2, &[], &[], &[]).in_workspace("notes", false);

    assert_eq!(
        report.to_string(),
        "Bucket old (workspace notes, closed)\n  agents   2\n  turns    0, of which 0 wrote an entry\n  entries  0\n"
    );
}

#[test]
fn long_list_of_entries_that_reached_nobody_is_cut_off() {
    let entries: Vec<Written> = (1..=12)
        .map(|id| entry(id, EntryKind::Finding, Some(1), 10))
        .collect();

    let report = BucketReport::new("main", 2, &entries, &[], &[]);

    assert_eq!(
        line(&report, "reached nobody"),
        "reached nobody         12: entries 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 and 2 more"
    );
    // Nothing was delivered, so there is no line about titles or time.
    assert!(!report.to_string().contains("Time from write"), "{report}");
}

#[test]
fn time_to_the_first_delivery_is_the_median_in_words() {
    let median = |minutes: &[i64]| {
        let entries: Vec<Written> = (1..)
            .zip(minutes)
            .map(|(id, _)| entry(id, EntryKind::Finding, Some(1), 0))
            .collect();
        let deliveries: Vec<Delivered> = (1..)
            .zip(minutes)
            .map(|(id, minute)| delivery(id, 2, Form::Pushed, *minute))
            .collect();
        let report = BucketReport::new("main", 2, &entries, &deliveries, &[]);
        line(&report, "Time from write")
    };

    assert_eq!(
        median(&[0]),
        "Time from write to first delivery   median under 1 min"
    );
    // The later delivery of two, and the middle one of three.
    assert_eq!(
        median(&[3, 90]),
        "Time from write to first delivery   median 1 h"
    );
    assert_eq!(
        median(&[59, 3 * 24 * 60, 1]),
        "Time from write to first delivery   median 59 min"
    );
    assert_eq!(
        median(&[3 * 24 * 60]),
        "Time from write to first delivery   median 3 d"
    );
}

#[test]
fn text_has_a_block_for_each_bucket_or_says_that_there_is_none() {
    let first = BucketReport::new("main", 1, &[], &[], &[]);
    let second = BucketReport::new("other", 1, &[], &[], &[]);

    let text = report::text(&[first.clone(), second.clone()]);

    assert_eq!(text, format!("{first}\n{second}"));
    assert_eq!(report::text(&[]), "No buckets in this Herdr session.\n");
}
