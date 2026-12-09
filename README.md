<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img alt="herdr conductor" src="docs/images/logo-light.svg" width="440">
  </picture>
</h1>

<p align="center">A shared context layer for the coding agents in <a href="https://herdr.dev">Herdr</a>.</p>

<p align="center">
  <a href="https://github.com/ocdbytes/herdr-conductor/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/ocdbytes/herdr-conductor/actions/workflows/ci.yml/badge.svg"></a>
</p>

herdr-conductor lets the agents in a Herdr workspace share their decisions.

<p align="center">
  <img alt="An animation of a Herdr workspace with Claude Code and Codex at work and the Conductor pane beside them. The pane shows the bucket of the two agents, then the list of the two decisions that they wrote, then one decision in full." src="docs/images/preview.gif">
  <br>
  <em>Claude Code and Codex in one Herdr workspace, each in its own checkout of a
  small project. They agreed on an interface through the bucket. The Conductor
  pane shows the bucket, then its two decisions, then one decision in full.</em>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/results-dark.svg">
    <img alt="Benchmark with real agents. Two agents that build parts which must fit: their merged code passed hidden tests in 10 of 30 runs with nothing, in 19 of 30 with a notes file named in CLAUDE.md, and in 25 of 30 with herdr-conductor. A rule written while the agent works: followed in 1 of 9 runs with CLAUDE.md and in 18 of 18 with herdr-conductor." src="docs/images/results-light.svg" width="720">
  </picture>
</p>

From a [benchmark](docs/benchmark.md) with real agents, 300 runs. For a rule
that exists before the agents start, `CLAUDE.md` does as well as
herdr-conductor, with fewer turns. The gap between the notes file and
herdr-conductor (19 and 25 of 30) can still be chance. The page has the
method, the limits and the raw results.

The tasks in it are small. Benchmarks with long-horizon tasks are welcome,
and the results are updated as new rounds are run.

## Features

- Shared context for each workspace, kept in buckets
- Decisions, findings, file claims, open questions and links to docs
- Delivered by hooks at session start, before each tool call, and before a
  file edit
- Edits are held once until the agent has read the entries for that file
- Works with Claude Code and Codex
- A Herdr pane for managing buckets, adding agents and reading entries
- Local only: one SQLite file per Herdr session

## Requirements

- Herdr 0.9.5
- macOS or Linux
- Claude Code, Codex, or both
- Rust 1.89 or newer, only if the programs are built from source

## Installation

```sh
herdr plugin install ocdbytes/herdr-conductor
```

The install downloads the two programs for your OS and CPU: macOS or Linux,
arm64 or x86_64. If there is no released program for your machine, it builds
them, which needs Rust 1.89 or later.

Then open the Conductor pane. Run this in a shell inside Herdr:

```sh
herdr plugin action invoke ocdbytes.conductor.toggle
```

Press `i` in the pane to add the agent hooks and a key for the pane:
`prefix+shift+c`, or another one that you type. It shows every change and
asks before it writes anything. Codex only runs new hooks after you trust
them in `/hooks`.

To run the plugin from a clone, see [Usage](docs/usage.md#from-a-clone).

## Usage

1. Open the Conductor pane in a Herdr workspace, with the key from the
   install or with the command above. Both also close it.
2. Start an agent. The first one joins a bucket called `main`.
3. Add your other agents from the pane with `a`.

The session-start hook tells each agent how to read and write entries, so you
don't need to change your prompts.

## Documentation

- [Overview](docs/README.md): the flow, terms and entry kinds
- [Usage](docs/usage.md): install details, pane keys, agent commands, the report
- [Components](docs/components.md): the programs, the crates, the database
- [Protocol](docs/protocol.md): what happens at each hook, step by step
- [Benchmark](docs/benchmark.md): how it was measured, and the results

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The set-up, all checks and the rules of the code are in
[CONTRIBUTING.md](CONTRIBUTING.md). Coding agents read [AGENTS.md](AGENTS.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this project by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
