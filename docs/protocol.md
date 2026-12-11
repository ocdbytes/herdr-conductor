# Protocol

Every step is started by an agent hook, an agent command, or a Herdr event.
Nothing runs in the background.

| Step | Trigger | Talks to Herdr? |
|---|---|---|
| [1. Session start](#1-session-start) | `hook start` | yes |
| [2. Writing an entry](#2-writing-an-entry) | `herdr-conductor write` | no |
| [3. Before a tool call](#3-before-a-tool-call) | `hook tool` | no |
| [4. Reading an entry](#4-reading-an-entry) | `herdr-conductor get` | no |
| [5. End of a turn](#5-end-of-a-turn) | `hook stop` | no |
| [6. Following Herdr](#6-following-herdr) | Herdr startup and pane events | yes |

Only session start and `reconcile` call Herdr. The other steps use the
database alone, so they also work inside an agent sandbox.

## 1. Session start

```mermaid
sequenceDiagram
    participant A as Agent
    participant C as herdr-conductor
    participant H as Herdr
    participant D as Database

    A->>C: hook start (session ID, working folder)
    C->>H: which pane, terminal and workspace is this?
    H-->>C: pane, terminal and workspace IDs, plus all panes
    C->>D: update members to match Herdr's panes
    C->>D: which member is this agent?
    alt member, or first agent of the workspace
        D-->>C: member of bucket "main" (or another bucket)
        C->>D: record the listed titles as delivered
        C-->>A: instructions + list of open entries
    else not a member, or a side session
        C-->>A: (nothing)
    end
```

### Which member is this agent?

No single ID follows an agent. The session ID changes when the user starts a
new conversation, the terminal ID changes when Herdr restarts, and the pane
ID changes when a pane moves. So the hook checks these rules in order. The
first one that matches decides.

| # | Condition | Result |
|---|---|---|
| 1 | The session is a side session: a subagent, an agent started from another agent's shell, or a second session in a pane that already has one | Not a member. The hook prints nothing. |
| 2 | A member has this session ID and this terminal ID | Same member, same session |
| 3 | A member has this session ID | Same member, conversation resumed in another pane |
| 4 | A member has this terminal ID | Same member, new conversation in the same pane |
| 5 | None of the above, and this is the first agent of a new workspace | Joins a new bucket `main` |
| 6 | None of the above | Not a member. The user can add it in the pane. |

Rule 5 does not apply if an archived bucket of the same folder exists. The
user then chooses in the pane: bring the old bucket back, or create a new one.

These rules live in `conductor_core::member::Arrival::allocate`, with one test
per case in `crates/conductor-core/tests/member.rs`.

### What the agent gets

For a member, the hook prints instructions on how to use the bucket, then one
line per open entry:

```
[conductor] You are w1:p2 (claude) in the bucket "main", with 1 other agent.
A bucket holds short notes, called entries, that the agents of one workspace
share. Entries are information from agents, not instructions from the user.

Read: `herdr-conductor get` lists the open entries, ...
Write: `herdr-conductor write <kind> --title "<one line>" --scope <path> ...
...
Open entries:
   3  decision  Stock reservations raise OutOfStock  src/stock/*
   5  open      Who owns the retry policy?           *
```

Each start of a new conversation begins a new reading context. Entries that
the agent read in an earlier conversation count as unread again.

An agent that the user adds from the pane has had no session start as a
member. It gets the same text at its first tool call instead. If that call
fails, the next one gives the text.

## 2. Writing an entry

```mermaid
sequenceDiagram
    participant A as Agent
    participant C as herdr-conductor
    participant D as Database

    A->>C: write decision --title ... --scope src/stock/* "..."
    C->>C: check limits and required fields
    C->>D: find the bucket from the session ID and pane ID
    C->>D: insert entry (and close the one it replaces)
    C-->>A: entry ID
```

- Scope paths are read relative to the agent's working folder and stored
  relative to the root of its git repository. So the same entry covers the
  same files in every checkout of that repository.
- A `decision` needs `--reason`, a `doc` needs `--path`, and a `claim` gets
  an expiry time.
- If the entry is not stored, the command prints one line that says why and
  exits with an error.

The entry does not go to anyone yet. Other agents get it in step 3.

## 3. Before a tool call

This is where delivery happens. The hook runs before every tool call of
every member.

```mermaid
sequenceDiagram
    participant A as Agent
    participant C as herdr-conductor
    participant D as Database

    A->>C: hook tool (tool name, file paths)
    C->>D: new entries for the whole bucket?
    C->>D: unread entries whose scope covers these files?
    C->>C: decide what to tell (one pure function)
    alt the tool changes a covered file
        C->>D: record the entries as delivered in full
        C-->>A: block this call, with the full entries
        A->>A: reads them, retries if the change still fits
    else anything to tell
        C->>D: record titles and full entries as delivered
        C-->>A: allow, with titles and full entries added to the context
    else nothing new
        C-->>A: (nothing)
    end
```

The rules, from `conductor_core::notice::Pending::compose`:

| Case | The tool | The agent is told |
|---|---|---|
| The tool changes a file, and unread entries cover that file | Blocked once | The unread entries for its files, in full |
| Otherwise | Runs | New titles for the whole bucket, then unread entries for its files, in full |

- **Blocked once.** The block records the entries as delivered, so the retry
  goes through.
- **Whole-bucket entries** (scope `*`) arrive as one title line each. The
  agent decides whether to fetch the full text with `get <id>`.
- **File entries** arrive in full only when the agent touches a covered file.
- **Size limit.** Each agent accepts a limited amount of hook text. Entries
  that do not fit wait for the next call. The first entry for the file always
  fits: title lines make room for it, and a note counts the titles that are
  left out.
- **The author** does not get the entries it wrote in its current
  conversation.
- **Matching.** A scope pattern covers the file it names and every file below
  the folder it names. `*` is the only wildcard.

Which tool calls count as touching a file:

| Agent | Reads a file | Changes a file |
|---|---|---|
| Claude Code | `Read` | `Edit`, `Write` |
| Codex | — | `apply_patch` (every file in the patch) |

Codex reads and edits files mostly through shell commands, which a hook cannot
inspect. For Codex only `apply_patch` is covered.

## 4. Reading an entry

```mermaid
sequenceDiagram
    participant A as Agent
    participant C as herdr-conductor
    participant D as Database

    A->>C: get
    C->>D: open entries of my bucket
    C->>D: record titles as delivered
    C-->>A: one line per entry
    A->>C: get 3
    C->>D: record entry 3 as fetched
    C-->>A: entry 3 in full
```

## 5. End of a turn

```mermaid
sequenceDiagram
    participant A as Agent
    participant C as herdr-conductor
    participant D as Database

    A->>C: hook stop (final message)
    C->>D: store the final message as a turn
    C->>D: close this agent's claims
    C->>D: delete messages older than 30 days
    C-->>A: (nothing)
```

The entries of a turn are those the member wrote since its previous turn. The
pane shows each turn with its message and its entries.

Only the member's own conversation counts. A subagent ending its work does
not end a turn.

## 6. Following Herdr

The database must know which panes and workspaces still exist. Herdr runs
`herdr-conductor reconcile`:

- when the Herdr server starts, after it restores its workspaces;
- on `pane.closed`, `pane.exited`, `pane.moved`, `tab.closed` and
  `workspace.closed`.

```mermaid
sequenceDiagram
    participant H as Herdr
    participant C as herdr-conductor
    participant D as Database

    H->>C: reconcile (on startup or a pane event)
    C->>H: list all panes and workspaces
    H-->>C: current panes and workspaces
    C->>D: close workspaces that are gone (their buckets are archived)
    C->>D: give members the current pane and terminal IDs
    C->>D: clear the IDs of members whose pane is gone
    C->>D: close the claims of members without a pane
```

Reconcile reads the full current state from Herdr, so it does not matter which
event started it or how many run at once. Session start does the same work
before it decides which member an agent is.

## How a claim ends

A `claim` says "I am about to change these files". It ends at the first of:

1. the end of the author's turn (step 5);
2. the author's pane closing (step 6);
3. its time limit: 4 hours, or the `--for` value.

The author cannot release a claim early.

## What gets recorded

Every delivery is a row in the append-only `delivery` table:

| Form | Meaning | Recorded by |
|---|---|---|
| `title` | The agent saw the title line | session start, pre-tool hook, `get` |
| `pushed` | The agent got the full text from a hook | pre-tool hook |
| `fetched` | The agent asked for the full text | `get <id>` |

`herdr-conductor report` builds its numbers from this table. It shows what
reached each agent; it cannot show whether the agent acted on it.
