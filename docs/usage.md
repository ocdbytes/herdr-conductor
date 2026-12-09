# Usage

## Requirements

- Herdr 0.9.5 (the only version tested)
- macOS or Linux
- Rust 1.89 or later, only if the programs are built from source
- Claude Code, the Codex CLI, or both. Tested with Claude Code 2.1.337 and
  Codex 0.167.0 and 0.175.0.

## Install

```sh
herdr plugin install ocdbytes/herdr-conductor
```

Herdr clones the repository and runs [`scripts/build.sh`](../scripts/build.sh),
the build command of the plugin. The script:

1. downloads the two programs of the release `v<version>` for your OS and
   CPU, where the version is the one in `herdr-plugin.toml`;
2. checks the SHA-256 that the release publishes, and that the program runs
   and reports that version;
3. builds the programs with `cargo build --release` if a step before fails.

Released programs exist for macOS and Linux, each for arm64 and x86_64. The
Linux programs are linked statically. `herdr plugin update` runs the same
script again, in a new copy of the repository.

The SHA-256 comes from the same release as the programs. It finds a broken
download. It does not protect against a release that someone has replaced.

### From a clone

```sh
cargo build --release      # linking doesn't build, so build first
herdr plugin link "$PWD"
```

The build produces two programs:

- `target/release/herdr-conductor`: the command that hooks and agents run
- `target/release/herdr-conductor-tui`: the UI pane

[`herdr-plugin.toml`](../herdr-plugin.toml) is the plugin manifest.

Agent hooks:

```sh
target/release/herdr-conductor install            # shows the changes, then asks
target/release/herdr-conductor install --dry-run  # only shows the changes
target/release/herdr-conductor install --yes      # does not ask
target/release/herdr-conductor install --key f5   # another key for the pane
target/release/herdr-conductor install --no-key   # no key for the pane
```

The key `i` in the pane runs the same install. While the hooks are missing,
the pane shows a hint.

In the pane, the install is a box with three views:

- **The files that change**, each with its change in a few words, and a
  field for the key of the pane. Enter installs, Esc cancels.
- **The exact lines** that each file gets (Tab), for those who want to check
  first. Tab or Esc goes back.
- **What was done**, one row for each part: `done`, `to do` with the step
  that is left for you (Codex asks you to trust its hooks), or `left out`
  with the reason.

For a program, `herdr-conductor install --report` prints the same parts as
one line of JSON. It never asks: with `--yes` it makes the changes first,
and without it it makes none. The pane reads this line. Its fields are in
the documentation of `conductor_core::install::Report`.

### What `install` changes

| Change | Why |
|---|---|
| Copies the program to `~/.local/bin/herdr-conductor` | Herdr deletes the old plugin folder after an update, so hooks must not point into it. When Herdr starts, the plugin updates this copy if its version differs. |
| Adds three hooks to `~/.claude/settings.json` | Session start, before a tool, end of a turn. |
| Adds the same three hooks to `~/.codex/hooks.json` | Same events for Codex. |
| Adds the state folder to `sandbox_workspace_write.writable_roots` in `~/.codex/config.toml` | Without it, `herdr-conductor write` fails inside the Codex sandbox. |
| Adds a key for the pane to `~/.config/herdr/config.toml`, and asks the running Herdr server to read the file again | To open and close the pane with a key. See [The UI pane](#the-ui-pane). |

- `CLAUDE_CONFIG_DIR` and `CODEX_HOME` are used when set, and for Herdr's
  file `HERDR_CONFIG_PATH` and `XDG_CONFIG_HOME`.
- An agent whose settings folder does not exist is skipped.
- Each settings file is backed up to `<file>.conductor.bak` first.
- Only herdr-conductor entries are added or changed.
- If `~/.local/bin/herdr-conductor` is some other program, the install stops.

Codex runs the hooks only after you trust them: start Codex and open `/hooks`.

`herdr-conductor uninstall` removes the hooks, the `writable_roots` entry, the
key of the pane, and the copied program.

### Setting the hooks by hand

Use the full path of the program:

| Event | Command |
|---|---|
| Session start | `herdr-conductor hook start --agent <claude\|codex>` |
| Before a tool | `herdr-conductor hook tool --agent <claude\|codex>` |
| End of a turn | `herdr-conductor hook stop --agent <claude\|codex>` |

Give the pre-tool hook no `matcher`, so it runs before every tool. Hook
commands always exit with code 0 and print no errors, so a failure never
blocks the agent. Errors go to the log file next to the database.

## The UI pane

The plugin action `ocdbytes.conductor.toggle` opens the pane in the current
workspace, and closes it if it is open. From a shell inside Herdr:

```sh
herdr plugin action invoke ocdbytes.conductor.toggle
```

The install binds a key to this action. It adds this to Herdr's
`config.toml`:

```toml
[[keys.command]]
key = "prefix+shift+c"
type = "plugin_action"
command = "ocdbytes.conductor.toggle"
description = "toggle Conductor"
```

- **In the pane:** the install box (`i`) has a field for the key. With
  nothing typed it shows the default in grey, and Enter uses it. Type another
  key to change it, or `none` for no key.
- **In a shell:** `herdr-conductor install --key <key>`, or `--no-key`.
- **A key that cannot be used is not added.** The install says why, in red:
  the key is already used in your Herdr configuration, it is the key of a
  built-in action of Herdr (for example `prefix+c`, new tab), or Herdr does
  not know it. The pane then lists up to three keys that are free; Herdr has
  checked each of them. The hooks are installed all the same.
- **A key that the pane already has stays.** To change it, edit the line.

The install shows each line that it adds with a `+`, in green.

The pane lists the buckets of the workspace and the agents in it.

- **First line:** the workspace, the bucket that is open, and whether the
  agent hooks are installed.
- **Last line:** the keys that matter on the screen. In a narrow pane it
  shows fewer of them; `?` lists all keys.
- **A bucket** is a line with its name, the number of its agents and the
  number of its entries. Under it is one row for each agent: a dot in the
  colour of its status, its kind, the name of its session, its status and
  its pane. A narrow pane leaves out the pane first, then the word of the
  status.
- **The cursor** is a blue bar over the whole line.
- **Notices** are above the buckets, each with its key: the hooks are not
  installed, an archived bucket can come back, another workspace is open in
  the same folder.
- **A message** above the last line says what the last key did. It is green
  if something was changed, and red if what you asked for was not done.
- **A question, a form or a text to read** is a box over the screen, with
  its keys in its last line. A box with a red border asks before something
  that cannot be undone: `y` does it, any other key cancels.
- **A workspace without a bucket and without an agent** shows the steps of
  the set-up: install the hooks, start an agent, add your other agents. The
  step to do now stands out.
- **If the pane cannot read its data**, it says what happened and what to
  try. It reads again every second.

### Bucket list

| Key | Action |
|---|---|
| `Enter` | Open the entries of the bucket |
| `t` | List the turns of the bucket: each final message, with the entries written in that turn |
| `n` | Create a bucket |
| `r` | Rename the bucket |
| `d` | Delete the bucket, if it has no members and no entries |
| `a` | Add the selected agent to a bucket. The last line of the list, `+ new bucket`, makes a bucket for it. |
| `o` | Bring back an archived bucket of this folder. In that list, `d` dismisses one for good. |
| `i` | Install the hooks |
| `?` | List all keys |
| `q` | Quit |

### Entries

An entry has two lines: its kind, its title and its age, and under them its
ID, its scope and who wrote it.

The box of an entry (`Enter`) also says which agents the entry reached, and
how: an agent saw its title, got the full entry from a hook, or fetched it
with `herdr-conductor get`.

| Key | Action |
|---|---|
| `Enter` | Read the entry |
| `n` | Write a `doc` entry: a file path, a title, a statement and a scope |
| `r` | Replace the selected `doc` entry |
| `Tab` | Go to the turns of the bucket |
| `Esc` | Back |

Agents read your `doc` entries like any other entry. They are marked
`by: the user`.

### Turns

A turn has three lines: its agent, how many entries it wrote and its age,
and under them the start of its final message.

| Key | Action |
|---|---|
| `Enter` | Read the final message |
| `d` | Delete the message, for example if it contains a secret. Also in the box that shows the message. |
| `Tab` | Go to the members of the bucket |
| `Esc` | Back |

### Members

A member has two lines: the agent with its status and its pane, and under
them how many open entries it wrote and when it joined the bucket. A member
whose pane is closed stays in the list, with the status `no pane`.

| Key | Action |
|---|---|
| `a` | Add an agent of the workspace that is in no bucket |
| `Tab` | Go to the entries of the bucket |
| `Esc` | Back |

An agent cannot be taken out of a bucket yet.

### Closed and reopened workspaces

When a workspace closes, its buckets are archived with their entries. If you
open a new workspace in the same folder, its first agent does not join a
bucket. The pane then offers the archived buckets: `o` brings one back, and
`n` creates a new bucket instead.

If another open workspace uses the same folder, the pane says so. Each
workspace has its own buckets.

## Commands for agents

Agents get these from the session-start hook.

```sh
herdr-conductor get                  # list the open entries of my bucket
herdr-conductor get <id>             # print one entry in full
herdr-conductor write <kind> --title "<one line>" --scope <path> "<statement>"
```

Other `write` options:

| Option | Meaning |
|---|---|
| `--reason "<why>"` | Required for a `decision` |
| `--path <file>` | The document of a `doc` entry |
| `--replaces <id>` | Closes that entry and puts this one in its place |
| `--for <time>` | How long a `claim` lasts: `45m`, `2h`, from 10 minutes to 12 hours. Default 4 hours. |

`--scope` can be given more than once and can contain `*`. Use `--scope "*"`
for the whole bucket.

## Report

`herdr-conductor report` prints delivery numbers for the buckets of the
current Herdr session:

```
Bucket main (workspace my project)
  agents   3
  turns    42, of which 17 wrote an entry
  entries  23: 6 decision, 11 finding, 2 claim, 3 open, 1 doc

  Reached another agent
    as a title             19 of 23
    in full before a tool  7
    in full with get       9
    reached nobody         4: entries 3, 8, 15, 21

  Titles that were then read in full  9 of 31
  Time from write to first delivery   median 4 min
```

An entry "reached another agent" when an agent other than its author got its
title, got it in full from the pre-tool hook, or fetched it with
`herdr-conductor get <id>`. The report counts what was delivered. It cannot
tell whether the agent acted on it.

## Files

- **Database:** one SQLite file per Herdr session, in
  `$XDG_STATE_HOME/herdr-conductor/` or `~/.local/state/herdr-conductor/`. The
  file name is a hash of the Herdr socket path.
- **Log:** hook errors go to the `.log` file next to the database.

Both files are readable and writable only by you.

The final message of a turn is deleted after 30 days, the default time that
Claude Code keeps a transcript. The turn itself stays, with its time and its
entries. Deleting a message in the pane (`d` on a turn) overwrites the text
in the database file at once. The write-ahead log is also cleared, unless
another program has the database open at that moment.
