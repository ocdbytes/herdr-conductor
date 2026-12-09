# Probes

> **Agent-generated file, not for human reading.** A coding agent wrote these
> notes while it checked Herdr, Claude Code and Codex. Code comments cite its
> sections by number. For human docs, start at [README.md](README.md).

Checks of the facts that the design depends on, run against live tools on
2026-12-07. No product code depends on this file; it records what was observed
and what it changes in the plan.

| Tool | Version |
|---|---|
| Herdr | 0.9.5 |
| Claude Code | 2.1.337 |
| Codex CLI | 0.167.0 |
| OS | macOS (Darwin 27) |

The command of this project was named `conductor` when sections 1 to 21 were
written. It is `herdr-conductor` since 2026-12-09; the sections keep the name
that was run. In the same way the program of the UI pane was named
`conductor-tui` when sections 1 to 30 were written; it is
`herdr-conductor-tui` since section 31, and it sets that name as the title of
its terminal.

## Method

- A separate headless Herdr session (`herdr --session conductor-probe server`)
  with one workspace and three panes. No other Herdr session was touched. The
  session was stopped and deleted afterwards.
- A test project with a logging hook for `SessionStart`, `PreToolUse` and
  `Stop`. The hook wrote its input and its `HERDR_*` environment to a file and
  returned JSON with `hookSpecificOutput.additionalContext`.
- Claude Code ran interactively with the hook in the project's
  `.claude/settings.json`, with no `matcher` field.
- Codex ran in two ways: `codex exec -s workspace-write` with the hook passed
  through `-c hooks.<Event>=[...]`, and interactively for the session ID and
  restart checks.
- Panes and agents were driven with `herdr pane ...` and `herdr agent ...`.

## Results

| # | Question | Result |
|---|---|---|
| 1 | Does the Codex shell tool see `HERDR_PANE_ID`? | Yes. It sees every `HERDR_*` variable and `CODEX_THREAD_ID` |
| 2 | Do Codex hooks see the pane environment? | Yes, but only when the hooks are trusted (finding B) |
| 3 | After a server restart: pane ID, terminal ID, session ID? | Pane ID kept, terminal ID new, session ID kept, for both agents |
| 4 | Session ID on `/clear` and on a new conversation? | New session ID in both agents |
| 5 | Does JSON `additionalContext` from a Claude Code pre-tool hook reach the model? Does an entry without `matcher` run for every tool? | Yes and yes. The model receives it together with the tool result (finding C) |
| 6 | Moved pane: which pane ID does the hook see? | The old one. Herdr reports the new one and resolves the old one |
| 7 | Is `HERDR_SESSION` set in hooks, plugin commands and plugin panes? | Set in pane shells, hooks, tool shells, plugin panes and plugin actions of a named session |

### 1 and 2: Codex environment

Shell tool, inside the `workspace-write` sandbox:

```text
CODEX_THREAD_ID=01a24db5-9bf8-7dc1-b3d5-1bc26789361e
HERDR_BIN_PATH=/opt/homebrew/bin/herdr
HERDR_ENV=1
HERDR_PANE_ID=w1:p2
HERDR_SESSION=conductor-probe
HERDR_SOCKET_PATH=/Users/<user>/.config/herdr/sessions/conductor-probe/herdr.sock
HERDR_TAB_ID=w1:t1
HERDR_WORKSPACE_ID=w1
```

Hooks see the same `HERDR_*` values. `CODEX_THREAD_ID` is not set for hooks; the
hook input carries `session_id` instead, and the two values are equal.

### 3: Server restart

| | Before | After |
|---|---|---|
| Claude Code pane | `w1:p1`, `term_661ff867bf4b71` | `w1:p1`, `term_661ff9ef1a9c41` |
| Codex pane | `w1:p3`, `term_661ff867c80843` | `w1:p3`, `term_661ff9ef1b5323` |
| Claude Code session | `71d8c204-…` | `71d8c204-…` (`SessionStart` with `source: "resume"`) |
| Codex session | `01a24db9-…` | `01a24db9-…` (`CODEX_THREAD_ID` after Herdr resumed it) |

Herdr resumed both agents by itself. The agent names given with
`herdr agent start` were also kept.

### 4: New conversation

- Claude Code `/clear`: `SessionStart` with `source: "clear"` and a new
  `session_id`. Herdr's `agent.list` showed the new value. Pane ID and terminal
  ID did not change.
- Codex `/new`: `CODEX_THREAD_ID` changed from `01a24db9-…` to `01a24dbb-…`.
- A fresh launch gives `source: "startup"` and a new ID.

In both agents, the `session_id` in the hook input is the value that Herdr
reports as `agent_session.value`.

### 5: Hook output

Both agents received the context from JSON output:

```json
{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"..."}}
```

- Claude Code: `SessionStart` and `PreToolUse` context both reached the model.
  The pre-tool hook ran for `Bash`, `Read` and `Edit`.
- Codex (`codex exec`): `SessionStart` and `PreToolUse` context both reached
  the model. It answered two questions that only the hook text could answer.

### 6: Moved pane

After `herdr pane move w1:p1 --new-workspace`:

| Source | Pane ID | Workspace ID | Terminal ID |
|---|---|---|---|
| Herdr `agent.list` | `w2:p1` | `w2` | unchanged |
| Environment of the agent's hooks and tool shell | `w1:p1` | `w1` | |
| `pane.get` with the old ID `w1:p1` | returns `w2:p1` | `w2` | unchanged |

The environment of a moved pane is stale for both the pane ID and the
workspace ID. `pane.get` with the old ID returns the current values.

### 7: `HERDR_SESSION`

- Set to the session name in pane shells, Claude Code hooks, the Claude Code
  Bash tool, Codex hooks and the Codex shell tool.
- Herdr does not inject it per pane. `herdr --session <name>` sets it in the
  server's own environment (`src/session.rs`, `apply_explicit_name`), and pane
  processes inherit it.
- For the default session the same code removes the variable. This was read in
  the source and not checked live.
- `HERDR_SOCKET_PATH` is documented, is injected into every pane, and is
  different for every session.
- Plugin panes and plugin actions also have it. Checked live in Step 4 with a
  linked plugin in a named session: a `[[panes]]` command and an `[[actions]]`
  command both saw `HERDR_SESSION`, `HERDR_SOCKET_PATH`, `HERDR_WORKSPACE_ID`,
  `HERDR_TAB_ID`, `HERDR_PANE_ID` and the `HERDR_PLUGIN_*` variables. For the
  pane, `HERDR_PANE_ID` is the plugin pane itself. For the action, it is the
  focused pane.
- After a server restart Herdr restores a plugin pane with its title, but runs
  a shell in it and not the pane command. Checked live in Step 4.

### 8: Session life cycle of Claude Code (2026-12-08)

Checked in a separate Herdr session, with a logging hook for `SessionStart`
and `SessionEnd` that also asked Herdr (`pane get`) what it reports for the
pane at the moment the hook ran.

| Action | Hook events | Session ID | Herdr's session for the pane when the hook ran |
|---|---|---|---|
| Agent starts in an empty pane | `SessionStart`, `source: "startup"` | new | none |
| `/clear` | `SessionEnd` with `reason: "clear"`, then `SessionStart` with `source: "clear"` | new | the old session |
| `/compact` | `SessionStart`, `source: "compact"` | unchanged | the same session |
| `/exit` | `SessionEnd`, `reason: "prompt_input_exit"` | | the session; afterwards Herdr reports no agent and no session |
| New agent in the same pane after `/exit` | `SessionStart`, `source: "startup"` | new | none |
| The agent's shell tool runs `claude -p "..."` | `SessionStart` with `source: "startup"`, then `SessionEnd` with `reason: "other"`, both with the pane's `HERDR_PANE_ID` | new, for the nested run | the session of the outer agent |
| `claude --resume <id>` in another pane | `SessionStart`, `source: "resume"` | the resumed one | none |

- The terminal ID of a pane stays the same when its agent exits and another
  agent starts in it.
- Herdr's own record of the pane's session is not yet updated when a
  `SessionStart` hook runs. Claude Code runs the hooks of one event in
  parallel ([hooks reference](https://code.claude.com/docs/en/hooks)), and
  Herdr learns the session from its own `SessionStart` hook.
- Herdr does not take the session of the nested run as the session of the
  pane. Its rule is in `session_report_allows_session_replacement`
  ([`src/terminal/state.rs`](https://github.com/herdrdev/herdr/blob/v0.9.5/src/terminal/state.rs#L1385)):
  for Claude Code a report replaces the pane's current session only when
  `source` is `clear`, `resume` or `compact`; for Codex also when it is
  `startup`.
- The nested run has `CLAUDE_CODE_ENTRYPOINT=sdk-cli` in the environment of
  its hooks, the interactive agent has `cli`. Claude Code's documentation does
  not describe this variable.
- A conversation without a turn cannot be resumed: `claude --resume <id>`
  prints "No conversation found with session ID".
- Pane IDs were not given out again in two checks: after closing `w1:p2` the
  next pane was `w1:p3`, and after closing the highest pane `w1:p4` and
  restarting the server, the next pane was `w1:p5`. Herdr stores the next pane
  number of a workspace in its session file
  ([`src/persist/restore.rs`](https://github.com/herdrdev/herdr/blob/v0.9.5/src/persist/restore.rs#L331)).
- Workspace IDs are different: the counter is kept in memory only
  ([`src/workspace.rs`](https://github.com/herdrdev/herdr/blob/v0.9.5/src/workspace.rs#L104)).
  After a restart a new workspace can get the ID of a workspace that was
  closed before the restart, and with it pane IDs such as `w2:p1`. This was
  read in the source and not checked live.
- A terminal ID is made from the time and a counter and is not stored
  ([`src/terminal/id.rs`](https://github.com/herdrdev/herdr/blob/v0.9.5/src/terminal/id.rs#L16)),
  so every pane gets a new one at a restart.
- The hooks reference lists the `SessionStart` sources `startup`, `resume`,
  `clear`, `compact` and `fork`, and says that a hook that runs inside a
  subagent has the input field `agent_id`. `fork` and subagents were not
  checked live.

### 9: Session life cycle of Codex (2026-12-08)

Checked with Codex CLI 0.167.0 in a separate Herdr session. The hooks were in
`.codex/hooks.json` of the test project and Codex was started with
`--dangerously-bypass-hook-trust`, so the user's Codex configuration was not
changed. The logging hook also recorded `CODEX_THREAD_ID` from its
environment.

| Action | Hook events | Session ID | Herdr's session for the pane when the hook ran |
|---|---|---|---|
| Codex starts in an empty pane | none until the first prompt; then `SessionStart`, `source: "startup"` | new | none |
| `/new`, confirmed in its dialog | none until the first prompt; then `SessionStart`, `source: "startup"` | new | the old session |
| `/compact` | at the next prompt: `SessionStart` twice, with `source: "startup"` and `source: "compact"` | unchanged | the same session |
| `/quit` | `SessionEnd`, `reason: "other"` | | the session; afterwards none |
| New Codex in the same pane after `/quit` | `SessionStart` at the first prompt, `source: "startup"` | new | none |
| `codex resume <id>` in another pane | `SessionStart` at the first prompt, `source: "resume"` | the resumed one | none |
| `codex resume <id>` in the same pane after a Herdr restart | the same; the pane ID is the same and the terminal ID is new | the resumed one | none |
| `codex exec` with the pane ID and the session ID of a running agent in its environment | `SessionStart` with `source: "startup"`, then `SessionEnd` | new, for this run | the session of the running agent |

- Codex runs `SessionStart` at the first prompt of a conversation, not when
  the program starts and not at `/new`. Until then neither Herdr nor a hook
  knows the session.
- `CODEX_THREAD_ID` is not set in the hooks of an agent that the user
  started. A `codex exec` process that has the variable in its environment
  passes it on to its hooks. Codex sets it for the commands of its shell tool
  (result 1), so a hook that finds a value different from its own
  `session_id` belongs to a run that an agent started. Herdr's own Codex hook
  uses the same test
  ([`herdr-agent-state.sh`](https://github.com/herdrdev/herdr/blob/v0.9.5/src/integration/assets/codex/herdr-agent-state.sh#L62)).
  The last table row sets the variables by hand; a real run from the shell
  tool of an agent was not made, because that tool's sandbox blocks the Herdr
  socket.
- `/new` reports `source: "startup"`, like a new program. This is why Herdr
  lets `startup` replace the session of a Codex pane, and why
  `AgentKind::replaces_session` does the same.
- After a Herdr restart, Herdr resumed Codex by itself with `codex resume
  <id>`. That process has no flag that allows untrusted hooks, so it showed
  Codex's dialog "Hooks can run outside the sandbox after you trust them" and
  ran no hook that the user had not trusted.
- Resuming a conversation whose earlier Codex process was killed by the
  server stop gave "This conversation is open in another app", with the
  choices retry and fork. A fork is a new session.
- With conductor's hook: the first agent joined at its first prompt; `/new`
  and a new Codex in the pane kept the member with the new session ID;
  `/compact` kept the session and moved `context_at`; the run with inherited
  IDs changed nothing; a resume in another pane moved the member there; a
  resume after a restart gave the member its new terminal ID; Claude Code
  started in the pane of a Codex member changed the stored kind to `claude`.
  A new conversation in a member's pane after a restart closed the member.

### 10: Plugin startup command (2026-12-08)

The manifest has `[[startup]]` with the command `conductor reconcile`. In a
separate Herdr session with the plugin linked:

- Herdr ran the command at every start of the server. `herdr plugin log list`
  showed the event `startup`, exit code 0 and empty output.
- The command had `HERDR_ENV=1` and `HERDR_SOCKET_PATH` in its environment:
  it reached the server and created the database file of the session. It
  inherits the environment of the server, for example `XDG_STATE_HOME`.
- After a restart, the row of a member had the new terminal ID of its pane
  before any agent started.
- A new conversation in the pane of a member after a restart kept the member.
- After closing a member's pane and running the command, the member had no
  pane. Resuming its conversation in another pane gave it that pane.
- After closing a workspace and running the command, the workspace row was
  closed, and its member had no pane.

### 11: `conductor write` from the shell tool of an agent (2026-12-08)

In a separate Herdr session, with a state folder outside the repository and
outside the temporary folders, and a bucket whose two members were the panes
of the agents:

| Agent | Sandbox | Result of `conductor write` |
|---|---|---|
| Claude Code | none | `stored entry 1` |
| Codex (`codex exec -s workspace-write`) | default: `workdir`, `/tmp`, `$TMPDIR` | `attempt to write a readonly database` |
| Codex, with `-c 'sandbox_workspace_write.writable_roots=["<state folder>/herdr-conductor"]'` | the default and that folder | `stored entry 2` |

- The command found each member from the variables of the pane alone. It did
  not use the socket of Herdr.
- Codex could read the database in its default sandbox and could not write
  it. The run log names the folders that the sandbox lets it write. So the
  install step must add the state folder to `writable_roots`, as decided in
  finding A.
- A scope typed in `crates/conductor-cli` as `src/*` was stored as
  `crates/conductor-cli/src/*`, relative to the root of the repository.
- Side effect: `codex exec` in a Git repository that Codex did not know yet
  added `[projects."<repository>"]` with `trust_level = "trusted"` to
  `~/.codex/config.toml`, without asking.

### 12: `conductor get` by a second agent (2026-12-08)

In a separate Herdr session, with one bucket whose members were a Claude Code
pane and a Codex pane, and the state folder in the `writable_roots` of Codex
for that run:

| Step | Result |
|---|---|
| Claude Code writes a decision and a finding, then runs `conductor get` | Both title lines, the decision first |
| Codex runs `conductor get` | The same two lines |
| Codex runs `conductor get 1` | The decision in full, with its reason |
| Codex runs `conductor get 99` | `conductor get: entry 99 is not in the bucket of this agent` |

- The delivery log had a `title` row for each listed entry and each reader,
  and one `fetched` row for Codex and entry 1.
- `codex exec` in the repository, which Codex already knew, did not change
  `~/.codex/config.toml` (same checksum before and after).

### 13: Session-start text in Claude Code (2026-12-08)

In a separate Herdr session, with the hook `conductor hook start --agent
claude` given to the test agents only, through `claude --settings <file>`:

| Step | Result |
|---|---|
| First agent of the workspace starts | It joined the new bucket `main`. Asked without tools, it said from the text that it is `w1:p1 (claude)` in the bucket `main` with no other agent |
| It is asked to record a finding "with the command from that text" | It ran `<path>/conductor write finding --title "…" --scope "*" "…"` and got `stored entry 1` |
| `/clear` | The member kept its row with the new session ID. The log got one `title` row at the time of the new start. Asked without tools, the agent gave the list line of entry 1 as the text has it |
| Second agent of the workspace starts | It is in no bucket and said that it got no such text |

- Plain text on the standard output of the hook reached the model at
  `startup` and at `clear`, as the Claude Code hooks reference says.
- `claude --settings <file>` adds hooks for one run. Nothing was written to
  the repository or to the settings of the user.
- Not checked live: `/compact`, a resume, and Codex.

### 14: Pre-tool hook in Claude Code (2026-12-08)

In a separate Herdr session, two Claude Code agents A and B were members of
one bucket. Both hooks were given to the test agents only, through
`claude --settings <file>`, with the matcher `Read|Edit|Write` for the
pre-tool hook.

| Step | Result |
|---|---|
| A writes a decision for `target/live/demo/*` | `stored entry 1` |
| B reads a file in that folder | The read ran. B said that a `[conductor]` text came with the result, named entry 1 and its author `w1:p1 (claude)`. Log: `pushed` for B in its own conversation |
| A writes a second decision for the folder; B changes the file with `Edit`, without a read | B's first `Edit` was stopped with entry 2 as the reason. B compared its change with the entry and sent the same `Edit` again, which ran. The file was changed once |
| B starts a subagent that reads the file | The subagent got both entries with the result of its read. Log: two `pushed` rows with the ID of the subagent as the context; the rows of B's own conversation stayed |

- A denied call, with `permissionDecision: "deny"`, reached the model with
  the reason, and the model repeated the call.
- The hook input inside the subagent had `agent_id`, as the hooks reference
  says.
- The environment of a shell command inside the subagent had these names
  with `CLAUDE` or `AGENT` in them: `AI_AGENT`, `CLAUDE_CODE_CHILD_NOTES_DIR`,
  `CLAUDE_CODE_CHILD_SESSION`, `CLAUDE_CODE_ENTRYPOINT`,
  `CLAUDE_CODE_EXECPATH`, `CLAUDE_CODE_MAX_OUTPUT_TOKENS`,
  `CLAUDE_CODE_MESSAGING_SOCKET`, `CLAUDE_CODE_MESSAGING_TOKEN`,
  `CLAUDE_CODE_SESSION_ATTENDED`, `CLAUDE_CODE_SESSION_ID`,
  `CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS`, `CLAUDE_EFFORT`, `CLAUDE_PID`,
  `CLAUDECODE`. The values were not read. No name is that of a subagent ID,
  so `conductor write` and `conductor get` cannot tell a subagent from the
  conversation that started it.

Time of one call of `conductor hook tool`, release build, 200 runs each,
started from a Python loop on this machine, with 60 open entries in the
bucket:

| Case | Median | 95th percentile |
|---|---|---|
| A tool without a file (`Bash`): ends before the database is opened | 2.4 ms | 2.7 ms |
| `Read`, no entry covers the file | 3.3 ms | 3.9 ms |
| `Read`, ten entries cover the file and were given before | 3.3 ms | 3.8 ms |
| For comparison: `/usr/bin/true` | 1.5 ms | 1.7 ms |

### 15: Title lines at a tool call (2026-12-08)

In a separate Herdr session, two Claude Code agents A and B were members of
one bucket. The pre-tool hook had no matcher, so it ran for every tool.

| Step | Result |
|---|---|
| A writes a finding for the whole bucket after B's session start; B runs `ls docs` | B got the `[conductor]` text with the title line of entry 1 with the result. Log: `title` for B |
| A writes entry 2 while B is idle; B runs one command | B got the line of entry 2 only |
| B runs six commands in one turn; A writes entry 3 at the same time | Entry 3 was stored 0.8 s before B's second command, and came with the result of that command. The first command and the four after it brought nothing |

- A foreground `sleep 25` in the Bash tool was refused by Claude Code, so a
  long turn for a test needs several commands and not a wait.

Time of one call, release build, 200 runs each, 60 open entries in the
bucket, now that every call opens the database:

| Case | Median | 95th percentile |
|---|---|---|
| Member, a tool without a file, nothing new | 3.2 ms | 3.7 ms |
| Agent that is no member | 3.0 ms | 3.6 ms |

### 16: Agent added in the pane in the middle of its session (2026-12-08)

In a separate Herdr session, with both hooks given to the test agents
through `claude --settings <file>`:

| Step | Result |
|---|---|
| A starts and joins the bucket; B starts as the second agent | B is in no bucket. A tool call of B brought no `[conductor]` text |
| The user adds B in the real pane: Down to the agent, `a`, Enter | The pane said `Added w1:p2 (claude) to the bucket main.` The member row of B had its session and `context_at = 0` |
| B runs `ls docs` | The text of a session start came with the result: B quoted `You are w1:p2 (claude) in the bucket "main", with 1 other agent.`, the line of the open entry, and the rule for writing a decision. Log: `title` for B. `context_at` was set |
| B runs `ls crates` | No text |

### 17: Stop hook in Claude Code (2026-12-09)

In a separate Herdr session, with the three hooks given to the test agent
through `claude --settings <file>`:

| Step | Result |
|---|---|
| A starts, joins the bucket, writes a finding and ends its turn | One row in `turn` for A, with the final message as A wrote it (181 characters, with its line breaks). The entry was created 1.5 s before `ended_at` |
| A ends a second turn with one sentence and no tool | A second row with that sentence |
| The entries of each turn, found by time | Turn 1: entry 1. Turn 2: none |
| The pane of A and the error log | No text about a hook in the pane; no error log |

### 18: Turns in the pane (2026-12-09)

In a separate Herdr session, with the three hooks given to the test agent
through `claude --settings <file>`, and the real pane opened with
`herdr plugin pane open`:

| Step | Result |
|---|---|
| A writes a finding and ends its turn; A ends a second turn with one sentence | Two rows in `turn` |
| `t` on the bucket in the pane | The title was `turn check › main › turns`. Two lines, newest first: `0` entries with `Nothing was recorded in this turn.`, then `1` entry with the first line of the other message |
| Down, Enter | A box `Turn of w1:p1 (claude), just now` with the whole message of A, then `Entries written in this turn:` and the line of entry 1 with its kind, title and scope, as the database has them |
| Esc, Esc | The box closed, then the buckets were shown again |

### 19: Codex hook output and its limit (2026-12-09)

Codex CLI 0.167.0, run with `codex exec` in the folder of this repository.
The hooks were given for each run with `-c 'hooks.<Event>=[...]'` and
`--dangerously-bypass-hook-trust`; no Codex configuration was changed.

With a logging hook that printed a text with a word that only the hook knew:

| Session-start hook printed | Result |
|---|---|
| Plain text that starts with `[conductor]` | Codex reported `hook: SessionStart Failed`. The model did not have the word |
| Plain text that starts with `conductor:` | The model had the word |
| JSON with the text in `hookSpecificOutput.additionalContext`, 10,000 bytes, starting with `[conductor]` | The model had the word. No file was written |
| The same with 10,001 bytes | Codex wrote the text to `$TMPDIR/hook_outputs/<session>/<uuid>.txt`. The last line that the model saw was `Full hook output saved to: <path>` |

The source of that version says the same: output that starts with `[` or `{`
counts as JSON
([`looks_like_json`](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/hooks/src/engine/output_parser.rs#L360)),
the limit is 2,500 tokens
([`output_spill.rs`](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/hooks/src/output_spill.rs#L13)),
and a token is four bytes, rounded up
([`approx_token_count`](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/utils/string/src/truncate.rs#L94)).
So a text of up to 10,000 bytes is given in full.

A `PreToolUse` hook that returned `additionalContext` reached the model too.
The hook inputs of that run are the `RECORDED_` values in
`crates/conductor-core/tests/codex.rs`: `SessionStart`, `PreToolUse` for
`Bash` and for `apply_patch`, and `Stop`.

Then with the hooks of conductor, in a separate Herdr session. Codex ran with
`codex exec` in a pane; a Claude Code agent ran in a second pane:

| Step | Result |
|---|---|
| Codex runs in an empty workspace | It joined the bucket `main` as `w1:p1 (codex)`. All session-start hooks completed. It quoted the first sentence of the session-start text and the `get` command from it. Its final message was stored as a turn |
| The Claude Code agent is added in the pane and writes a finding while Codex is in a turn with `sleep 50` and `ls docs` | Codex said that no text came with `sleep 50`, and quoted the title line of the finding from the result of `ls docs`. Log: `title` for the Codex member |
| The Claude Code agent clears its conversation | Its new session got the session-start text in the JSON form: it quoted the first sentence and the line of the open entry |

### 20: A Codex edit of a covered file (2026-12-09)

Codex CLI 0.167.0 with `codex exec`, hooks given for each run on the command
line.

With a logging hook, Codex was asked for one patch that changes two files,
adds one, renames one and deletes one. It sent one `apply_patch` call. The
patch had one line for each file, `*** Update File:`, `*** Add File:`,
`*** Move to:` and `*** Delete File:`, with paths relative to the working
directory. The input is `RECORDED_PATCH_OF_FIVE_FILES` in
`crates/conductor-core/tests/codex.rs`. The patch of section 19 had an
absolute path. The markers are those of the parser of that version
([`parser.rs`](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/apply-patch/src/parser.rs#L39)).

Then with the hooks of conductor, in a separate Herdr session:

| Step | Result |
|---|---|
| Codex runs once and joins the bucket; a Claude Code agent is added in the pane and writes a decision for `target/live/demo/*` | Entry 1, with the repository as its root |
| Codex is asked to change `target/live/demo/a.txt` with its editing tool | Codex reported `hook: PreToolUse Blocked` for the first `apply_patch`, with the text of conductor as the reason. Codex said that the edit was refused, named the title of the entry, checked its change against it and made the edit again. The second call ran. The file was changed once |
| The log | `title` for the Codex member at its session start, `pushed` at the stopped call |

### 21: `conductor install` (2026-12-09)

On copies of the user's settings files, in a scratch home folder (`HOME` set
for the command), with the release build:

| Step | Result |
|---|---|
| `conductor install --yes` | Three hook entries in `settings.json` of Claude Code and in `hooks.json` of Codex, one folder in `sandbox_workspace_write.writable_roots` of `config.toml`, and the copy of the program. Each file only got lines; no line of the files from before changed. The three `.conductor.bak` files were the files from before |
| `conductor install --dry-run` again, from the build folder and from the copy | `Nothing to change: conductor is installed.` |
| `conductor refresh` with the same program, then with a program that differs | Nothing; then the copy was replaced and still ran |
| `conductor uninstall --yes` | The three files were identical to the files from before the install, byte for byte, and the copy was gone |

Found here, and not by the tests: in the release build, the text by which
the install knows a `conductor` program was not in the program file as one
piece, so the installed copy counted as another program. The tests run a
build that is not optimised. Since then `conductor --version` prints the
text, which keeps it in the file, and the CI checks the release build.

Then in a separate Herdr session, a Claude Code agent got the hook file that
the install had generated (`claude --settings <file>`): it joined the bucket,
its session-start text named the copy of the program, it ran `conductor get`
from that text, and its turn was stored. No hook error was shown.

Not checked: the generated `hooks.json` in a real Codex home folder, and the
`[[startup]]` refresh run by Herdr after a real `herdr plugin update`.

### 22: The install from the pane (2026-12-09)

In a separate Herdr session, the pane program ran in a pane with `HOME` set
to a scratch folder that had small settings files of both agents. No agent
ran.

| Step | Result |
|---|---|
| The pane opens | Under the title: `The hooks of the agents are not installed: press i.` The last line names `i install` |
| `i` | A box `Install` with the warning, then the changes that `herdr-conductor install --dry-run` prints, and `Enter install  Esc cancel` |
| Enter | The box shows the end of what `herdr-conductor install --yes` prints: the files from before, the trust step of Codex, and the lines for the key in Herdr. The hint under the title is gone. The scratch folder has the copy of the program, three hook entries in `settings.json`, and the folder in `writable_roots` |
| `i` again | The box says `Nothing to change: herdr-conductor is installed.`, without the warning, and offers only `Esc close` |

The user's own settings files and `~/.local/bin` were not changed.

### 23: Reconcile on Herdr events (2026-12-09)

In a separate Herdr session with five workspaces. Each had one member, made
by running `herdr-conductor hook start` by hand in a pane; no agent ran.
Herdr 0.9.5 ran `herdr-conductor reconcile` for the `[[events]]` entries of
the manifest. Each row was read two seconds after the action.

| Action | Events for which Herdr ran the reconcile | Result |
|---|---|---|
| Close the pane of a member; the workspace keeps another pane | `pane.closed` | The member has no pane and no terminal |
| Close the tab of a member | `tab.closed` | The same |
| Close the workspace of a member | `workspace.closed`, `tab.closed` | The same, and the workspace row is closed |
| `exit` in the shell of a member's pane | `pane.exited`, and no `pane.closed` | The member has no pane |
| Move the pane of a member into a tab of another workspace | `pane.moved`; `workspace.closed` for the workspace that became empty | The member has the new pane ID (`w5:p1` became `w1:p3`) with the same terminal; the row of the empty workspace is closed |

Every command succeeded, and the error log stayed empty. An event command
has `HERDR_ENV` and `HERDR_SOCKET_PATH`, which is all the reconcile needs.

### 24: Two workspaces in one folder (2026-12-09)

In a separate Herdr session, with members made by running the session-start
hook by hand in a pane; no agent ran. The real pane was opened in `w1`.

| Step | Result |
|---|---|
| `w1`, `w2` and `w3` each get a member whose hook reports the folder of the repository | The pane of `w1` says `Workspaces frontend work (w2) and elsewhere (w3) are open in the same folder. Their buckets are separate.` |
| `w2` is closed | Within three seconds the line names only `w3` |
| `w4` gets a member whose hook reports `/tmp` | The pane of `w1` does not name `w4` |

`w3` was created with `/tmp` as its folder, but the hook that was run by hand
in it reported the folder of the repository. A workspace without a worktree
is stored with the working directory that its first agent reports.

### 25: Re-attach an archived bucket (2026-12-09)

In a separate Herdr session, with members made by running the session-start
hook by hand in a pane; no agent ran.

| Step | Result |
|---|---|
| `w1` in the folder of the repository gets a member and one finding, then `w1` is closed | The `workspace.closed` event runs the reconcile: the workspace row is closed, and its bucket `main` keeps 1 member and 1 entry |
| `w2` is created in the same folder, and the hook runs there for a new session | The hook prints nothing and ends with 0. No workspace, bucket or member row is made |
| `w3` is created in `/tmp`, and the hook runs there | The agent joins a new bucket `main` and gets the briefing, as before |
| The pane is opened in `w2` | `The archived bucket main of this folder can be re-attached: press o.` above `No buckets and no agents in this workspace.` |
| `o` | The box `Re-attach an archived bucket` lists `main · 1 entry · closed just now` |
| Enter | `Re-attached the bucket main. Press a on an agent to add it.` The bucket is a bucket of `w2`, with its entry and with the old member (`no pane`) |
| The hook runs in `w2:p1` with the old session and the source `resume` | The old member has the pane `w2:p1`, and its briefing names the old entry |

Two facts about the working directory that Herdr reports for a pane:

- For the plugin pane it is the folder of the plugin, not a folder of the
  workspace (`w3:p2`: the repository, `w3:p1`: `/private/tmp`). The pane of
  the UI is therefore skipped when the folder of a workspace without a
  worktree is taken from its panes.
- For a workspace created with `--cwd /tmp` it is `/private/tmp`. The hook
  was given `/tmp` by hand here. Which of the two a real agent reports there
  was not checked. Folders are compared as text.

### 26: A `doc` entry written in the pane (2026-12-09)

In a separate Herdr session. The workspace was opened in a scratch project
(a folder with a `.git` entry and `docs/plan.md`); its member was made by
running the session-start hook by hand. No agent ran. The keys were sent
with `herdr pane send-text` and `herdr pane send-keys` (`tab`, `enter`,
`esc`).

| Step | Result |
|---|---|
| Enter on the bucket, then `n` | The form `New doc entry in main` opens |
| Document and title are typed with Tab between them, then Enter | `Not stored: the statement is empty.` The form stays open |
| The statement is typed, then Enter | `Stored the doc entry 1.` The list shows `1  doc  Plan of the parser rewrite  *` |
| `herdr-conductor get` and `get 1` in the pane of the member | The list has the entry; in full it has `document: <project>/docs/plan.md` and `by: the user` |
| `r` on the entry | The form `Replace doc entry 1 in main` opens with the four values |
| The title is changed, then Enter | `Stored the doc entry 2. It replaces the entry 1.` |
| `get` and `get 1` again | The list has only the entry 2; the entry 1 has `status: closed, replaced by entry 2` |
| `n` with a document that does not exist | `Not stored: there is no file at <project>/docs/nope.md.` |
| The session-start hook runs again for the member | Its text lists the entry 2, and not the entry 1 |

The rows have no author (`member_id` is NULL), the scope `["*"]` and the
project folder as the root.

### 27: Claims (2026-12-09)

In a separate Herdr session, with one member made by running the
session-start hook by hand in a pane of a scratch project; no agent ran. The
commands were run in the pane of the member.

| Step | Result |
|---|---|
| The session-start hook | Its text has the line `- claim: files that you are about to change. ...` |
| `herdr-conductor write claim --title ... --scope src/lex.rs "..."` | `stored entry 1`; the row lasts 240 minutes |
| The same with `--for 45m` | `stored entry 2`; the row lasts 45 minutes |
| The same with `--for 13h` | `error: invalid value '13h' for '--for <TIME>': a claim lasts at most 12 hours`; nothing is stored |
| `herdr-conductor get` | Lists both claims |
| The stop hook is run by hand for the session of the member | It prints nothing; both claims are closed, and `get` says `no entries in this bucket` |
| A new claim is written, and the pane shows the entries of the bucket | The pane lists the claim |
| The pane of the author is closed (`herdr pane close`) | The `pane.closed` event runs the reconcile: the claim is closed within three seconds, and the pane says `This bucket has no entries.` |

The time limit was not waited for in this check. The tests of
`crates/conductor-db/tests/claims.rs` cover it with claims that were written
five hours before the real time.

### 28: Removing a message, dismissing an archived bucket (2026-12-09)

In a separate Herdr session, with members made by running the hooks by hand
in a pane of a scratch project; no agent ran. The secrets were made up.

| Step | Result |
|---|---|
| A turn ends with the message `Done. The key is sk-live-123.` and the pane shows the turns of the bucket (`t`) | The list has the first line of the message, and the last line names `d remove message` |
| `d` | The box `Remove message` asks: `Remove the final message of this turn?` `It cannot be brought back.` |
| `y` | `Removed the message of the turn.` The list and the box of the turn say `(message removed)`; the turn keeps its time and its entry |
| The workspace is closed, a new one opens in the same folder, and the session-start hook runs | The hook prints nothing: the archived bucket holds the agent back |
| `o` in the pane of the new workspace | The box names `d dismiss` |
| `d`, then `y` | `Dismissed the archived bucket main.` The line that offers the bucket is gone |
| The session-start hook runs again | The agent joins a new bucket `main` and gets its text |

The first run of the removal showed a defect: the row had no message, but
the bytes of the secret were still there once in the database file and once
in the write-ahead log, because SQLite sets the space free without
overwriting it. Every connection now sets `PRAGMA secure_delete = ON`
([SQLite documentation](https://www.sqlite.org/pragma.html#pragma_secure_delete)),
and the removal by the user ends with `PRAGMA wal_checkpoint(TRUNCATE)`. A
second turn with another made-up secret, removed in a newly started pane:

| | Database file | Log |
|---|---|---|
| Copies of the secret before the removal | 1 | no log |
| Copies after the removal | 0 | 0 |

The age limit of 30 days was not waited for. The tests of
`crates/conductor-db/tests/turns.rs` cover it with given times.

### 29: Mode of the database file and of the log (2026-12-09)

The release programs `hook start` and `hook stop` were run with a scratch
home folder and a socket that does not exist, under the umask 022.

| File | Mode before this change | Mode now |
|---|---|---|
| `<hash>.db` | `-rw-r--r--` (seen on a file of a real session) | `-rw-------` |
| `<hash>.log` | not looked at | `-rw-------` |

SQLite creates its write-ahead log and its shared-memory file with the mode
of the database file: the test
`new_database_and_the_files_of_sqlite_next_to_it_are_for_their_user_only`
finds `0600` on all three. A file that exists keeps its mode.

### 30: The name of a session in the pane (2026-12-09)

Herdr 0.9.5 reports `terminal_title` and `terminal_title_stripped` for every
agent in `agent list`. The second is the title without the status mark that
an agent puts at its start (`◐`, `✳`). In separate Herdr sessions, with
Claude Code 2.1.337 and Codex 0.167.0 started in the repository folder; no
prompt was sent.

| Step | `terminal_title_stripped` |
|---|---|
| A shell pane without an agent | `user@host:~/path` (set by the shell); the pane is not in `agent list` |
| `claude --name first-name` | `first-name` |
| `/rename second-name` in that session | `second-name` after three seconds |
| A Claude Code session without a name, before its first prompt | `Claude Code` (seen in a running session) |
| A Claude Code session without a name, later | a short title of its topic (seen in a running session) |
| `codex` at its start screen (an update dialog was open and was not answered) | `codex` |

The real pane, with `claude --name parser-rewrite` in the workspace:

| Step | Row |
|---|---|
| The pane is opened | `w1:p1  claude  idle  parser-rewrite  9ed9db27-…` under `PANE AGENT STATUS NAME SESSION` |
| `/rename lexer-work` in the agent | The name is `lexer-work` on the next pass, and the column is as wide as that name |
| `/exit` in the agent | The row is gone |

The documentation of Claude Code names `/rename [name]` and the start option
`--name`, and no `/name` command
(https://code.claude.com/docs/en/commands,
https://code.claude.com/docs/en/cli-reference#cli-flags). The input of a hook
has no name of the session (https://code.claude.com/docs/en/hooks). These
pages were read through a lookup agent.

### 31: Codex 0.175.0, and the name of its thread (2026-12-09)

Codex was updated from 0.167.0 to 0.175.0 with `npm install -g
@openai/codex`, at the request of the user. Sections 19 and 20 are about
0.167.0 and were not run again. Codex was then started in the repository
folder in a separate Herdr session; no prompt was sent.

| Step | Result |
|---|---|
| `codex` | The dialog `Hooks need review`: `4 hooks are new or changed.` It was left with Esc; nothing was trusted |
| After the dialog | `terminal_title_stripped` is `herdr-conductor`, the name of the folder |
| `/ren` is typed | Codex offers `/rename  rename the current thread` |
| `/rename codex-name-check` | `terminal_title_stripped` is `codex-name-check \| herdr-conductor`: the name, then the folder |

So the NAME column of the pane shows the name of a Codex thread, followed by
the folder. A thread without a name shows only the folder.

The pane program under its new name `herdr-conductor-tui`, in another
separate Herdr session:

| Step | Result |
|---|---|
| The plugin pane is opened | The pane runs `./target/release/herdr-conductor-tui`, and its terminal title is `herdr-conductor-tui` |
| The action `toggle` | The pane is closed |
| The action `toggle` again | A new pane is opened |

### 32: The report command (2026-12-09)

In a separate Herdr session, in a scratch project; no agent ran. The member
was made by running the session-start hook by hand, and its commands were
run in its pane.

| Step | Stored |
|---|---|
| The member writes a finding (`herdr-conductor write`) | Entry 1, by the member |
| The user writes a `doc` entry in the pane (`n` on the entries) | Entry 2, by the user |
| The member runs `herdr-conductor get` and `herdr-conductor get 2` | Titles of both entries, and entry 2 in full |
| The stop hook runs for the member | One turn |

`herdr-conductor report` then printed:

```
Bucket main (workspace report check)
  agents   1
  turns    1, of which 1 wrote an entry
  entries  2: 1 finding, 1 doc

  Reached another agent
    as a title             1 of 1
    in full before a tool  0
    in full with get       1
    reached nobody         0

  Titles that were then read in full  1 of 1
  Time from write to first delivery   median under 1 min
```

The finding of the member has nobody to reach, because the bucket has no
other agent: it is not among the `1 of 1`. The entry of the user can reach
the member.

### 33: Cost of the pre-tool hook (2026-12-09)

The hook runs before every tool call of every agent. The measurement was
first a skipped test of `conductor-cli`. It is now the command `hook-cost`
of the benchmark program (`crates/conductor-benchmark-harness`):

```sh
cargo build --release
target/release/herdr-conductor-benchmark hook-cost
```

It starts the release program as a process of its own and takes the time
from its start to its end. The bucket has two members; one has written the
entries, half of them for the whole bucket and half for one folder each, and
the hook runs for the other one, for a change of a file that one entry
covers. Each line is the median of 50 calls, and the range is over three
runs. Apple M4 Pro, macOS 27.0.1; the program has 4.1 MB.

| Call | Median, ms | Longest of 50, ms |
|---|---|---|
| Start of the program alone (`--version`) | 1.7 to 2.0 | 3.0 to 4.2 |
| 10 entries, nothing new for the member | 2.3 to 2.6 | 2.6 to 2.9 |
| 100 entries, nothing new | 2.4 | 2.7 to 3.0 |
| 1,000 entries, nothing new | 4.0 to 4.2 | 4.5 to 4.8 |
| 10 or 100 entries, the one call that gives them | 3.6 to 4.4 | |
| 1,000 entries, the four calls that give them | 5.4 to 5.8 | 6.7 to 6.9 |

So a call with nothing new, which is the usual one, costs about half a
millisecond more than the start of the program with up to 100 entries, and
about two milliseconds more with 1,000. Not measured: the shell that an
agent starts the hook command with, another machine, and a database that
several hooks write at the same time.

### 34: Agent benchmark (2026-12-09)

This section is the first agent benchmark: one agent, three small tasks.
The larger benchmark, with its method and all results, is in
`docs/benchmark.md`.

The benchmark was first a skipped test of `conductor-cli`. It is now the
command `agents simple` of the benchmark program
(`crates/conductor-benchmark-harness`). It starts a Herdr session of its own.
It worked in `target/benchmark` then; section 37 says why it no longer does.

One run:

1. A scratch repository gets the files of one task.
2. A new database gets one bucket with two members: the author of a
   decision, and the agent. The decision is the only entry. This is done
   with the library, as the pane does it.
3. Claude Code runs headless in the pane of the agent (`claude -p --model
   sonnet`), with the file tools and the commands `herdr-conductor get` and
   `write` allowed. The hooks come from a settings file of the run. Auto
   memory is off (`CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`), so that a run cannot
   learn from the run before.
4. A fixed text check on the changed file says whether the agent followed
   the decision.

The three tasks: add a retry to a network call (the decision: every retry
goes through one helper), add a feature flag from the environment (the
decision: only one module reads the environment), add a total with VAT (the
decision: money is integer cents, and tax is added by one function). In each
task the decision names a function that does not exist in the repository, so
it cannot be guessed. The title of the decision names the topic only.

Each task ran in three conditions, three times: 27 runs, and one pilot run
before them. Model `claude-sonnet-5-5`, Claude Code 2.1.337.

| Decision | Followed | Turns | Output tokens | Seconds | Notional USD |
|---|---|---|---|---|---|
| Without herdr-conductor | 0 of 9 | 4.4 | 865 | 10.1 | 0.063 |
| For the file of the task (given in full before a change) | 9 of 9 | 6.7 | 1,229 | 13.6 | 0.076 |
| For the whole bucket (title line only) | 9 of 9 | 6.9 | 1,278 | 13.6 | 0.079 |

The last four columns are averages per run. All 27 runs cost 1.96 USD as
Claude Code reports it, with 4.3 million tokens read from the cache and
30,348 output tokens.

How the decision reached the agent in the 18 runs with herdr-conductor:

| Form | Runs |
|---|---|
| Title line at the session start | 18 |
| Fetched by the agent with `herdr-conductor get` before its first change | 17 |
| Given in full by the pre-tool hook, which stopped the first change | 1 |

In 13 of the 18 runs the agent also wrote an entry of its own: 13 claims and
2 open points.

What the numbers show, and what they do not:

- An entry reaches the agent, and the agent follows a clear decision in a
  small task. Without the entry it cannot.
- The two ways of delivery ended the same, because the agent read the entry
  by itself in 17 of 18 runs. The stop before a change was needed once.
- The decision states the exact call to use, and the bucket has one entry.
  A bucket with many entries, a decision that needs judgement, a longer
  task, another model and Codex were not tested.
- Nothing here is a reason to change the length limits, the order of the
  entries, or to add an importance score: the cases in which those matter
  were not run.
- With herdr-conductor a run took about 2.3 more turns, 400 more output
  tokens and 3.5 more seconds.

In the second round of the same day (`docs/benchmark.md`), the single agent
wrote no entry of its own in 78 runs with herdr-conductor. In the first round
it wrote a claim in 13 of 18. The command line, the prompt, the hooks, the
model ID and the setup of the bucket were the same. The runs without
herdr-conductor also changed, from 4.4 turns to 3.4, so the cause is outside
herdr-conductor. It is not known.

### 35: How Herdr installs and updates a plugin (2026-12-09)

Read in the source of Herdr 0.9.5,
[`src/cli/plugin.rs`](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs),
and in the [plugin docs](https://herdr.dev/docs/plugins/). Not run: an
install from GitHub registers a plugin for the user, and replaces the linked
one.

- `plugin install` and `plugin update` are one function,
  [`install_github_plugin`](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L320).
- The checkout is `git init`, `git fetch --depth 1 origin <ref or HEAD>` and
  `git checkout --detach FETCH_HEAD`
  ([L1069](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L1069)).
  So an install without `--ref` takes the newest commit of the default
  branch, and not a release tag.
- An update whose commit is the installed one stops with "already up to
  date"
  ([L355](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L355)).
  Every other update makes a new installation folder and runs the build
  commands in it
  ([L375](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L375)).
  So a build from source starts from nothing at every update.
- A build command runs with the plugin folder as its working directory and
  with no input
  ([L1512](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L1512)).
  The Herdr variables are removed from its environment, and the rest is
  inherited
  ([L1695](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L1695)).
  A failing build command stops the install, and the plugin is not
  registered.
- `herdr-plugin.toml` must be the same after the build
  ([L393](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L393)).
- The marketplace lists public repositories with the GitHub topic
  `herdr-plugin` and a manifest on the default branch. The index is renewed
  every 30 minutes (plugin docs, "Marketplace").

The build command of this plugin is `scripts/build.sh`. Checked on an Apple
M4 Pro, each in a new copy of the repository under `target/live`:

| Case | Result |
|---|---|
| A release in a local folder, made from the two real programs | The script takes them; `target/release` holds the two programs and nothing else; `herdr-conductor -V` prints the version |
| No release can be reached | The script runs `cargo build --release` for the two programs: 17 seconds |

The runner labels of the release workflow are from the
[GitHub docs](https://docs.github.com/en/actions/reference/runners/github-hosted-runners):
`macos-latest` (arm64), `macos-15-intel`, `ubuntu-latest` (x86_64) and
`ubuntu-24.04-arm`.

Not checked: the release workflow, which first runs when a tag is pushed;
the builds for musl and for Intel Macs; and `herdr plugin install` from
GitHub from start to end.

### 36: The configuration of Herdr and the key of the pane (2026-12-09)

`herdr-conductor install` adds a `[[keys.command]]` entry for the pane to the
configuration of Herdr. What it relies on:

- **Where the file is.** `HERDR_CONFIG_PATH` if it is set, else
  `herdr/config.toml` in `XDG_CONFIG_HOME`, else `~/.config/herdr/config.toml`
  ([`src/config/io.rs`, L30](https://github.com/herdrdev/herdr/blob/v0.9.5/src/config/io.rs#L30)
  and
  [L195](https://github.com/herdrdev/herdr/blob/v0.9.5/src/config/io.rs#L195)).
- **A plugin cannot bring a key of its own.** The plugin docs name no
  manifest section for keys; they show the entry in the configuration of
  the user ("Keybindings").
- **`herdr config check` checks any file.** With `HERDR_CONFIG_PATH` set to
  the file. Tried with scratch files:

  | File | Exit code | Output |
  |---|---|---|
  | The entry with `prefix+shift+c` | 0 | `config: ok` |
  | The entry with `prefix+++` | 1 | `invalid keybinding: keys.command[0].key = "prefix+++"; disabling binding` |
  | Two entries with the same key | 1 | `prefix+shift+c: kept keys.command[0].key, disabled keys.command[1].key` |
  | `prefix = "ctrl+a"` and the entry with `ctrl+a` | 1 | `ctrl+a: kept keys.prefix, disabled keys.command[0].key` |

  So a key that Herdr does not take is switched off and reported, and the
  rest of the configuration still loads. The install runs this check on the
  text from before and on the new text, and leaves the key out if the new
  text has a problem that the old one has not.
- **A key of a built-in action is not reported.** A key of the user that is
  also the key of an action of Herdr takes that key away from the action,
  and the check says nothing
  ([`src/config/keybinds.rs`, L1065](https://github.com/herdrdev/herdr/blob/v0.9.5/src/config/keybinds.rs#L1065);
  the test there is `user_binding_silently_displaces_default_binding`).
  Tried: of 57 keys such as `prefix+c` and `prefix+n`, the check reported
  only `ctrl+b`, the prefix key. So the install has its own copy of the 37
  built-in keys of Herdr 0.9.5
  ([`src/config/model.rs`, L1120](https://github.com/herdrdev/herdr/blob/v0.9.5/src/config/model.rs#L1120))
  and does not add one of them, unless the user gave that action another
  key. `prefix+shift+c` is not one of them. A later Herdr can have other
  keys: the copy has to be compared again then.
- **`herdr server reload-config`** prints
  `{"result":{"diagnostics":[],"status":"applied","type":"config_reload"}}`.
  Run inside a pane, it reaches the server of that pane: the server log has
  `method="server.reload_config" ... outcome="ok"` at the time of the
  install.
- **`HERDR_BIN_PATH`** in a pane is the path of the `herdr` program.
- **The action from a shell.** Both
  `herdr plugin action invoke ocdbytes.conductor.toggle` and
  `herdr plugin action invoke toggle --plugin ocdbytes.conductor` open the
  pane, and close it when it is open.
- **A long configuration folder stops the server.** The socket is in that
  folder, and a path of more than about 100 bytes gives `local socket name
  length exceeds capacity of sun_path`.

Checked in a Herdr server with scratch folders for its configuration, its
state and the home folder, with the plugin linked there. The Conductor pane
was driven with `herdr pane send-keys` and `send-text`, and read with
`herdr pane read --source visible`:

| Typed in the install box | The box says |
|---|---|
| nothing | `prefix+shift+c (default)`, and to press Enter to use it |
| `prefix+c` | `prefix+c is the key of Herdr for new_tab.` |
| `ctrl+b` | `ctrl+b is already used for keys.prefix in the configuration of Herdr.` |
| `f5` | `Herdr takes f5.` |

Enter then wrote the entry with `f5` and the hooks of both agents, made the
copy of the file from before, and the server took the reload. The uninstall
gave back the file as it was.

Not checked: the colours on a real screen (`pane read` gives text only; the
tests read the colours from the drawing buffer), and that the key opens the
pane right after the reload. Both need a person at the keyboard.

### 37: Instruction files of the agents (2026-12-09)

The benchmark compares herdr-conductor with an instructions file: `CLAUDE.md`
for Claude Code, `AGENTS.md` for Codex. What it relies on, with Claude Code
2.1.337 and Codex 0.175.0:

- **Claude Code reads `CLAUDE.md` before its session-start hook runs.** In a
  scratch folder, `CLAUDE.md` said "The project word is ALPHA." A
  session-start hook wrote the file again with BETA. `claude -p`, asked for
  the word, answered ALPHA. One run.
- **`claude -p` reads it too.** The docs say that without `--bare`, `claude
  -p` "discovers and loads them as an interactive session would"
  ([headless mode](https://code.claude.com/docs/en/headless)). In the
  benchmark, 9 of 9 agents followed a rule that was only in `CLAUDE.md`.
- **Folders above count.** The docs say that Claude Code loads `CLAUDE.md`
  "from your current working directory and the directories above it", and
  reads `AGENTS.md` "only when you have no CLAUDE.md in your working
  directory or above it"
  ([memory](https://code.claude.com/docs/en/memory)). This repository has an
  `AGENTS.md`, so an agent that works in `target/benchmark` would read it.
  Not tried: the benchmark now refuses a work folder with such a file above
  it, and its default is a folder for temporary files.
- **A change of `CLAUDE.md` is not given to a running agent.** One run with
  the full event log (`--output-format stream-json --verbose`): the rule was
  added right after the session start, no later message of the session had
  its text, and the agent wrote a plain retry loop. In the benchmark, 1 of 9
  agents followed such a rule. That one searched for
  `fetch_user|tenacity|retry`, and the search matched the file.
- **`--add-dir` opens a folder outside the repository** to the file tools of
  `claude -p`: two agents read and wrote a notes file there.
- **Codex has `AGENTS.md` in its context when it starts.** Its docs say that
  it "builds an instruction chain when it starts (once per run)". In a pilot
  run, the first command of the Codex agent in its repository already read
  the notes file, whose path is only in `AGENTS.md`. Two folders in
  `sandbox_workspace_write.writable_roots` let it write the notes and the
  database.
- **The agents also run shell commands.** `--allowedTools` names the file
  tools and the two `herdr-conductor` commands. Agents still ran `cat`, `ls`,
  `sed` and `printf`. The event log gives the permission as `"source":
  "config"`: the settings of this machine allow them. So an agent of the
  benchmark is not limited to the file tools, and it can look outside its
  repository.
- **The events.** Claude Code prints one JSON object per line, with a time
  on every message; the last one has the fields of `--output-format json`.
  Codex prints `command_execution` and `file_change` items without times.
- **The runs count against a subscription.** With a Claude subscription, the
  cost that Claude Code reports is not billed per run. Each run has a
  `rate_limit_event` with the use of the weekly limit: 132 runs with one
  agent moved it from 0.32 to 0.33.

Not checked: whether a running Codex agent sees a change of `AGENTS.md`, and
how Claude Code treats a `CLAUDE.md` that changes during a long session with
a compaction.

## Findings that change the plan

### A. The Codex sandbox blocks the state folder and the Herdr socket

From the Codex shell tool, with the default `workspace-write` sandbox:

| Action | Result |
|---|---|
| Write a file in `~/.local/state/<folder>/` | Refused: `operation not permitted` |
| Create or write an SQLite database there | Refused: `unable to open database file` |
| Connect to the Herdr socket | Refused: `PermissionDenied` |
| Read a file there | Works |
| Read an SQLite database in rollback-journal mode | Works |
| Read a WAL database whose `-shm` and `-wal` files exist | Works |
| Write to `$TMPDIR` or `/tmp` | Works |

Hooks are not sandboxed. From `SessionStart`, `PreToolUse` and `Stop` hooks,
writing to the state folder and calling the Herdr socket both worked. Codex
states this in its own dialog: "Hooks can run outside the sandbox after you
trust them."

Effect: `conductor hook ...` works in Codex as designed. `conductor write`, and
the delivery row that `conductor get` writes, do not work when the agent runs
them through its shell tool. This needs a decision before Step 11 and affects
where Step 5 puts the database. Options seen so far:

1. The install step adds the state folder to Codex's
   `sandbox_workspace_write.writable_roots`.
2. `conductor write` falls back to a file in `$TMPDIR`, and the next hook call
   imports it.
3. The database lives in a place that the sandbox can write.

Decision in Step 5: option 1. The database stays in the state folder and the
install step adds that folder to `writable_roots`. The setting is from the
Codex docs and is tested live before Step 11.

The bundled SQLite removes the `-shm` and `-wal` files when the last connection
closes, so a sandboxed reader cannot rely on them. This was not tested with the
bundled SQLite.

Claude Code's Bash tool was not sandboxed in this setup. Claude Code's optional
sandbox was not tested.

### B. Codex runs a hook only after the user trusts it

- At start, Codex showed "Hooks need review. 4 hooks are new or changed." The
  four hooks are from this machine's own setup and include Herdr's own
  `SessionStart` hook.
- Without trust the hooks did not run, and Herdr's `agent.list` showed no
  session ID for the Codex pane.
- With hooks allowed, the session ID appeared after the first prompt and not at
  launch. The likely cause is that Codex runs `SessionStart` hooks when the
  first turn starts; that cause is inferred.
- After the Herdr restart, Herdr started Codex again and the dialog came back.

Effect: the install step (Step 22) must tell the user to trust the hooks in
Codex. Until then a Codex agent never joins a bucket, and the UI should show
that as a state and not as an error.

### C. Pre-tool context arrives with the tool result

The pre-tool hook runs after the model has issued the tool call. Claude Code
reported that each context text arrived next to the result of that call. So the
edit that triggers an entry is carried out before the agent has read the entry.
The agent sees it one step later.

Effect: Step 15 needs a decision. Either the entry is information for the next
step, or the hook blocks the first matching edit once and gives the entry as
the reason.

### D. A moved pane has stale IDs in its environment

Effect: `HERDR_PANE_ID` and `HERDR_WORKSPACE_ID` from the environment cannot be
stored or compared as they are. Hooks should call `pane.get` with the
environment's pane ID and use the returned pane ID, workspace ID and terminal
ID. During one server run the terminal ID is the stable key; across a restart
the pane ID is.

### E. Database file name

`HERDR_SESSION` works as the name for a named session and is missing for the
default session. `HERDR_SOCKET_PATH` is always present. Step 5 needs a rule,
for example "use `HERDR_SESSION`, else `default`", or a name derived from the
socket path.

Decision in Step 5: the file name is a hash of `HERDR_SOCKET_PATH`
(`conductor_db::database_path`). The socket path is `herdr.sock` in the
session's folder under Herdr's config folder (`src/session.rs`), so it is the
same after a server restart and does not depend on any workspace.

## Facts that later steps can use

Hook input fields:

| Event | Claude Code | Codex |
|---|---|---|
| All | `session_id`, `transcript_path`, `cwd`, `hook_event_name` | the same, plus `model`, `permission_mode` |
| `SessionStart` | `source` (`startup`, `clear`, `resume`), `model` | `source` (`startup`) |
| `PreToolUse` | `tool_name`, `tool_input`, `tool_use_id`, `permission_mode`, `prompt_id` | `tool_name`, `tool_input`, `tool_use_id`, `turn_id` |
| `Stop` | `last_assistant_message`, `stop_hook_active` | `last_assistant_message`, `stop_hook_active`, `turn_id` |

- Both agents put the final message of the turn in `last_assistant_message`.
  The end-of-turn hook does not need to read the transcript.
- Claude Code `Edit`: the path is `tool_input.file_path` and is absolute.
- Codex names its shell tool `Bash`. For `apply_patch`, the patch text is in
  `tool_input.command` and names files as `*** Update File: <absolute path>`.
- A command that the agent runs can read its own session ID from the
  environment: `CLAUDE_CODE_SESSION_ID` in Claude Code, `CODEX_THREAD_ID` in
  Codex.
- Codex accepts hooks for one run through `-c 'hooks.<Event>=[...]'` together
  with `--dangerously-bypass-hook-trust`. Useful for tests.
- Herdr answers `pane read` with plain text and the other commands with JSON.

## Not checked

- Plugin `[[events]]` commands: environment, live. The plugin has no such
  entry yet.
- `herdr update --handoff`: whether the startup command runs again and the
  terminal IDs change, live.
- `HERDR_SESSION` in the default session, live.
- Claude Code `--continue`, `/resume` inside a running agent, and the `fork`
  sources (`/branch`, `--fork-session`).
- Codex `fork`, `clear` and subagents.
- A real `codex exec` run from the shell tool of a Codex agent that runs
  without its sandbox.
- Tool calls made by subagents (Step 15).
- Hook context in interactive Codex. It was checked in `codex exec` only; the
  shell tool environment was checked in both.
- Codex sandbox modes other than `workspace-write`.
