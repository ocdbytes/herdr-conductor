//! Rows of the table `member`, and the member that a caller is.

use std::str::FromStr;

use conductor_core::agent::AgentKind;
use conductor_core::id::{IdError, PaneId, SessionId, TerminalId};
use conductor_core::member::{Caller, Context, Member, MemberIds, NewMember};
use conductor_core::time::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, Params, Row, Statement};

/// The `context_at` of a member whose context has not started.
pub(crate) const NOT_STARTED: i64 = 0;

/// The columns that [`read_member`] reads, from the table `member` as `m`.
pub(crate) const MEMBER_COLUMNS: &str =
    "m.id, m.pane_id, m.terminal_id, m.session_id, m.agent, m.joined_at";

/// The member that a caller is, and the context of the caller.
pub(crate) struct Reader {
    pub(crate) member_id: i64,
    pub(crate) bucket_id: i64,
    /// Time at which the conversation of the member started.
    pub(crate) context_at: i64,
    pub(crate) context: Context,
}

/// Returns the member that `caller` is, if it is one.
// ponytail: every `Database` call that takes a `Caller` runs this again, so
// one hook run resolves its caller 2 to 7 times, each in its own
// transaction. Resolve once and give the `Reader` to the calls if a hook
// gets slow, or if it must see one state of the members.
pub(crate) fn member_of(
    connection: &Connection,
    caller: &Caller<'_>,
) -> rusqlite::Result<Option<Reader>> {
    let mut statement = connection.prepare(
        "SELECT id, pane_id, terminal_id, session_id, bucket_id, context_at FROM member
         WHERE session_id = ?1 OR pane_id = ?2
         ORDER BY id",
    )?;
    let params = (
        caller.session_id().map(SessionId::as_str),
        caller.pane_id().map(PaneId::as_str),
    );
    // `rows[i]` has the row ID, the bucket and the context start of
    // `members[i]`.
    let (members, rows): (Vec<MemberIds>, Vec<(i64, i64, i64)>) = statement
        .query_map(params, |row| {
            Ok((member_ids(row, 1)?, (row.get(0)?, row.get(4)?, row.get(5)?)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .unzip();
    let Some(index) = caller.find(&members) else {
        return Ok(None);
    };
    let (member_id, bucket_id, context_at) = rows[index];
    Ok(Some(Reader {
        member_id,
        bucket_id,
        context_at,
        context: caller.context(&members[index]),
    }))
}

/// The members that a query selected: `ids[i]` is the row ID of `members[i]`.
pub(crate) struct MemberRows {
    pub(crate) ids: Vec<i64>,
    pub(crate) members: Vec<MemberIds>,
}

/// Runs `statement`, which must select `id, pane_id, terminal_id, session_id`.
pub(crate) fn read_members(
    statement: &mut Statement<'_>,
    params: impl Params,
) -> rusqlite::Result<MemberRows> {
    let rows = statement.query_map(params, |row| {
        Ok((row.get::<_, i64>(0)?, member_ids(row, 1)?))
    })?;
    let (ids, members) = rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .unzip();
    Ok(MemberRows { ids, members })
}

/// Reads a member from [`MEMBER_COLUMNS`], which start at column `first`.
pub(crate) fn read_member(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<Member>> {
    if row.get::<_, Option<i64>>(first)?.is_none() {
        return Ok(None);
    }
    let ids = member_ids(row, first + 1)?;
    let agent: AgentKind = parsed(row, first + 4)?;
    let joined_at = Timestamp::from_unix_millis(row.get(first + 5)?);
    Ok(Some(Member::new(ids, agent, joined_at)))
}

/// Reads the text in `column` of `row` as a `T`.
pub(crate) fn parsed<T: FromStr>(row: &Row<'_>, column: usize) -> rusqlite::Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    let text: String = row.get(column)?;
    text.parse().map_err(bad_text(column))
}

/// Returns the conversion of `error`, the reason why the text in `column`
/// cannot be read, into the error of SQLite.
pub(crate) fn bad_text<E: std::error::Error + Send + Sync + 'static>(
    column: usize,
) -> impl FnOnce(E) -> rusqlite::Error {
    move |error| rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
}

/// Reads the columns `pane_id, terminal_id, session_id`, which start at
/// column `first`.
fn member_ids(row: &Row<'_>, first: usize) -> rusqlite::Result<MemberIds> {
    Ok(MemberIds::new(
        stored_id(row, first, PaneId::new)?,
        stored_id(row, first + 1, TerminalId::new)?,
        stored_id(row, first + 2, SessionId::new)?,
    ))
}

/// Makes `agent` a member of `bucket_id`. `context_at` is its context start.
pub(crate) fn insert_member(
    connection: &Connection,
    bucket_id: i64,
    agent: &NewMember<'_>,
    now: Timestamp,
    context_at: Option<Timestamp>,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO member (bucket_id, pane_id, terminal_id, session_id, agent, context_at,
                             joined_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            bucket_id,
            agent.pane_id().as_str(),
            agent.terminal_id().as_str(),
            agent.session_id().map(SessionId::as_str),
            agent.kind().as_str(),
            context_at.map_or(NOT_STARTED, Timestamp::as_unix_millis),
            now.as_unix_millis(),
        ),
    )?;
    Ok(())
}

/// Reads the ID in `column` of `row`, or `None` if the column is NULL.
pub(crate) fn stored_id<T>(
    row: &Row<'_>,
    column: usize,
    new: impl FnOnce(String) -> Result<T, IdError>,
) -> rusqlite::Result<Option<T>> {
    row.get::<_, Option<String>>(column)?
        .map(new)
        .transpose()
        .map_err(bad_text(column))
}
