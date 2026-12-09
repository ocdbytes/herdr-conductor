//! Entries: the short notes that the members of a bucket share.

use std::fmt;
use std::fmt::Write as _;
use std::num::ParseIntError;
use std::path::Path;
use std::str::FromStr;

use crate::agent::listed;
use crate::claim::ClaimTime;
use crate::member::Member;
use crate::repository::RepoFile;
use crate::time::Timestamp;

/// The ID of an entry in the database of one Herdr session. An agent names
/// an entry by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntryId(i64);

impl EntryId {
    /// Wraps the row ID that the database has for the entry.
    pub const fn from_row_id(id: i64) -> Self {
        Self(id)
    }

    /// Returns the row ID that the database has for the entry.
    pub const fn as_row_id(self) -> i64 {
        self.0
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for EntryId {
    type Err = ParseIntError;

    /// Reads the ID as an agent types it: a whole number.
    fn from_str(id: &str) -> Result<Self, ParseIntError> {
        id.parse().map(Self)
    }
}

/// What an entry is about. It decides which fields the entry must have and
/// when the entry ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EntryKind {
    /// A choice that other code must follow. It needs the exact contract as
    /// its statement, and a reason.
    Decision,
    /// A fact that is not obvious and took effort to learn.
    Finding,
    /// Files that the author is about to change.
    Claim,
    /// Unfinished work, or a question for another agent.
    Open,
    /// A plan or another document on disk.
    Doc,
}

impl EntryKind {
    /// Every kind.
    pub const ALL: [Self; 5] = [
        Self::Decision,
        Self::Finding,
        Self::Claim,
        Self::Open,
        Self::Doc,
    ];

    /// Returns the name of the kind, as it is stored and as an agent writes
    /// it: `decision`, `finding`, `claim`, `open` or `doc`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Decision => "decision",
            Self::Finding => "finding",
            Self::Claim => "claim",
            Self::Open => "open",
            Self::Doc => "doc",
        }
    }

    /// Returns the place of the kind in a list; a lower number comes first.
    fn rank(self) -> u8 {
        match self {
            Self::Decision => 0,
            Self::Claim => 1,
            Self::Open => 2,
            Self::Finding => 3,
            Self::Doc => 4,
        }
    }
}

impl fmt::Display for EntryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `pad` applies the width of the format, which a table needs.
        f.pad(self.as_str())
    }
}

impl FromStr for EntryKind {
    type Err = UnknownEntryKind;

    fn from_str(name: &str) -> Result<Self, UnknownEntryKind> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == name)
            .ok_or_else(|| UnknownEntryKind(name.to_owned()))
    }
}

/// Error for a name that is not the name of an [`EntryKind`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "unknown entry kind `{0}`; the kinds are {kinds}",
    kinds = listed(&EntryKind::ALL.map(|kind| format!("`{}`", kind.as_str())))
)]
pub struct UnknownEntryKind(String);

/// What an entry applies to: path patterns, or the whole bucket.
///
/// `*` in a pattern stands for any text, also across folders. The pattern `*`
/// alone is the whole bucket.
///
/// # Examples
///
/// ```
/// use conductor_core::entry::{Scope, ScopeError};
///
/// let scope = Scope::new(["src/parser/*", "docs/grammar.md"])?;
/// assert_eq!(scope.patterns(), ["src/parser/*", "docs/grammar.md"]);
/// assert!(!scope.is_whole_bucket());
///
/// assert!(Scope::new(["*"])?.is_whole_bucket());
/// # Ok::<(), ScopeError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    patterns: Vec<String>,
    /// The folder that the patterns are named from.
    root: String,
}

impl Scope {
    /// Most patterns in one scope.
    pub const MAX_PATTERNS: usize = 16;

    /// Longest pattern, in characters.
    pub const MAX_PATTERN_CHARS: usize = 256;

    /// The pattern that stands for the whole bucket.
    pub const WHOLE_BUCKET: &'static str = "*";

    /// The root of the file system. Patterns named from it are full paths.
    const FILE_SYSTEM_ROOT: &'static str = "/";

    /// Checks `patterns` and returns them as a scope, named from the root
    /// of the file system. Spaces around a pattern are removed.
    /// [`Repository::scope`](crate::repository::Repository::scope) makes a
    /// scope that is named from the root of a repository.
    ///
    /// # Errors
    ///
    /// Returns a [`ScopeError`] if there is no pattern or there are more
    /// than [`Scope::MAX_PATTERNS`], if a pattern is empty, longer than
    /// [`Scope::MAX_PATTERN_CHARS`] or has a control character, or if `*`
    /// stands next to other patterns.
    pub fn new<I>(patterns: I) -> Result<Self, ScopeError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let patterns: Vec<String> = patterns
            .into_iter()
            .map(|pattern| pattern.as_ref().trim().to_owned())
            .collect();
        if patterns.is_empty() {
            return Err(ScopeError::Empty);
        }
        if patterns.len() > Self::MAX_PATTERNS {
            return Err(ScopeError::TooManyPatterns);
        }
        for pattern in &patterns {
            if pattern.is_empty() {
                return Err(ScopeError::EmptyPattern);
            }
            if pattern.chars().count() > Self::MAX_PATTERN_CHARS {
                return Err(ScopeError::PatternTooLong);
            }
            if pattern.chars().any(char::is_control) {
                return Err(ScopeError::ControlChar);
            }
        }
        if patterns.len() > 1 && patterns.iter().any(|pattern| pattern == Self::WHOLE_BUCKET) {
            return Err(ScopeError::StarWithPaths);
        }
        Ok(Self {
            patterns,
            root: Self::FILE_SYSTEM_ROOT.to_owned(),
        })
    }

    /// Sets the folder that the patterns are named from.
    #[must_use]
    pub(crate) fn with_root(mut self, root: impl Into<String>) -> Self {
        self.root = root.into();
        self
    }

    /// Returns the folder that the patterns are named from, as an absolute
    /// path. It is stored with the entry: the patterns stay right when the
    /// root of the files changes later.
    pub fn root(&self) -> &str {
        &self.root
    }

    /// Returns the patterns as the text of a JSON array, which is how the
    /// database stores a scope.
    pub fn to_json(&self) -> String {
        // invariant: a list of strings always has a JSON form.
        serde_json::to_string(&self.patterns).expect("a list of strings has a JSON form")
    }

    /// Returns the patterns in the text of a JSON array, as
    /// [`Scope::to_json`] writes it. They are not checked: a stored scope
    /// can be older than a rule ([`Entry`]).
    ///
    /// # Errors
    ///
    /// Returns [`ScopeError::NotJson`] if `json` is not a JSON array of
    /// strings.
    pub fn patterns_from_json(json: &str) -> Result<Vec<String>, ScopeError> {
        serde_json::from_str(json).map_err(|_| ScopeError::NotJson)
    }

    /// Returns the scope that is the whole bucket.
    pub fn whole_bucket() -> Self {
        Self {
            patterns: vec![Self::WHOLE_BUCKET.to_owned()],
            root: Self::FILE_SYSTEM_ROOT.to_owned(),
        }
    }

    /// Tells whether the scope is the whole bucket.
    pub fn is_whole_bucket(&self) -> bool {
        self.patterns == [Self::WHOLE_BUCKET]
    }

    /// Returns the patterns. For the whole bucket this is the single pattern
    /// `*`.
    pub fn patterns(&self) -> &[String] {
        &self.patterns
    }
}

/// The reason a list of patterns was rejected as a [`Scope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ScopeError {
    /// There is no pattern.
    #[error("the scope has no pattern")]
    Empty,
    /// There are more than [`Scope::MAX_PATTERNS`] patterns.
    #[error("the scope has more than {} patterns", Scope::MAX_PATTERNS)]
    TooManyPatterns,
    /// A pattern is empty, or has only spaces.
    #[error("a pattern of the scope is empty")]
    EmptyPattern,
    /// A pattern has more than [`Scope::MAX_PATTERN_CHARS`] characters.
    #[error(
        "a pattern of the scope is longer than {} characters",
        Scope::MAX_PATTERN_CHARS
    )]
    PatternTooLong,
    /// A pattern has a control character, such as a line break.
    #[error("a pattern of the scope has a control character")]
    ControlChar,
    /// `*`, which is the whole bucket, stands next to other patterns.
    #[error("`*` is the whole bucket and cannot stand next to other patterns")]
    StarWithPaths,
    /// A pattern names a path outside the root of the repository.
    #[error("a pattern of the scope is outside the root of the repository")]
    OutsideRoot,
    /// A pattern is not valid UTF-8 once it is joined with its folder.
    #[error("a pattern of the scope is not valid UTF-8")]
    NotUtf8,
    /// The text of a stored scope is not a JSON array of strings.
    #[error("the stored scope is not a JSON array of strings")]
    NotJson,
}

/// An entry that passed the checks and can be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    kind: EntryKind,
    title: String,
    statement: String,
    reason: Option<String>,
    scope: Scope,
    doc_path: Option<String>,
    lifetime: Option<ClaimTime>,
}

impl NewEntry {
    /// Longest title, in characters.
    pub const MAX_TITLE_CHARS: usize = 80;

    /// Longest statement of an entry that is no decision, in characters.
    pub const MAX_STATEMENT_CHARS: usize = 500;

    /// Longest statement of a decision, in characters. It is the exact
    /// contract, which needs more room.
    pub const MAX_DECISION_STATEMENT_CHARS: usize = 1000;

    /// Longest reason, in characters.
    pub const MAX_REASON_CHARS: usize = 200;

    /// Checks the fields of an entry of kind `kind`.
    ///
    /// Spaces around `title`, `statement` and `reason` are removed. The rules:
    ///
    /// | Field | Rule |
    /// |---|---|
    /// | `title` | One line of 1 to [`NewEntry::MAX_TITLE_CHARS`] characters |
    /// | `statement` | 1 to [`NewEntry::MAX_STATEMENT_CHARS`] characters, or up to [`NewEntry::MAX_DECISION_STATEMENT_CHARS`] for a decision; it can have several lines |
    /// | `reason` | One line of 1 to [`NewEntry::MAX_REASON_CHARS`] characters; a decision must have one |
    /// | `scope` | Not the whole bucket for a claim |
    /// | `doc_path` | An absolute path; a `doc` entry must have one, and no other kind can |
    ///
    /// A claim gets the time [`ClaimTime::DEFAULT`]; [`NewEntry::lasting`]
    /// gives it another one.
    ///
    /// # Errors
    ///
    /// Returns the [`EntryError`] of the first rule that the fields break.
    ///
    /// # Examples
    ///
    /// ```
    /// use conductor_core::entry::{EntryError, EntryKind, NewEntry, Scope};
    ///
    /// let entry = NewEntry::new(
    ///     EntryKind::Decision,
    ///     "parse() returns Result",
    ///     "fn parse(s: &str) -> Result<Ast, ParseError>; never panics",
    ///     Scope::new(["src/parser/*"])?,
    ///     Some("callers need the error position"),
    ///     None,
    /// )?;
    /// assert_eq!(entry.title(), "parse() returns Result");
    ///
    /// // A decision without a reason is not accepted.
    /// let no_reason = NewEntry::new(
    ///     EntryKind::Decision,
    ///     "parse() returns Result",
    ///     "fn parse(s: &str) -> Result<Ast, ParseError>",
    ///     Scope::whole_bucket(),
    ///     None,
    ///     None,
    /// );
    /// assert_eq!(no_reason, Err(EntryError::MissingReason));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(
        kind: EntryKind,
        title: &str,
        statement: &str,
        scope: Scope,
        reason: Option<&str>,
        doc_path: Option<&Path>,
    ) -> Result<Self, EntryError> {
        let title = line(Field::Title, title, Self::MAX_TITLE_CHARS)?;

        let max_statement = if kind == EntryKind::Decision {
            Self::MAX_DECISION_STATEMENT_CHARS
        } else {
            Self::MAX_STATEMENT_CHARS
        };
        let statement = text(Field::Statement, statement, max_statement)?;
        if statement
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
        {
            return Err(EntryError::ControlChar(Field::Statement));
        }

        let reason = reason
            .map(|reason| line(Field::Reason, reason, Self::MAX_REASON_CHARS))
            .transpose()?;
        if kind == EntryKind::Decision && reason.is_none() {
            return Err(EntryError::MissingReason);
        }

        if kind == EntryKind::Claim && scope.is_whole_bucket() {
            return Err(EntryError::ClaimOfWholeBucket);
        }

        let doc_path = match (kind, doc_path) {
            (EntryKind::Doc, None) => return Err(EntryError::MissingDocPath),
            (EntryKind::Doc, Some(path)) => {
                if !path.is_absolute() {
                    return Err(EntryError::DocPathNotAbsolute);
                }
                Some(path.to_str().ok_or(EntryError::DocPathNotUtf8)?.to_owned())
            }
            (_, Some(_)) => return Err(EntryError::DocPathNotAllowed),
            (_, None) => None,
        };

        Ok(Self {
            kind,
            title,
            statement,
            reason,
            scope,
            doc_path,
            lifetime: (kind == EntryKind::Claim).then_some(ClaimTime::DEFAULT),
        })
    }

    /// Sets the time after which the claim is not live any more.
    ///
    /// # Errors
    ///
    /// Returns [`EntryError::TimeNotAllowed`] if the entry is no claim.
    pub fn lasting(mut self, time: ClaimTime) -> Result<Self, EntryError> {
        if self.kind != EntryKind::Claim {
            return Err(EntryError::TimeNotAllowed);
        }
        self.lifetime = Some(time);
        Ok(self)
    }

    /// Returns the time after which the entry is not live any more. Only a
    /// claim has one.
    pub fn lifetime(&self) -> Option<ClaimTime> {
        self.lifetime
    }

    /// Returns the kind of the entry.
    pub fn kind(&self) -> EntryKind {
        self.kind
    }

    /// Returns the title: one line that tells what the entry is about.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the statement: the content of the entry.
    pub fn statement(&self) -> &str {
        &self.statement
    }

    /// Returns the reason, if the entry has one. A decision always has one.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Returns what the entry applies to.
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// Returns the absolute path of the document. A `doc` entry has one, and
    /// no other kind has.
    pub fn doc_path(&self) -> Option<&str> {
        self.doc_path.as_deref()
    }
}

/// An entry as it is stored. Unlike [`NewEntry`], it is not checked: the
/// rules can change after an entry was stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    id: EntryId,
    kind: EntryKind,
    title: String,
    statement: String,
    reason: Option<String>,
    scope: Vec<String>,
    /// The folder that the patterns of the scope are named from.
    root: String,
    doc_path: Option<String>,
    author: Option<Member>,
    created_at: Timestamp,
    replaced_by: Option<EntryId>,
    is_closed: bool,
}

impl Entry {
    /// Describes the stored entry `id`, written at the time `created_at`. It
    /// is open, and it has no reason, no document and no author.
    pub fn new(
        id: EntryId,
        kind: EntryKind,
        title: impl Into<String>,
        statement: impl Into<String>,
        scope: Vec<String>,
        created_at: Timestamp,
    ) -> Self {
        Self {
            id,
            kind,
            title: title.into(),
            statement: statement.into(),
            reason: None,
            scope,
            root: Scope::FILE_SYSTEM_ROOT.to_owned(),
            doc_path: None,
            author: None,
            created_at,
            replaced_by: None,
            is_closed: false,
        }
    }

    /// Sets the member that wrote the entry.
    #[must_use]
    pub fn with_author(mut self, author: Member) -> Self {
        self.author = Some(author);
        self
    }

    /// Sets the reason.
    #[must_use]
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    /// Sets the absolute path of the document.
    #[must_use]
    pub fn with_doc_path(mut self, path: impl Into<String>) -> Self {
        self.doc_path = Some(path.into());
        self
    }

    /// Marks the entry as closed. `replaced_by` is the entry that corrects
    /// it, if one does.
    #[must_use]
    pub fn closed(mut self, replaced_by: Option<EntryId>) -> Self {
        self.is_closed = true;
        self.replaced_by = replaced_by;
        self
    }

    /// Returns the ID of the entry.
    pub fn id(&self) -> EntryId {
        self.id
    }

    /// Returns the kind of the entry.
    pub fn kind(&self) -> EntryKind {
        self.kind
    }

    /// Returns the title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the statement.
    pub fn statement(&self) -> &str {
        &self.statement
    }

    /// Returns the reason, if the entry has one.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Returns the patterns that the entry applies to. The single pattern
    /// `*` is the whole bucket.
    pub fn scope(&self) -> &[String] {
        &self.scope
    }

    /// Returns the absolute path of the document of a `doc` entry.
    pub fn doc_path(&self) -> Option<&str> {
        self.doc_path.as_deref()
    }

    /// Returns the member that wrote the entry, as it is stored now. An
    /// entry that the user wrote has none.
    pub fn author(&self) -> Option<&Member> {
        self.author.as_ref()
    }

    /// Sets the folder that the patterns of the scope are named from, as
    /// an absolute path. Without it, that folder is the root of the file
    /// system.
    #[must_use]
    pub fn with_root(mut self, root: impl Into<String>) -> Self {
        self.root = root.into();
        self
    }

    /// Returns the folder that the patterns of the scope are named from.
    pub fn root(&self) -> &str {
        &self.root
    }

    /// Tells whether the scope of the entry covers `file`.
    ///
    /// A pattern covers the file that it names, and every file below the
    /// folder that it names. Only `*` is special. An entry for the whole
    /// bucket covers no file.
    ///
    /// A pattern is compared with the name of the file from the root of the
    /// file's repository, which is the same in every checkout. It is also
    /// compared, from the root of the entry, with the full path of the
    /// file. So an entry still covers its files when their root changes,
    /// for example when the project becomes a repository.
    pub fn covers(&self, file: &RepoFile) -> bool {
        let root = self.root.trim_end_matches('/');
        self.scope.iter().any(|pattern| {
            pattern != Scope::WHOLE_BUCKET
                && (pattern_covers(pattern, file.as_str())
                    || pattern_covers(&format!("{root}/{pattern}"), file.full_path()))
        })
    }

    /// Tells whether the entry is for the whole bucket.
    pub fn is_for_whole_bucket(&self) -> bool {
        self.scope
            .iter()
            .any(|pattern| pattern == Scope::WHOLE_BUCKET)
    }

    /// Returns the entry in full, as an agent reads it: a line with its ID
    /// and its kind, one labelled line for each other field, then an empty
    /// line and the statement.
    pub fn full_text(&self) -> String {
        let mut text = format!(
            "entry {}: {}\ntitle: {}\nscope: {}\n",
            self.id,
            self.kind,
            self.title,
            self.scope.join(", ")
        );
        // Writing to a `String` cannot fail.
        if let Some(reason) = &self.reason {
            let _ = writeln!(text, "reason: {reason}");
        }
        if let Some(path) = &self.doc_path {
            let _ = writeln!(text, "document: {path}");
        }
        let _ = writeln!(text, "by: {}", self.author_label());
        if self.is_closed {
            let _ = match self.replaced_by {
                Some(newer) => writeln!(text, "status: closed, replaced by entry {newer}"),
                None => writeln!(text, "status: closed"),
            };
        }
        let _ = writeln!(text, "\n{}", self.statement);
        text
    }

    /// Returns who wrote the entry: [`Member::label`], or `the user`.
    pub fn author_label(&self) -> String {
        self.author
            .as_ref()
            .map_or_else(|| "the user".to_owned(), Member::label)
    }

    /// Returns the time at which the entry was written.
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }

    /// Tells whether the entry is closed. Agents do not act on a closed
    /// entry.
    pub fn is_closed(&self) -> bool {
        self.is_closed
    }

    /// Returns the entry that corrects this one, if it was replaced.
    pub fn replaced_by(&self) -> Option<EntryId> {
        self.replaced_by
    }
}

/// Tells whether `pattern` names `path`, or a folder that `path` is below.
fn pattern_covers(pattern: &str, path: &str) -> bool {
    let folder = pattern.trim_end_matches('/');
    matches_pattern(pattern, path) || matches_pattern(&format!("{folder}/*"), path)
}

/// Tells whether `text` is `pattern`, in which each `*` stands for any text.
fn matches_pattern(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    // invariant: `split` gives one part or more.
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let Some(last) = parts.next_back() else {
        // No `*`: the pattern is the text.
        return rest.is_empty();
    };
    // The first match of a part leaves the most text for the parts after it.
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// Returns one line for each of `entries`: its ID, its kind, its title and
/// its scope. The titles are padded so that the scopes start in one column.
///
/// ```text
///   12  decision  parse() returns Result         src/parser/*
///   14  finding   integration tests need a flag  *
/// ```
pub fn title_lines(entries: &[Entry]) -> Vec<String> {
    let titles = entries.iter().map(|entry| entry.title.chars().count());
    let width = titles.max().unwrap_or(0);
    entries
        .iter()
        .map(|entry| {
            format!(
                "{:>4}  {:<8}  {:<width$}  {}",
                entry.id,
                entry.kind,
                entry.title,
                entry.scope.join(", ")
            )
        })
        .collect()
}

/// Puts `entries` into the order in which a list shows them: decisions,
/// claims, open points, findings, documents; and inside one kind the newest
/// first.
///
/// An agent can cut a long list at its end, so the end has what binds the
/// reader least.
pub fn sort_for_list(entries: &mut [Entry]) {
    entries.sort_by_key(|entry| (entry.kind.rank(), std::cmp::Reverse(entry.id.as_row_id())));
}

/// Returns `value` trimmed, if it then has 1 to `max` characters.
fn text(field: Field, value: &str, max: usize) -> Result<String, EntryError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(EntryError::Empty(field));
    }
    if value.chars().count() > max {
        return Err(EntryError::TooLong { field, max });
    }
    Ok(value.to_owned())
}

/// Checks a field of one line: as [`text`], and refuses control characters.
fn line(field: Field, value: &str, max: usize) -> Result<String, EntryError> {
    let value = text(field, value, max)?;
    if value.chars().any(char::is_control) {
        return Err(EntryError::ControlChar(field));
    }
    Ok(value)
}

/// A text field of an entry, for the errors that name one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Field {
    /// The title.
    Title,
    /// The statement.
    Statement,
    /// The reason.
    Reason,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Title => "title",
            Self::Statement => "statement",
            Self::Reason => "reason",
        })
    }
}

/// The reason the fields were rejected as an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EntryError {
    /// The field is empty, or has only spaces.
    #[error("the {0} is empty")]
    Empty(Field),
    /// The field has more than `max` characters.
    #[error("the {field} is longer than {max} characters")]
    TooLong {
        /// The field that is too long.
        field: Field,
        /// The most characters that the field can have.
        max: usize,
    },
    /// The field has a control character that it cannot have. Only the
    /// statement can have line breaks and tabs.
    #[error("the {0} {rule}", rule = if *.0 == Field::Statement {
        "has a control character other than a line break or a tab"
    } else {
        "must be one line without control characters"
    })]
    ControlChar(Field),
    /// A decision has no reason.
    #[error("a decision needs a reason")]
    MissingReason,
    /// The scope of a claim is the whole bucket.
    #[error("a claim needs paths as its scope, not the whole bucket")]
    ClaimOfWholeBucket,
    /// A `doc` entry has no path of its document.
    #[error("a doc entry needs the path of its document")]
    MissingDocPath,
    /// An entry that is no `doc` entry has a document path.
    #[error("only a doc entry can have a document path")]
    DocPathNotAllowed,
    /// The document path is not absolute.
    #[error("the document path is not absolute")]
    DocPathNotAbsolute,
    /// The document path is not valid UTF-8.
    #[error("the document path is not valid UTF-8")]
    DocPathNotUtf8,
    /// An entry that is no claim has a time after which it ends.
    #[error("only a claim can have a time")]
    TimeNotAllowed,
}
