//! Checks the rules that find stored members among the panes of Herdr.

use conductor_core::id::{HerdrWorkspaceId, PaneId, SessionId, TerminalId};
use conductor_core::member::MemberIds;
use conductor_core::reconcile::{LivePane, MemberPaneStatus, Snapshot, locate};

/// Returns a stored member. An empty text is a missing ID.
fn stored(pane: &str, terminal: &str) -> MemberIds {
    MemberIds::new(
        (!pane.is_empty()).then(|| PaneId::new(pane).unwrap()),
        (!terminal.is_empty()).then(|| TerminalId::new(terminal).unwrap()),
        Some(SessionId::new("a").unwrap()),
    )
}

/// Finds `members` in `herdr`, the live panes as (pane ID, terminal ID).
fn statuses(members: &[MemberIds], herdr: &[(&str, &str)]) -> Vec<MemberPaneStatus> {
    let ids: Vec<(PaneId, TerminalId)> = herdr
        .iter()
        .map(|(pane, terminal)| {
            (
                PaneId::new(*pane).unwrap(),
                TerminalId::new(*terminal).unwrap(),
            )
        })
        .collect();
    let panes: Vec<LivePane<'_>> = ids
        .iter()
        .map(|(pane, terminal)| LivePane::new(pane, terminal))
        .collect();
    locate(members, &panes)
}

#[test]
fn member_in_its_pane_and_terminal_is_unchanged() {
    let members = [stored("w1:p1", "term_1")];
    assert_eq!(
        statuses(&members, &[("w1:p2", "term_2"), ("w1:p1", "term_1")]),
        [MemberPaneStatus::Unchanged]
    );
}

#[test]
fn member_without_a_pane_is_unchanged() {
    let members = [stored("", "")];
    assert_eq!(
        statuses(&members, &[("w1:p1", "term_1")]),
        [MemberPaneStatus::Unchanged]
    );
}

#[test]
fn moved_pane_is_found_by_its_terminal() {
    // The pane `w1:p1` was moved to another workspace and is `w2:p1` now.
    let members = [stored("w1:p1", "term_1")];
    assert_eq!(
        statuses(&members, &[("w1:p2", "term_2"), ("w2:p1", "term_1")]),
        [MemberPaneStatus::Changed(1)]
    );
}

#[test]
fn pane_is_found_by_its_id_after_a_restart() {
    // A restart of Herdr gives every pane a new terminal.
    let members = [stored("w1:p1", "term_1")];
    assert_eq!(
        statuses(&members, &[("w1:p1", "term_9")]),
        [MemberPaneStatus::Changed(0)]
    );
}

#[test]
fn member_without_a_stored_terminal_is_found_by_its_pane_id() {
    let members = [stored("w1:p1", "")];
    assert_eq!(
        statuses(&members, &[("w1:p1", "term_1")]),
        [MemberPaneStatus::Changed(0)]
    );
}

#[test]
fn member_whose_pane_was_closed_is_lost() {
    let members = [stored("w1:p1", "term_1")];
    assert_eq!(
        statuses(&members, &[("w1:p2", "term_2")]),
        [MemberPaneStatus::Lost]
    );
    assert_eq!(statuses(&members, &[]), [MemberPaneStatus::Lost]);
}

#[test]
fn pane_id_of_a_pane_that_another_member_is_in_does_not_count() {
    // Herdr gave the ID `w2` out again. The first member's pane is gone; the
    // second member's pane was moved there and is `w2:p1` now.
    let members = [stored("w2:p1", "term_old"), stored("w1:p1", "term_1")];
    assert_eq!(
        statuses(&members, &[("w2:p1", "term_1")]),
        [MemberPaneStatus::Lost, MemberPaneStatus::Changed(0)]
    );
}

#[test]
fn each_member_gets_its_own_pane() {
    let members = [
        stored("w1:p1", "term_1"),
        stored("w1:p2", "term_2"),
        stored("w1:p3", "term_3"),
    ];
    // After a restart the first two panes are back and the third is gone.
    assert_eq!(
        statuses(&members, &[("w1:p2", "term_8"), ("w1:p1", "term_7")]),
        [
            MemberPaneStatus::Changed(1),
            MemberPaneStatus::Changed(0),
            MemberPaneStatus::Lost
        ]
    );
}

#[test]
fn snapshot_knows_its_workspaces() {
    let (w1, w2) = (
        HerdrWorkspaceId::new("w1").unwrap(),
        HerdrWorkspaceId::new("w2").unwrap(),
    );
    let workspaces = [&w1];
    let snapshot = Snapshot::new(&[], &workspaces);

    assert!(snapshot.has_workspace(&w1));
    assert!(!snapshot.has_workspace(&w2));
}
