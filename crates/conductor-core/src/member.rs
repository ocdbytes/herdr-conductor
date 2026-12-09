//! Members of a bucket, and the rules that tell which member an agent is.
//!
//! No single ID follows an agent. The session ID changes with the conversation,
//! the terminal ID at a restart of Herdr, and the pane ID with the workspace.

use crate::agent::AgentKind;
use crate::hook::Source;
use crate::id::{PaneId, SessionId, TerminalId};
use crate::time::Timestamp;

/// An agent in a pane: a member to be, or a member that returns.
#[derive(Debug, Clone, Copy)]
pub struct NewMember<'a> {
    pane_id: &'a PaneId,
    terminal_id: &'a TerminalId,
    session_id: Option<&'a SessionId>,
    kind: AgentKind,
}

impl<'a> NewMember<'a> {
    /// Describes the agent of kind `kind` that runs in the pane `pane_id`.
    ///
    /// `pane_id` and `terminal_id` are the IDs that Herdr reports for the
    /// pane now, and `session_id` is the agent's own ID of its session, if
    /// it is known.
    pub fn new(
        pane_id: &'a PaneId,
        terminal_id: &'a TerminalId,
        session_id: Option<&'a SessionId>,
        kind: AgentKind,
    ) -> Self {
        Self {
            pane_id,
            terminal_id,
            session_id,
            kind,
        }
    }

    /// Returns Herdr's ID of the agent's pane.
    pub fn pane_id(&self) -> &'a PaneId {
        self.pane_id
    }

    /// Returns Herdr's ID of the terminal in the agent's pane.
    pub fn terminal_id(&self) -> &'a TerminalId {
        self.terminal_id
    }

    /// Returns the agent's own ID of its session, if it is known.
    pub fn session_id(&self) -> Option<&'a SessionId> {
        self.session_id
    }

    /// Returns the kind of the agent.
    pub fn kind(&self) -> AgentKind {
        self.kind
    }
}

/// The IDs that are stored for a member. Each one can be missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberIds {
    pane_id: Option<PaneId>,
    terminal_id: Option<TerminalId>,
    session_id: Option<SessionId>,
}

impl MemberIds {
    /// Describes a member with the IDs that its last session start stored.
    pub fn new(
        pane_id: Option<PaneId>,
        terminal_id: Option<TerminalId>,
        session_id: Option<SessionId>,
    ) -> Self {
        Self {
            pane_id,
            terminal_id,
            session_id,
        }
    }

    /// Returns the stored ID of the member's pane.
    pub fn pane_id(&self) -> Option<&PaneId> {
        self.pane_id.as_ref()
    }

    /// Returns the stored ID of the terminal in the member's pane.
    pub fn terminal_id(&self) -> Option<&TerminalId> {
        self.terminal_id.as_ref()
    }

    /// Returns the stored ID of the member's session.
    pub fn session_id(&self) -> Option<&SessionId> {
        self.session_id.as_ref()
    }
}

/// A member of a bucket, as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    ids: MemberIds,
    kind: AgentKind,
    joined_at: Timestamp,
}

impl Member {
    /// Describes a member with the stored IDs `ids`, whose agent was of the
    /// kind `kind` at its last session start, and which joined its bucket
    /// at `joined_at`.
    pub fn new(ids: MemberIds, kind: AgentKind, joined_at: Timestamp) -> Self {
        Self {
            ids,
            kind,
            joined_at,
        }
    }

    /// Returns the stored IDs of the member. A member without a pane ID has
    /// no pane now: its pane was closed, or another member is in it.
    pub fn ids(&self) -> &MemberIds {
        &self.ids
    }

    /// Returns the kind of the member's agent.
    pub fn kind(&self) -> AgentKind {
        self.kind
    }

    /// Returns the time at which the member joined its bucket.
    pub fn joined_at(&self) -> Timestamp {
        self.joined_at
    }

    /// Returns the pane and the kind of the member, as in `w1:p1 (<kind>)`,
    /// with `no pane` for a member that has none.
    pub fn label(&self) -> String {
        let pane = self.ids.pane_id.as_ref().map_or("no pane", PaneId::as_str);
        format!("{pane} ({})", self.kind)
    }
}

/// The agent that runs a command, as the command knows it from its
/// environment alone: the sandbox of an agent can keep it away from Herdr.
///
/// Either ID can be missing. The pane ID is the one that the pane had when
/// the process started.
#[derive(Debug, Clone, Copy)]
pub struct Caller<'a> {
    session_id: Option<&'a SessionId>,
    pane_id: Option<&'a PaneId>,
    subagent: Option<&'a str>,
}

/// The context of a model that an entry is delivered to. Deliveries are
/// counted for each context on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Context {
    /// The conversation of the member itself. It starts again at every
    /// session start.
    Main,
    /// Another context that works for the member: a subagent, or another
    /// session in its pane. The text is its name among the contexts of the
    /// member.
    Side(String),
}

impl Context {
    /// Returns the name of a side context, and `None` for the conversation
    /// of the member. The database stores a context in this form.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Main => None,
            Self::Side(name) => Some(name),
        }
    }
}

impl<'a> Caller<'a> {
    /// Describes the agent with the session `session_id`, in the pane that
    /// was started as `pane_id`. It is not a subagent.
    pub fn new(session_id: Option<&'a SessionId>, pane_id: Option<&'a PaneId>) -> Self {
        Self {
            session_id,
            pane_id,
            subagent: None,
        }
    }

    /// Sets the ID of the subagent that the caller is, if it is one.
    #[must_use]
    pub fn with_subagent(mut self, agent_id: Option<&'a str>) -> Self {
        self.subagent = agent_id.filter(|id| !id.is_empty());
        self
    }

    /// Returns the context that the caller is, given that it is `member` or
    /// works for it.
    ///
    /// It is [`Context::Main`] unless the caller is a subagent, or its
    /// session differs from the one that is stored for the member.
    pub fn context(&self, member: &MemberIds) -> Context {
        let other_session = self
            .session_id
            .filter(|session| member.session_id().is_some_and(|stored| stored != *session))
            .map(SessionId::as_str);
        match (other_session, self.subagent) {
            (None, None) => Context::Main,
            (Some(session), None) => Context::Side(session.to_owned()),
            (None, Some(agent)) => Context::Side(agent.to_owned()),
            (Some(session), Some(agent)) => Context::Side(format!("{session}/{agent}")),
        }
    }

    /// Returns the session ID of the agent, if the environment has it.
    pub fn session_id(&self) -> Option<&'a SessionId> {
        self.session_id
    }

    /// Returns the pane ID from the environment, if it has one.
    pub fn pane_id(&self) -> Option<&'a PaneId> {
        self.pane_id
    }

    /// Returns the position in `members` of the member that the caller is:
    /// the one with its session ID, or else the one with its pane ID.
    pub fn find(&self, members: &[MemberIds]) -> Option<usize> {
        let with_session = |session| {
            members
                .iter()
                .position(|member| member.session_id() == Some(session))
        };
        let with_pane = |pane| {
            members
                .iter()
                .position(|member| member.pane_id() == Some(pane))
        };
        self.session_id
            .and_then(with_session)
            .or_else(|| self.pane_id.and_then(with_pane))
    }
}

/// The start of an agent session: the agent, and what its hook and Herdr say
/// about the start.
#[derive(Debug, Clone, Copy)]
pub struct Arrival<'a> {
    member: NewMember<'a>,
    source: Source,
    subagent: bool,
    outer_session: Option<&'a SessionId>,
    herdr_session: Option<&'a SessionId>,
}

impl<'a> Arrival<'a> {
    /// Describes a session of `member` that started in the way `source`.
    pub fn new(member: NewMember<'a>, source: Source) -> Self {
        Self {
            member,
            source,
            subagent: false,
            outer_session: None,
            herdr_session: None,
        }
    }

    /// Sets whether the hook ran inside a subagent.
    #[must_use]
    pub fn with_subagent(mut self, subagent: bool) -> Self {
        self.subagent = subagent;
        self
    }

    /// Sets the session that the process of the agent has inherited in its
    /// environment, if it has one.
    #[must_use]
    pub fn with_outer_session(mut self, session: Option<&'a SessionId>) -> Self {
        self.outer_session = session;
        self
    }

    /// Sets the session that Herdr reports for the pane of the agent, if it
    /// reports one. At the start of a session this is the session that the
    /// pane had before.
    #[must_use]
    pub fn with_herdr_session(mut self, session: Option<&'a SessionId>) -> Self {
        self.herdr_session = session;
        self
    }

    /// Returns the agent that starts the session.
    pub fn member(&self) -> &NewMember<'a> {
        &self.member
    }

    /// Tells whether the session is a side session: one that does not belong
    /// to the agent that the user works with in the pane.
    ///
    /// One of three signs is enough: the hook ran inside a subagent, the
    /// process has inherited the session ID of another agent, or Herdr has
    /// another session for the pane and the start does not replace it
    /// ([`Harness::replaces_session`][replaces]).
    ///
    /// [replaces]: crate::agent::Harness::replaces_session
    pub fn is_side_session(&self) -> bool {
        // The last two signs compare sessions, so they need this one.
        let Some(session) = self.member.session_id else {
            return self.subagent;
        };
        let other = |known: Option<&SessionId>| known.is_some_and(|known| known != session);
        self.subagent
            || other(self.outer_session)
            || (other(self.herdr_session)
                && !self.member.kind.harness().replaces_session(self.source))
    }

    /// Decides which of `members` the agent is.
    ///
    /// The IDs of `members` must be current: see
    /// [`locate`](crate::reconcile::locate). The first rule that fits decides:
    ///
    /// | # | Condition | Result |
    /// |---|---|---|
    /// | 1 | The session is a side session | [`Allocation::Side`] |
    /// | 2 | A member has the session ID, and the terminal ID too | [`Identity::SameSession`] |
    /// | 3 | A member has the session ID | [`Identity::Resumed`] |
    /// | 4 | A member has the terminal ID | [`Identity::NewSession`] |
    /// | 5 | Otherwise | [`Allocation::Unknown`] |
    ///
    /// # Examples
    ///
    /// ```
    /// use conductor_core::agent::AgentKind;
    /// use conductor_core::hook::Source;
    /// use conductor_core::id::{PaneId, SessionId, TerminalId};
    /// use conductor_core::member::{Allocation, Arrival, Identity, NewMember, MemberIds};
    ///
    /// // A member joined in the pane `w1:p1`. Its conversation is now
    /// // resumed in another pane.
    /// let session = SessionId::new("session-a")?;
    /// let members = [MemberIds::new(
    ///     Some(PaneId::new("w1:p1")?),
    ///     Some(TerminalId::new("term_1")?),
    ///     Some(session.clone()),
    /// )];
    ///
    /// let pane = PaneId::new("w1:p2")?;
    /// let terminal = TerminalId::new("term_2")?;
    /// let agent = NewMember::new(&pane, &terminal, Some(&session), AgentKind::Claude);
    /// let arrival = Arrival::new(agent, Source::Resume);
    ///
    /// assert_eq!(
    ///     arrival.allocate(&members),
    ///     Allocation::Known {
    ///         index: 0,
    ///         identity: Identity::Resumed
    ///     }
    /// );
    /// # Ok::<(), conductor_core::id::IdError>(())
    /// ```
    pub fn allocate(&self, members: &[MemberIds]) -> Allocation {
        if self.is_side_session() {
            return Allocation::Side;
        }
        let agent = &self.member;
        let has_terminal =
            |member: &MemberIds| member.terminal_id.as_ref() == Some(agent.terminal_id);

        // Two unknown sessions are not the same session.
        let has_session = |member: &MemberIds| {
            agent.session_id.is_some() && member.session_id.as_ref() == agent.session_id
        };
        if let Some(index) = members.iter().position(has_session) {
            let identity = if has_terminal(&members[index]) {
                Identity::SameSession
            } else {
                Identity::Resumed
            };
            Allocation::Known { index, identity }
        } else if let Some(index) = members.iter().position(has_terminal) {
            Allocation::Known {
                index,
                identity: Identity::NewSession,
            }
        } else {
            Allocation::Unknown
        }
    }
}

/// What [`Arrival::allocate`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allocation {
    /// The session is a side session. It changes no member and joins no
    /// bucket.
    Side,
    /// The agent is one of the given members.
    Known {
        /// Position of the member in the slice given to
        /// [`Arrival::allocate`].
        index: usize,
        /// What has changed for the member.
        identity: Identity,
    },
    /// No member is the agent.
    Unknown,
}

/// What has changed for a member that starts a session.
// Not `non_exhaustive`: a new case must break every `match` on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    /// Nothing: the member has the session and the terminal of the agent,
    /// for example after a compaction.
    SameSession,
    /// The terminal: the member has the session of the agent, which the
    /// user has resumed in another pane.
    Resumed,
    /// The session: the member has the terminal of the agent, and the pane
    /// has a new conversation.
    NewSession,
}
