//! The cases of the agent benchmark, and the loop that runs them.

use std::env;
use std::fs;
use std::path::PathBuf;

use conductor_core::agent::AgentKind;
use serde_json::{Value, json};

use crate::agent::Side;
use crate::error::Error;
use crate::pair::{self, PairOutcome};
use crate::setup::Setup;
use crate::single::{self, SingleOutcome, Variant};
use crate::tasks::{PROJECTS, TASKS};

/// Which runs the benchmark does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Case {
    /// One agent; the decision is the only rule of the instructions file or
    /// of the bucket.
    Simple,
    /// One agent; the instructions file or the bucket has 30 other rules.
    Many,
    /// One agent; the decision is written after its session start.
    Late,
    /// One agent; the instructions file and the bucket name different
    /// functions.
    Conflict,
    /// Two Claude Code agents at the same time.
    Pairs,
    /// Two agents at the same time; the second one is Codex.
    PairsCodex,
}

impl Case {
    /// Returns the name of the case, as it is typed and as the results
    /// file is named.
    pub fn name(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Many => "many",
            Self::Late => "late",
            Self::Conflict => "conflict",
            Self::Pairs => "pairs",
            Self::PairsCodex => "pairs-codex",
        }
    }

    /// Returns the variants of a run with one agent, or none for a case with
    /// two agents.
    fn variants(self) -> Vec<Variant> {
        // The instructions file, the bucket with each of its two scopes,
        // and both.
        let sides = |many, late| {
            vec![
                Variant::with_file(many, late),
                Variant::with_plugin(false, many, late),
                Variant::with_plugin(true, many, late),
                Variant::with_plugin(false, many, late).and_file(),
            ]
        };
        match self {
            Self::Simple => [vec![Variant::WITHOUT], sides(false, false)].concat(),
            Self::Many => sides(true, false),
            Self::Late => sides(false, true),
            Self::Conflict => vec![Variant::CONFLICT],
            Self::Pairs | Self::PairsCodex => Vec::new(),
        }
    }
}

/// What the user asks the agent benchmark to do.
#[derive(Debug, Clone, clap::Args)]
pub struct Options {
    /// Which runs to do.
    #[arg(value_enum)]
    case: Case,
    /// Rounds. One round is every task in every condition of the case.
    #[arg(long, default_value_t = 1)]
    rounds: usize,
    /// Does only the runs of this side.
    #[arg(long, value_enum)]
    side: Option<Side>,
    /// Does one run only: the first one of the side, or without `--side`
    /// the first one that uses herdr-conductor.
    #[arg(long)]
    pilot: bool,
    /// The model of the Claude Code agents.
    #[arg(long, default_value = "sonnet")]
    model: String,
    /// Stops when Claude Code has reported this cost, in USD.
    #[arg(long, default_value_t = 40.0)]
    budget: f64,
    /// The folder for the scratch repositories, the database and the
    /// results. No folder above it may have an instructions file, such as
    /// `CLAUDE.md`: the agents would read it. The default is
    /// `herdr-conductor-benchmark` in the folder for temporary files.
    #[arg(long)]
    work: Option<PathBuf>,
}

/// One run that is still to do.
enum Planned {
    Single(&'static crate::tasks::Task, Variant, usize),
    Pair(&'static crate::tasks::Project, Side, usize),
}

impl Planned {
    /// Returns the side of the run.
    fn side(&self) -> Side {
        match self {
            Self::Single(_, variant, _) => variant.side(),
            Self::Pair(_, side, _) => *side,
        }
    }
}

/// Does the runs that `options` ask for. Prints a table, with one line
/// after each run, and then the totals and the file with the results.
///
/// # Errors
///
/// Returns an [`Error`] if the setup fails, if the hidden tests of a
/// project do not tell its reference solution from an empty project, or if
/// a run cannot be started or recorded.
pub fn run(options: &Options) -> Result<(), Error> {
    let case = options.case;
    let variants = case.variants();
    let second = if case == Case::PairsCodex {
        AgentKind::Codex
    } else {
        AgentKind::Claude
    };

    let mut plan = Vec::new();
    for round in 1..=options.rounds {
        if variants.is_empty() {
            for project in &PROJECTS {
                plan.extend(Side::ALL.map(|side| Planned::Pair(project, side, round)));
            }
        } else {
            for task in &TASKS {
                plan.extend(
                    variants
                        .iter()
                        .map(|variant| Planned::Single(task, *variant, round)),
                );
            }
        }
    }
    if let Some(side) = options.side {
        plan.retain(|planned| planned.side() == side);
    }
    if options.pilot {
        let first = plan
            .into_iter()
            .find(|planned| options.side.is_some() || planned.side().has_plugin());
        plan = first.into_iter().collect();
    }

    let default_work = || env::temp_dir().join("herdr-conductor-benchmark");
    let work = options.work.clone().unwrap_or_else(default_work);
    let setup = Setup::new(&work, &options.model)?;
    if variants.is_empty() {
        check_projects(&setup)?;
        println!("{}", PairOutcome::COLUMNS);
    } else {
        println!("{}", SingleOutcome::COLUMNS);
    }
    let results = setup.work().join(format!("results-{}.jsonl", case.name()));
    // What each agent printed is kept for a closer look. It names files of
    // this machine, so it is no part of the results.
    let events = setup.work().join(format!("events-{}", case.name()));
    fs::create_dir_all(&events).map_err(Error::file("create", &events))?;
    let mut lines: Vec<String> = Vec::new();
    let (mut runs, mut fit, mut total_cost) = (0, 0, 0.0);
    for planned in plan {
        if total_cost >= options.budget {
            println!(
                "stopped: the runs have cost {total_cost:.2} USD, and the limit is {:.2}",
                options.budget
            );
            break;
        }
        let (line, mut object, good, cost): (String, Value, bool, f64) = match planned {
            Planned::Single(task, variant, round) => {
                let outcome = single::run(&setup, task, variant, round)?;
                (
                    outcome.line(),
                    outcome.to_json(),
                    outcome.followed(),
                    outcome.cost(),
                )
            }
            Planned::Pair(project, side, round) => {
                let outcome = pair::run(&setup, project, side, second, round)?;
                (
                    outcome.line(),
                    outcome.to_json(),
                    outcome.passed(),
                    outcome.cost(),
                )
            }
        };
        println!("{line}");
        object["case"] = json!(case.name());
        lines.push(object.to_string());
        runs += 1;
        let tags: &[&str] = if variants.is_empty() {
            &["a", "b"]
        } else {
            &["b"]
        };
        for tag in tags {
            let printed = setup.work().join(format!("{tag}.result"));
            let _ = fs::copy(printed, events.join(format!("{runs:03}-{tag}.jsonl")));
        }
        fit += usize::from(good);
        total_cost += cost;
        // Written after every run, so that a stopped benchmark keeps them.
        fs::write(&results, lines.join("\n") + "\n").map_err(Error::file("write", &results))?;
    }
    println!(
        "{fit} of {runs} runs fit the decision of the other agent; {total_cost:.2} USD as Claude \
         Code reports it"
    );
    println!("results: {}", results.display());
    Ok(())
}

/// Checks the hidden tests of every project before tokens are spent: they
/// fail on the empty project and pass on its reference solution.
fn check_projects(setup: &Setup) -> Result<(), Error> {
    for project in &PROJECTS {
        let folder = setup.work().join("check");
        let _ = fs::remove_dir_all(&folder);
        pair::copy_tree(&project.folder().join("template"), &folder)?;
        let empty = pair::hidden_tests(project, &folder)?.0;
        pair::copy_tree(&project.folder().join("reference"), &folder)?;
        let (reference, line) = pair::hidden_tests(project, &folder)?;
        let _ = fs::remove_dir_all(&folder);
        if empty || !reference {
            return Err(Error::Setup(format!(
                "the hidden tests of the project {} do not tell its reference solution from \
                 an empty project: {line}",
                project.name()
            )));
        }
    }
    Ok(())
}
