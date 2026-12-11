# Components

herdr-conductor has two programs, one SQLite database per Herdr session, and
a Herdr plugin manifest that connects them to Herdr.

```mermaid
flowchart LR
    agent["Agent<br/>Claude Code or Codex"]
    cli["herdr-conductor<br/>(hooks and commands)"]
    tui["herdr-conductor-tui<br/>(UI pane)"]
    herdr["Herdr server"]
    db[("SQLite database<br/>one per Herdr session")]

    agent -- "hooks: start, tool, stop" --> cli
    agent -- "get, write" --> cli
    herdr -- "startup and pane events:<br/>reconcile, refresh" --> cli
    cli -- "socket API" --> herdr
    tui -- "socket API" --> herdr
    cli --> db
    tui --> db
```

## Runtime pieces

### `herdr-conductor`

One program with several commands. Each run does one job and exits.

| Command | Run by | What it does |
|---|---|---|
| `hook start` | the agent, at session start | Finds or creates the agent's membership and prints the bucket's instructions and entry list |
| `hook tool` | the agent, before every tool call | Prints new entry titles and unread entries for the files of the call. Can block an edit once. |
| `hook stop` | the agent, at the end of a turn | Stores the final message and ends the agent's claims |
| `get`, `write` | the agent, from its shell | Reads or writes entries in the agent's bucket |
| `reconcile` | Herdr, at startup and when a pane, tab or workspace closes or a pane moves | Updates stored workspaces and members to match what Herdr has now |
| `refresh` | Herdr, at startup | Replaces the installed copy in `~/.local/bin` if this build is different |
| `install`, `uninstall` | you | Adds or removes the agent hooks and the key of the pane |
| `report` | you | Prints delivery numbers for each bucket |

The agent passes its hook input as JSON on standard input. A hook always
exits with code 0, so a failure never blocks the agent; errors go to a log
file.

`get` and `write` find the caller's bucket from environment variables only
(the agent's session ID and `HERDR_PANE_ID`). They do not call Herdr,
because an agent sandbox can block the Herdr socket.

### `herdr-conductor-tui`

The UI pane, built with [ratatui](https://ratatui.rs). Once per second it
reads the database and asks Herdr for the agents and panes, then redraws. All changes from the user
go through it: creating buckets, adding agents, writing `doc` entries,
deleting turn messages. `herdr-conductor-tui toggle` opens or closes the pane.

### The database

One SQLite file per Herdr session, because Herdr IDs such as `w1` are only
unique inside one session. All SQL lives in `conductor-db`. The schema is in
[`crates/conductor-db/schema.sql`](../crates/conductor-db/schema.sql) and is
frozen at version 1.

```mermaid
erDiagram
    workspace ||--o{ bucket : has
    bucket ||--o{ member : has
    bucket ||--o{ entry : holds
    member ||--o{ entry : writes
    member ||--o{ turn : ends
    member ||--o{ delivery : receives
    entry ||--o{ delivery : "is sent as"
```

| Table | One row is | Notes |
|---|---|---|
| `workspace` | a Herdr workspace that the plugin has seen | Closed workspaces stay, so their buckets can be archived and brought back |
| `bucket` | a named list of entries | Belongs to one workspace |
| `member` | an agent in a bucket | Stores the pane ID, terminal ID and session ID last seen. A member is never deleted and never changes bucket. |
| `entry` | one entry of shared context | Content cannot change (a trigger blocks it). `replaces` closes the old entry. |
| `turn` | the final message of one turn | The message is removed after 30 days; the row stays |
| `delivery` | one entry reaching one member | Append-only. Form is `title`, `pushed` (full text from a hook) or `fetched` (full text from `get`) |

The view `live_entry` holds the entries that still count: not closed, and
for a claim, not expired.

### The plugin manifest

[`herdr-plugin.toml`](../herdr-plugin.toml) tells Herdr to:

- run [`scripts/build.sh`](../scripts/build.sh) at `herdr plugin install` and
  at every update, to download or build the two programs;
- run `reconcile` and `refresh` when the server starts;
- run `reconcile` on `pane.closed`, `pane.exited`, `pane.moved`, `tab.closed`
  and `workspace.closed`;
- offer the UI pane and a `toggle` action.

### Releases

[`release.yml`](../.github/workflows/release.yml) runs when a tag
`v<version>` is pushed. It builds the two programs on four hosted runners
(macOS and Linux, arm64 and x86_64), packs each pair as
`herdr-conductor-<version>-<target>.tar.gz` with a `.sha256` file, and
publishes them as a GitHub release. Then it runs `scripts/build.sh` on each
runner to check that the download works. A manual run of the workflow builds
and packs only.

To release, set the version in `Cargo.toml` and in `herdr-plugin.toml`, push
the commit, then push the tag:

```sh
git tag v0.0.2
git push origin v0.0.2
```

`herdr plugin install` takes the newest commit of the main branch, and the
script takes the programs of the release that the manifest of that commit
names. So the programs can be older than the source until the next version
is released. A change of the manifest that needs new programs must come with
a new version.

## Crates

```mermaid
flowchart BT
    core["conductor-core<br/>types and rules, no I/O"]
    db["conductor-db<br/>SQLite"]
    herdr["conductor-herdr<br/>Herdr socket client"]
    cli["conductor-cli<br/>herdr-conductor"]
    tui["conductor-tui<br/>herdr-conductor-tui"]

    db --> core
    herdr --> core
    cli --> db
    cli --> herdr
    tui --> db
    tui --> herdr
```

`conductor-core` depends on no other crate of the workspace. `conductor-db`
and `conductor-herdr` depend on core and not on each other. Each kind of I/O
has its own crate.

| Crate | Purpose | Main modules |
|---|---|---|
| `conductor-core` | Domain types and all decision rules. No I/O, no environment. | `entry`, `bucket`, `member` (which member an agent is), `reconcile`, `briefing` (session-start text), `notice` (pre-tool text), `claim`, `report`, `agent` (per-agent code) |
| `conductor-db` | Storage. All SQL. | One module per table or topic: `workspace`, `bucket`, `member`, `session`, `entry`, `delivery`, `turn`, `claim`, `report` |
| `conductor-herdr` | Client for the Herdr socket API | `Client` trait and `SocketClient`. One connection per request. |
| `conductor-cli` | The `herdr-conductor` program | `hook`, `get`, `write`, `reconcile`, `install` |
| `conductor-tui` | The `herdr-conductor-tui` program | `app` (state and keys), `ui` (drawing), `contents` (what it reads), `actions` (what keys change) |
| `conductor-fixtures` | Test support, dev-dependency only | `TempDatabase`, `MockClient` and `MockSocket` for Herdr |
| `conductor-benchmark-harness` | The `herdr-conductor-benchmark` program. Not part of the plugin. | [benchmark.md](benchmark.md) |

### Per-agent code

Everything that differs between Claude Code and Codex is behind the sealed
trait `Harness` in `conductor_core::agent`, with one module per agent:
`agent/claude.rs` and `agent/codex.rs`. A harness knows:

- how to parse the agent's hook input (tool names, file paths, session ID);
- how to format the hook output that the agent reads;
- the most text the agent accepts from one hook;
- which environment variable holds the agent's session ID;
- where its settings live, and how `install` edits them.

Shared code takes `&dyn Harness` and never names an agent. Behaviour that is
the same for every agent is a default method of the trait. To add an agent,
add a module and a variant of `AgentKind`.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

Tests live in each crate's `tests/` folder. Rules in `conductor-core` have one
test per case. Code that calls Herdr is tested against `MockClient`.
