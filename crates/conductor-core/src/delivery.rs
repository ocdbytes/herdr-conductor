//! How an entry reaches an agent.

use std::str::FromStr;

use crate::member::Member;

/// The form in which an entry reached an agent.
///
/// The forms are in order: for an agent that got an entry more than once,
/// the largest form says how it knows the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Form {
    /// Its title line, from a hook or `herdr-conductor get`.
    Title,
    /// The full entry, from the pre-tool hook.
    Pushed,
    /// The full entry, from `herdr-conductor get <id>`.
    Fetched,
}

impl Form {
    /// Every form.
    pub const ALL: [Self; 3] = [Self::Title, Self::Pushed, Self::Fetched];

    /// Returns the name of the form, as it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Pushed => "pushed",
            Self::Fetched => "fetched",
        }
    }
}

/// Reads the name of a form, as it is stored.
impl FromStr for Form {
    type Err = UnknownForm;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|form| form.as_str() == name)
            .ok_or_else(|| UnknownForm(name.to_owned()))
    }
}

/// A member that an entry reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    member: Member,
    form: Form,
}

impl Recipient {
    /// Describes that an entry reached `member`, with `form` as the largest
    /// form in which it did.
    pub fn new(member: Member, form: Form) -> Self {
        Self { member, form }
    }

    /// Returns the member.
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// Returns the largest form in which the entry reached the member.
    pub fn form(&self) -> Form {
        self.form
    }
}

/// Error for a text that is not the name of a [`Form`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown delivery form `{0}`")]
pub struct UnknownForm(String);
