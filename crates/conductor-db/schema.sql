-- herdr-conductor schema, version 1. Frozen on 2026-12-09: a change needs a
-- new version and an upgrade of the files that have this one.
--
-- One database file per Herdr session, because Herdr IDs such as "w1" are
-- unique only inside one session. Times are Unix milliseconds. The only row
-- that is ever deleted is a bucket that has no member and no entry.
--
-- `Database::open` runs this file once and stores the version in
-- `user_version`. No PRAGMA statements: `open` sets them.

-- A Herdr workspace that the plugin has seen. Herdr can give "w<N>" to a new
-- workspace after a close; `id` is never reused.
CREATE TABLE workspace (
  id        INTEGER PRIMARY KEY AUTOINCREMENT,
  herdr_id  TEXT,              -- "w1" while open, NULL once closed
  folder    TEXT NOT NULL,     -- worktree path, else a working directory in the workspace
  label     TEXT NOT NULL,     -- display name, never a key
  opened_at INTEGER NOT NULL,
  closed_at INTEGER,
  CHECK ((herdr_id IS NULL) = (closed_at IS NOT NULL))
) STRICT;

CREATE UNIQUE INDEX workspace_open ON workspace (herdr_id)
  WHERE herdr_id IS NOT NULL;

-- A named set of entries. It is archived while its workspace is closed. The
-- user can move an archived one to an open workspace in the same folder, or
-- dismiss it: it is then not offered again.
CREATE TABLE bucket (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  workspace_id INTEGER NOT NULL REFERENCES workspace (id),
  name         TEXT NOT NULL,
  created_at   INTEGER NOT NULL,
  dismissed_at INTEGER,         -- set when the user dismissed the archived bucket
  UNIQUE (workspace_id, name)
) STRICT;

-- An agent that belongs to a bucket. One pane holds one member.
CREATE TABLE member (
  id          INTEGER PRIMARY KEY,
  bucket_id   INTEGER NOT NULL REFERENCES bucket (id),
  pane_id     TEXT,            -- Herdr's pane ID; NULL while the member has no pane
  terminal_id TEXT,            -- Herdr's terminal ID; new after a server restart; NULL with pane_id
  session_id  TEXT,            -- the agent's session ID, last value seen
  agent       TEXT NOT NULL,   -- agent kind, last value seen
  context_at  INTEGER NOT NULL DEFAULT 0,  -- start of the member's conversation; 0 = not started
  joined_at   INTEGER NOT NULL
) STRICT;

CREATE UNIQUE INDEX member_pane ON member (pane_id) WHERE pane_id IS NOT NULL;
CREATE INDEX member_session ON member (session_id);

-- A member cannot change its bucket or be removed.
CREATE TRIGGER member_bucket_fixed BEFORE UPDATE OF bucket_id ON member
BEGIN
  SELECT RAISE(ABORT, 'a member cannot change bucket');
END;

CREATE TRIGGER member_no_delete BEFORE DELETE ON member
BEGIN
  SELECT RAISE(ABORT, 'a member cannot be removed');
END;

-- The final message of one turn of a member, as the agent wrote it. No
-- column links an entry to a turn: the entries of a turn are those that the
-- member wrote after its turn before. So a row stays when its message is
-- removed, by the user or because of its age.
CREATE TABLE turn (
  id         INTEGER PRIMARY KEY,
  member_id  INTEGER NOT NULL REFERENCES member (id),
  message    TEXT,            -- '' if the agent gave none; NULL once it was removed
  ended_at   INTEGER NOT NULL
) STRICT;

CREATE INDEX turn_member ON turn (member_id, ended_at);

-- One note. Its content never changes; a correction is a new entry with
-- `replaces`, which closes the old one.
CREATE TABLE entry (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  bucket_id  INTEGER NOT NULL REFERENCES bucket (id),
  member_id  INTEGER REFERENCES member (id),  -- author; NULL = the user
  kind       TEXT NOT NULL
             CHECK (kind IN ('decision', 'finding', 'claim', 'open', 'doc')),
  title      TEXT NOT NULL CHECK (length(title) > 0),
  statement  TEXT NOT NULL CHECK (length(statement) > 0),
  reason     TEXT,
  scope      TEXT NOT NULL    -- JSON array of path patterns, or ["*"] for the whole bucket
             CHECK (json_valid(scope) AND json_type(scope) = 'array'
                    AND json_array_length(scope) > 0),
  root       TEXT NOT NULL DEFAULT '/',  -- folder that the scope is named from
  doc_path   TEXT,            -- absolute path, for kind 'doc'
  replaces   INTEGER REFERENCES entry (id),
  created_at INTEGER NOT NULL,
  closed_at  INTEGER,         -- replaced, released or resolved
  expires_at INTEGER,         -- for kind 'claim': not live from this time on
  -- A CHECK passes on NULL, so NULL is tested explicitly.
  CHECK (kind <> 'decision' OR (reason IS NOT NULL AND length(reason) > 0)),
  CHECK ((kind = 'doc') = (doc_path IS NOT NULL)),
  CHECK ((kind = 'claim') = (expires_at IS NOT NULL))
) STRICT;

CREATE INDEX entry_bucket ON entry (bucket_id, closed_at);

-- An entry can replace only an entry of its own bucket.
CREATE TRIGGER entry_same_bucket BEFORE INSERT ON entry
WHEN NEW.replaces IS NOT NULL
BEGIN
  SELECT RAISE(ABORT, 'replaced entry is not in this bucket')
  WHERE NOT EXISTS (SELECT 1 FROM entry
                    WHERE id = NEW.replaces AND bucket_id = NEW.bucket_id);
END;

CREATE TRIGGER entry_replace AFTER INSERT ON entry
WHEN NEW.replaces IS NOT NULL
BEGIN
  UPDATE entry SET closed_at = NEW.created_at
  WHERE id = NEW.replaces AND closed_at IS NULL;
END;

CREATE TRIGGER entry_immutable
BEFORE UPDATE OF bucket_id, member_id, kind, title, statement, reason, scope,
                 root, doc_path, replaces, created_at, expires_at ON entry
BEGIN
  SELECT RAISE(ABORT, 'entry content cannot change; write a replacement');
END;

-- Entries that agents still act on: not closed, and a claim not past its
-- time. The only place that reads the clock.
CREATE VIEW live_entry AS
SELECT * FROM entry
WHERE closed_at IS NULL
  AND (expires_at IS NULL OR expires_at > unixepoch() * 1000);

-- Append-only log of what reached which agent.
--   title   = its title line, from a hook or `herdr-conductor get`
--   pushed  = the full entry, from the pre-tool hook
--   fetched = the full entry, from `herdr-conductor get <id>`
-- `context` is NULL for the member's own conversation, which starts again at
-- `member.context_at`. Else it names a subagent, or another session that
-- works for the member.
CREATE TABLE delivery (
  member_id INTEGER NOT NULL REFERENCES member (id),
  entry_id  INTEGER NOT NULL REFERENCES entry (id),
  form      TEXT NOT NULL CHECK (form IN ('title', 'pushed', 'fetched')),
  at        INTEGER NOT NULL,
  context   TEXT
) STRICT;

CREATE INDEX delivery_member ON delivery (member_id, entry_id, at);

CREATE TRIGGER delivery_no_update BEFORE UPDATE ON delivery
BEGIN
  SELECT RAISE(ABORT, 'delivery is append-only');
END;

CREATE TRIGGER delivery_no_delete BEFORE DELETE ON delivery
BEGIN
  SELECT RAISE(ABORT, 'delivery is append-only');
END;
