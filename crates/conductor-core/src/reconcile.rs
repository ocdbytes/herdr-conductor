//! Bringing the stored members in line with the panes that Herdr has.
//!
//! [`locate`] runs first:
//! [`Arrival::allocate`](crate::member::Arrival::allocate) needs current IDs.

use crate::id::{HerdrWorkspaceId, PaneId, TerminalId};
use crate::member::MemberIds;

/// A pane that Herdr has now.
#[derive(Debug, Clone, Copy)]
pub struct LivePane<'a> {
    pane_id: &'a PaneId,
    terminal_id: &'a TerminalId,
}

impl<'a> LivePane<'a> {
    /// Describes the pane `pane_id`, whose terminal is `terminal_id`.
    pub fn new(pane_id: &'a PaneId, terminal_id: &'a TerminalId) -> Self {
        Self {
            pane_id,
            terminal_id,
        }
    }

    /// Returns the ID of the pane.
    pub fn pane_id(&self) -> &'a PaneId {
        self.pane_id
    }

    /// Returns the ID of the terminal in the pane.
    pub fn terminal_id(&self) -> &'a TerminalId {
        self.terminal_id
    }
}

/// What Herdr has at one moment: every pane and every workspace of its
/// session.
#[derive(Debug, Clone, Copy)]
pub struct Snapshot<'a> {
    panes: &'a [LivePane<'a>],
    workspaces: &'a [&'a HerdrWorkspaceId],
}

impl<'a> Snapshot<'a> {
    /// Describes a Herdr session that has `panes` and `workspaces`. Both must
    /// be complete: a member whose pane is not listed loses its pane, and a
    /// workspace that is not listed is closed.
    pub fn new(panes: &'a [LivePane<'a>], workspaces: &'a [&'a HerdrWorkspaceId]) -> Self {
        Self { panes, workspaces }
    }

    /// Returns the panes.
    pub fn panes(&self) -> &'a [LivePane<'a>] {
        self.panes
    }

    /// Tells whether Herdr has the workspace `workspace`.
    pub fn has_workspace(&self, workspace: &HerdrWorkspaceId) -> bool {
        self.workspaces.contains(&workspace)
    }
}

/// Where a stored member is among the panes that Herdr has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberPaneStatus {
    /// The stored IDs are right, or the member has no pane.
    Unchanged,
    /// The member is in the pane at this position of the given panes, and
    /// its stored pane ID or terminal ID is old.
    Changed(usize),
    /// The pane of the member was closed.
    Lost,
}

/// Finds each of `members` in `panes`. The result has one
/// [`MemberPaneStatus`] for each member, in the same order.
///
/// The first rule that fits a member decides:
///
/// | # | Condition | Meaning | Result |
/// |---|---|---|---|
/// | 1 | The member has no pane ID and no terminal ID | No pane | [`MemberPaneStatus::Unchanged`] |
/// | 2 | A pane has the terminal ID of the member | Same pane, moved if the pane ID differs | that pane |
/// | 3 | A pane has the pane ID of the member, and a terminal that no member has | Same pane after a restart of Herdr | that pane |
/// | 4 | Otherwise | Pane closed | [`MemberPaneStatus::Lost`] |
///
/// Rule 3 skips the pane of another member: Herdr can give out a workspace
/// ID a second time, so a pane ID alone can fit by chance.
///
/// # Examples
///
/// ```
/// use conductor_core::id::{PaneId, SessionId, TerminalId};
/// use conductor_core::member::MemberIds;
/// use conductor_core::reconcile::{LivePane, MemberPaneStatus, locate};
///
/// let members = [MemberIds::new(
///     Some(PaneId::new("w1:p1")?),
///     Some(TerminalId::new("term_1")?),
///     Some(SessionId::new("session-a")?),
/// )];
///
/// // Herdr was restarted: the pane has a new terminal.
/// let (pane, terminal) = (PaneId::new("w1:p1")?, TerminalId::new("term_2")?);
/// let panes = [LivePane::new(&pane, &terminal)];
///
/// assert_eq!(locate(&members, &panes), [MemberPaneStatus::Changed(0)]);
/// # Ok::<(), conductor_core::id::IdError>(())
/// ```
pub fn locate(members: &[MemberIds], panes: &[LivePane<'_>]) -> Vec<MemberPaneStatus> {
    let pane_with_terminal = |terminal: Option<&TerminalId>| {
        panes
            .iter()
            .position(|pane| Some(pane.terminal_id) == terminal)
    };
    let is_terminal_of_a_member = |terminal: &TerminalId| {
        members
            .iter()
            .any(|member| member.terminal_id() == Some(terminal))
    };

    members
        .iter()
        .map(|member| {
            if member.pane_id().is_none() && member.terminal_id().is_none() {
                return MemberPaneStatus::Unchanged;
            }
            let found = pane_with_terminal(member.terminal_id()).or_else(|| {
                panes.iter().position(|pane| {
                    Some(pane.pane_id) == member.pane_id()
                        && !is_terminal_of_a_member(pane.terminal_id)
                })
            });
            match found {
                Some(index)
                    if Some(panes[index].pane_id) == member.pane_id()
                        && Some(panes[index].terminal_id) == member.terminal_id() =>
                {
                    MemberPaneStatus::Unchanged
                }
                Some(index) => MemberPaneStatus::Changed(index),
                None => MemberPaneStatus::Lost,
            }
        })
        .collect()
}
