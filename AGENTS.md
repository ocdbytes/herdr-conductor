# AGENTS.md

Instructions for coding agents that work in this repository. The guide for
people is [CONTRIBUTING.md](CONTRIBUTING.md); it has the full rules and the
commands for a throwaway Herdr.

## Project

herdr-conductor is a plugin for [Herdr](https://herdr.dev). It gives the
coding agents of one workspace a shared context: buckets that hold short
entries (decision, finding, claim, open, doc). Hooks give the entries to
Claude Code and Codex, and a pane in Herdr shows and manages them. SQLite
stores everything.

## Commands

Run all of them before you say that a change is done:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo +1.89 check --workspace --all-targets
```

## Layout

| Crate | Job |
|---|---|
| `conductor-core` | Types and every decision rule. No I/O. |
| `conductor-db` | SQLite. All SQL is here. |
| `conductor-herdr` | Client for the Herdr socket: the trait `Client`. |
| `conductor-cli` | The program `herdr-conductor`: hooks, `get`, `write`, `install`. |
| `conductor-tui` | The program `herdr-conductor-tui`: the pane. |
| `conductor-fixtures` | Test support. A dev-dependency only. |
| `conductor-benchmark-harness` | A benchmark tool. Not part of the plugin. |

Dependencies go one way: core, then db and herdr, then cli and tui.

## Rules

- **No I/O in `conductor-core`.** No file, no clock, no environment variable.
  The caller reads them and passes the values in.
- **A rule belongs in core, with one test for each case.** The programs call
  it; they do not decide.
- **Shared code names no agent.** What differs between Claude Code and Codex
  goes into `crates/conductor-core/src/agent/claude.rs` or `codex.rs`, behind
  the trait `Harness`. What is the same for every agent is a default of the
  trait.
- **Do not edit `crates/conductor-db/schema.sql`.** The schema is frozen at
  version 1. A change needs a new version and upgrade code.
- **Tests go into the `tests/` folder of the crate.** Shared test support
  goes into `conductor-fixtures`, not into a test file. Code that calls Herdr
  takes `&impl Client` and is tested with `MockClient`.
- **Every public item has a doc comment.** The build fails without one.
  Comments are short and say why.
- **No `unwrap` or `expect` in library code** without a comment that starts
  with `// invariant:`. Errors are `thiserror` enums.
- **A known shortcut has a comment that starts with `// ponytail:`** and names
  its limit and what to do when the limit is reached.
- **No new dependency** unless the standard library and the seven that are
  there cannot do the job.
- **Text for users and documents is plain English** in short sentences.
- **Facts about Herdr or an agent are checked, not assumed.** Record a new
  one in `docs/probes.md` with the date and how it was checked.

## Safety

- **Never stop, delete or change a Herdr session that you did not start.**
  For a live check, start a throwaway Herdr with its own `HOME`,
  `XDG_CONFIG_HOME` and `XDG_STATE_HOME`. The commands are in
  [CONTRIBUTING.md](CONTRIBUTING.md#trying-a-change-in-herdr).
- **Never run `herdr-conductor install` or `uninstall` against the real home
  folder.** They change the settings of Claude Code, Codex and Herdr. Use
  `--dry-run`, or a scratch `HOME`.
- **Do not run `herdr-conductor-benchmark agents`** unless you are asked. It
  starts real agents and costs model tokens.
- **Do not commit, tag or push** unless you are asked.

## When a change is done

- The commands above pass.
- The documents in `docs/` say what the code now does.
- Your summary says what you checked by running it, and what you did not.
- A commit subject starts with its kind: `feat:`, `fix:`, `refactor:`,
  `test:` or `docs:`, with a scope if it helps: `feat(tui): ...`.
