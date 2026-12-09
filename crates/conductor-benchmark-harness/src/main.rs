//! The `herdr-conductor-benchmark` command.

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use conductor_benchmark_harness::cases::{self, Options};
use conductor_benchmark_harness::{Error, conductor_program, hook_cost};
use conductor_core::error::describe;

/// Measurements of herdr-conductor.
#[derive(Debug, Parser)]
#[command(name = "herdr-conductor-benchmark", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Runs real agents on small tasks: with nothing, with an instructions
    /// file, with herdr-conductor, and with both. Every run costs model
    /// tokens. It starts a Herdr session of its own.
    Agents(Options),
    /// Measures how long one call of the pre-tool hook takes, with 10, 100
    /// and 1,000 entries in the bucket.
    HookCost {
        /// Calls for each line of the table.
        #[arg(long, default_value_t = 50)]
        calls: usize,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("herdr-conductor-benchmark: {}", describe(&error));
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<(), Error> {
    match command {
        Command::Agents(options) => cases::run(&options),
        Command::HookCost { calls } => hook_cost::run(&conductor_program()?, calls),
    }
}
