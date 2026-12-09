# Contributing

Thank you for your interest in herdr-conductor. This page says how to set up
the project, which checks a change has to pass, and which rules the code
follows.

For what the project does, start with the [overview](docs/README.md).

## Before you start

- For a small fix, open a pull request.
- For a new feature or a change of behaviour, open an issue first, so that
  the design is agreed before the work.
- Keep one feature or one fix in a pull request.

## Set-up

You need:

- **Rust 1.89 or newer.** CI runs the stable toolchain, and checks that the
  code still builds with 1.89.
- **Python 3**, as `python3` on the `PATH`. One test of the benchmark tool
  runs small Python projects.
- **Herdr 0.9.5**, only if you want to try the pane or the hooks.

```sh
git clone https://github.com/ocdbytes/herdr-conductor
cd herdr-conductor
cargo build
```

## Checks

CI runs the first four on Linux and macOS, and the last one on Linux. Run
them before you open a pull request:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo +1.89 check --workspace --all-targets
```

The last line needs the 1.89 toolchain: `rustup toolchain install 1.89`.

## Layout

The workspace has one crate for each job. The table of crates and their
dependencies is in [Components](docs/components.md#crates). The rules:

- **`conductor-core` has every decision rule and does no I/O.** It reads no
  file, no clock and no environment variable; the caller passes them in.
- **Each kind of I/O has its own crate:** `conductor-db` for SQLite,
  `conductor-herdr` for the Herdr socket.
- **The two programs are thin.** `conductor-cli` and `conductor-tui` read
  their input, call the crates above, and print or draw.
- **Code for one agent stays in its module.** What differs between Claude
  Code and Codex is behind the trait `Harness`, in
  `crates/conductor-core/src/agent/`. Shared code does not name an agent.
- **The database schema is frozen at version 1.** Do not edit
  `crates/conductor-db/schema.sql`. A change needs a new version and code
  that upgrades a file of the older version. The test
  `schema_of_version_1_is_frozen` fails if the file changes.

## Tests

- Tests are in the `tests/` folder of each crate, not in `src/`.
- Shared test support is in the crate `conductor-fixtures`: a temporary
  database, a mock of Herdr, a mock socket.
- Code that calls Herdr takes `&impl Client` and is tested with `MockClient`.
- A rule in `conductor-core` has one test for each of its cases.
- A test must not depend on a running Herdr or on a real agent.

## Code style

- Every public item has a doc comment. The build fails without one.
- Comments are short and say why, not what.
- Errors are enums made with `thiserror`, with the cause as their source.
- Library code has no `unwrap` or `expect`, unless a comment that starts
  with `// invariant:` says why it cannot fail.
- Text that a user reads is plain English in short sentences.

## Trying a change in Herdr

Use a throwaway Herdr with its own home, configuration and state, so that
your own sessions and agent settings are not touched. Build first, and start
it from a terminal outside Herdr:

```sh
cargo build --release

export K=/tmp/hc-try
mkdir -p $K/home/.claude $K/home/.codex
export HOME=$K/home XDG_CONFIG_HOME=$K XDG_STATE_HOME=$K/state
herdr --session try
```

Keep the folder path short: a long one makes the socket path too long, and
the server does not start.

Inside that Herdr, link the plugin with the full path of your clone, and open
the pane:

```sh
herdr plugin link /full/path/to/herdr-conductor
herdr plugin action invoke ocdbytes.conductor.toggle
```

When you are done, in the same terminal:

```sh
herdr session stop try
herdr session delete try
rm -rf $K
```

Then close that terminal, so that the three variables are gone.

## Documentation

Change the documents together with the behaviour:

- [Usage](docs/usage.md): what a user sees and types
- [Components](docs/components.md): the programs, the crates, the database
- [Protocol](docs/protocol.md): what happens at each hook
- [Probes](docs/probes.md): facts that were checked against Herdr and the
  agents, with the date. Add a section when you rely on a new one.

## Pull requests

- CI has to pass.
- Start the subject of a commit with its kind: `feat:`, `fix:`, `refactor:`,
  `test:` or `docs:`. A scope is welcome: `feat(tui): ...`.
- Say in the description what you checked by hand, and what you did not.

## License

The project is licensed under either of
[Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT),
at your option. A contribution that you submit is licensed in the same way,
without any additional terms or conditions.
