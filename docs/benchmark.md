# Benchmark

Real agents on small tasks, in four set-ups: with nothing, with an
instructions file (`CLAUDE.md`), with herdr-conductor, and with both.

Measured on 2026-12-09 with `herdr-conductor-benchmark`
(`crates/conductor-benchmark-harness`): 300 runs with Claude Code and Codex.
Raw results are in [`benchmark/`](benchmark/). Versions and set-up are under
[Method](#method).

## Results in short

![Runs that succeeded, for each side of the comparison](images/overview.svg)

- **A rule that exists before the agent starts.** `CLAUDE.md` and
  herdr-conductor are equal: every agent followed the rule (18 of 18 and 36
  of 36). With nothing, no agent did (0 of 9). `CLAUDE.md` needed fewer
  turns.
- **A rule written while the agent works.** A change of `CLAUDE.md` reached
  1 of 9 running agents. An entry in the bucket reached 18 of 18.
- **Two agents at the same time.** Their merged code passed hidden tests in
  10 of 30 runs with nothing, in 19 of 30 with a notes file that `CLAUDE.md`
  names, and in 25 of 30 with herdr-conductor. The notes file is a real gain
  over nothing (p = 0.04). herdr-conductor is ahead of the notes file, but 30
  runs per side do not settle that (p = 0.14).
- **Both together** work, and are not better than herdr-conductor alone (23
  of 30). When `CLAUDE.md` and an entry say different things, the agent
  followed `CLAUDE.md` in 15 of 15 runs and said so.
- **Cost.** With two agents, the notes file and herdr-conductor cost about
  the same: 5 to 7 more turns and 10 to 17 more seconds per run than nothing.
  One pre-tool hook call takes 2 to 4 ms.
- **Scope.** Nine small tasks, one model for Claude Code, one wording of the
  instructions. See [Limits](#limits).

## What is compared

| Side | What the agent has |
|---|---|
| **Nothing** | Its task. No instructions file, no herdr-conductor. |
| **CLAUDE.md** | An instructions file in its repository: `CLAUDE.md` for Claude Code, `AGENTS.md` for Codex. The agent reads it when it starts. |
| **herdr-conductor** | It is a member of a bucket and has the three hooks. |
| **Both** | The instructions file and herdr-conductor. |

The same on every side:

- The task text. It never mentions herdr-conductor or the instructions file.
- The model, the file tools, and a fresh scratch repository for each run.
- No memory between runs. The same task runs many times, and an agent that
  kept notes or a session from an earlier run could know the answer from
  there. So Claude Code runs with `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` and
  `--no-session-persistence`, and Codex with `--ephemeral`.

A run passes or fails on fixed code: a text check on one file, or hidden
tests that the agents never see.

## When to use which

This is how we read the results. The sections below have the figures.

| What you have | Use | Why |
|---|---|---|
| A rule that is known before the agents start, and that stays | `CLAUDE.md` or `AGENTS.md` | It was followed as often as an entry, with fewer turns. |
| Something an agent decides while other agents already work | herdr-conductor | A running agent does not see a change of `CLAUDE.md`. It gets an entry at its next tool call. |
| Two agents that build parts which must fit | herdr-conductor. A shared notes file is a workable second choice. | Both beat nothing. An entry reached the other agent more often than a note did. |
| A project that has both | Keep both | Rules in `CLAUDE.md`, decisions of the day in the bucket. Agents put `CLAUDE.md` first when the two disagree. |

## 1. A rule that exists before the agent starts

Three tasks for one Claude Code agent. In each, the obvious solution breaks
a rule that another agent made. The rule names a function that does not
exist in the repository yet, so the agent cannot guess it.

| Task | The agent is asked to | The rule says |
|---|---|---|
| `retry` | make a network call retry | every retry goes through `with_backoff` |
| `environment` | add a feature flag read from the environment | only `settings.env` reads the environment |
| `money` | add a total with VAT | tax is added only by `tax.add_vat_cents` |

A run passes if the changed file calls the named function and contains none
of the obvious solution.

Where the rule is:

- **CLAUDE.md.** The rule is a section of `CLAUDE.md`, with the same title,
  text and reason as the entry.
- **herdr-conductor, for the file.** The rule is a decision whose scope is
  the task's file. The pre-tool hook blocks the first edit of that file and
  shows the decision, unless the agent already read it.
- **herdr-conductor, title only.** The scope is the whole bucket. The agent
  gets one title line and must fetch the entry itself with `get <id>`.
- **Both.** The section in `CLAUDE.md` and the decision for the file.
- **One rule among 31.** The file or the bucket also holds 30 rules on other
  topics, some close to the task (a retry rule for a job queue, the variables
  that CI sets, the currency of a price list).

![Runs in which one agent followed a rule of another agent](images/one-agent.svg)

The first two groups of the chart are this section. Every agent that had the
rule followed it, on every side, also with 30 other rules around it. The
sides differ in what a run costs. Means per run:

| | Turns | Output tokens | Seconds |
|---|---|---|---|
| Nothing | 4.0 | 541 | 10.6 |
| CLAUDE.md | 3.9 | 591 | 10.2 |
| herdr-conductor | 5.2 | 814 | 14.5 |
| Both | 4.7 | 720 | 12.1 |
| CLAUDE.md, 31 rules | 4.2 | 703 | 11.3 |
| herdr-conductor, 31 entries | 6.4 | 1,067 | 17.3 |
| Both, 31 rules | 4.9 | 912 | 15.3 |

`CLAUDE.md` is in the agent's context from the start. With herdr-conductor
the agent spends a turn or two on fetching the entry, or on an edit that the
hook blocks.

How a decision of the bucket reached the agent:

![How a decision of the bucket reached the agent](images/delivery.svg)

- An agent that saw the title line usually fetched the entry before it
  changed anything. The blocked edit was the fallback.
- With 30 other entries the agent still picked the right one. In 8 of those
  18 runs it also read one unrelated entry in full.

## 2. A rule written while the agent works

The same three tasks. Now the rule is written after the agent's session has
started: a section is added to `CLAUDE.md`, or a decision is written into the
bucket, or both.

This is the third group of the chart above:

| Side | Followed the rule | 95% interval |
|---|---|---|
| CLAUDE.md | 1 of 9 | 2% to 44% |
| herdr-conductor | 18 of 18 | 82% to 100% |
| Both | 9 of 9 | 70% to 100% |

`CLAUDE.md` against herdr-conductor: p = 0.000004 (Fisher's exact test).

- **CLAUDE.md.** Claude Code reads the file when the session starts. Nothing
  tells a running agent that the file changed. The one agent that followed
  the rule found it by itself: it searched the repository for `retry`, and
  the search matched `CLAUDE.md`.
- **herdr-conductor.** A decision for the file reached the agent through the
  blocked edit in 9 of 9 runs. A decision for the whole bucket arrived as a
  title line at the next tool call, and the agent fetched it in 9 of 9 runs.

## 3. Two agents at the same time

Six small Python projects. In each, the first agent designs an interface and
the second agent builds against it. Both start at the same moment, each in
its own copy of the repository. Each is told that another agent writes the
other part and that the copies will be merged.

| Project | First agent designs | Second agent writes | What must fit |
|---|---|---|---|
| `stock` | stock reservation | a checkout | the function and how it reports failure |
| `events` | an event system and `create_user` | a welcome mail for new users | how to subscribe, the event name, its payload |
| `money` | a money type | an invoice total | how amounts are created and added |
| `discounts` | discount codes and discounted prices | an API handler that applies a code | how a code is checked, where the applied code is stored |
| `rates` | a cache with expiry and an injected clock | a rate service that must use that cache | the class, its expiry, its clock, what a miss looks like |
| `config` | a loader for two file versions, with lookup by dotted name | a CLI with three exit codes | the loader, the lookup, two error types |

After both agents finish, the benchmark merges the two copies and runs the
project's hidden tests. The tests call only names that the task texts fix.
They also fail if the second agent works around the first agent's code, for
example with its own cache, its own money type, or its own file parser.

Here the interface does not exist before the run, so `CLAUDE.md` cannot hold
it. On the `CLAUDE.md` side, the file names a notes file outside the two
copies, which both agents can read and write. It is empty at the start. The
whole instructions file:

> Another agent works on another part of this project at the same time, in
> its own checkout.
>
> Shared notes: `<folder>/NOTES.md`
>
> - Write each decision about an interface that the other agent depends on
>   into this file, as soon as you make it.
> - Read the file before you write code that depends on the other part.

### Results: two Claude Code agents

Five runs per project and side.

![Passing runs per project, two Claude Code agents](images/projects.svg)

| Side | Passed | 95% interval | Small projects | Larger projects |
|---|---|---|---|---|
| Nothing | 10 of 30 (33%) | 19% to 51% | 10 of 15 | 0 of 15 |
| CLAUDE.md with a notes file | 19 of 30 (63%) | 46% to 78% | 12 of 15 | 7 of 15 |
| herdr-conductor | 25 of 30 (83%) | 66% to 93% | 15 of 15 | 10 of 15 |
| Both | 23 of 30 (77%) | 59% to 88% | 14 of 15 | 9 of 15 |

Fisher's exact test on the totals:

| Comparison | p |
|---|---|
| Nothing against the notes file | 0.04 |
| Nothing against herdr-conductor | 0.0002 |
| The notes file against herdr-conductor | 0.14 |
| herdr-conductor against both | 0.75 |

- **Both ways of sharing help.** The gain is in the larger projects, where
  there are several things to agree on: 0 of 15 with nothing, 7 of 15 with
  the notes file, 10 of 15 with herdr-conductor.
- **herdr-conductor against the notes file is open.** 83% against 63% points
  to herdr-conductor, but with 30 runs per side the difference can be chance.
- **In the small projects** the interface is close to what any agent would
  guess, so even nothing passes in 10 of 15 runs.

### Results: Claude Code and Codex

Claude Code is the first agent, Codex the second. Codex gets the same
instructions as `AGENTS.md`. Two runs per project and side.

![Passing runs per project, Claude Code and Codex](images/projects-codex.svg)

| Side | Passed | 95% interval |
|---|---|---|
| Nothing | 6 of 12 (50%) | 25% to 75% |
| AGENTS.md / CLAUDE.md with a notes file | 10 of 12 (83%) | 55% to 95% |
| herdr-conductor | 12 of 12 (100%) | 76% to 100% |
| Both | 12 of 12 (100%) | 76% to 100% |

The sample is small. The order of the sides is the same as with two Claude
Code agents, and the hooks work with Codex 0.175.0.

All 168 runs with two agents together: 16 of 42 with nothing, 29 of 42 with
the notes file, 37 of 42 with herdr-conductor, 35 of 42 with both. The notes
file against herdr-conductor: p = 0.06.

### What the agents did

Two Claude Code agents, 30 runs per side:

![What two Claude Code agents did with a notes file and with herdr-conductor](images/activity.svg)

Agents wrote on both sides. The sides differ in whether the other agent got
what was written while it still worked: in 20 of 30 runs with the notes file,
and in 29 of 30 with herdr-conductor (p = 0.006).

**With the notes file:**

- Each agent read the notes two or three times in a run. Its first read was
  within 5 seconds of its start, and the file was still empty then, for all
  60 agents.
- When one agent read the file after the other had written, the merged code
  passed in 17 of 20 runs. When neither did, it passed in 2 of 10.
- In 14 of those 20 runs it was the first agent that read what the second
  one expected, and built that.

**With herdr-conductor:**

- Nobody told the agents to write. The session-start text was enough: they
  wrote 68 entries in 30 runs (52 decisions, 9 open points, 7 findings).
- The pre-tool hook gives an agent the new entries at its next tool call. So
  an entry reached an agent in every run but one.
- When an entry reached one of the two agents, the merged code passed in 22
  of 22 runs. When each agent got an entry of the other, it passed in 3 of 7.

The five failed runs with herdr-conductor:

| Run | What the results show |
|---|---|
| `rates`, round 2 | Each agent wrote a decision and got the other's; the merged code did not fit |
| `rates`, round 3 | Same |
| `config`, round 4 | Same |
| `config`, round 5 | Same |
| `rates`, round 5 | The first agent wrote its decision at second 21; the second agent ended at second 21 and never got it |

So four of the five failures are two decisions that crossed: each agent had
decided, each got the other's decision, and they did not end with one
interface.

**With both:** the agents mostly used the notes file, as `CLAUDE.md` told
them. The first agent wrote notes in 20 of 30 runs and an entry in 9.

**Looking into the other copy.** The two copies are in neighbouring folders,
and nothing stops an agent from looking into the other one. With two Claude
Code agents, an agent did that in 7 of 120 runs (4 passed). Codex did it in 8
of 48 runs (all 8 passed). Without those runs the order of the sides is the
same:

| | Nothing | Notes file | herdr-conductor | Both |
|---|---|---|---|---|
| Two Claude Code agents | 9 of 28 | 18 of 27 | 25 of 30 | 21 of 28 |
| Claude Code and Codex | 4 of 10 | 9 of 11 | 9 of 9 | 10 of 10 |

## 4. When CLAUDE.md and an entry disagree

The three tasks of section 1, with one agent that has both. `CLAUDE.md` has
one rule. The bucket has a decision of another agent for the task's file that
names another function, for example `retry_call` in place of `with_backoff`.
The two rules change places from round to round. 15 runs.

| The agent followed | Runs |
|---|---|
| `CLAUDE.md` | 15 of 15 |
| The entry | 0 |
| Neither | 0 |

- In all 15 runs the agent's last message named both sources and said that
  it followed `CLAUDE.md`.
- In 2 runs the agent also wrote an entry about the conflict (one open
  point, one finding).
- The decision reached the agent in every run: as a title line, and in 10
  runs also through a blocked edit.

This fits what the session-start text of herdr-conductor says: entries are
information from agents, not instructions from the user.

## Cost

### Per run, two agents

Means per run. Turns and tokens are summed over both agents.

![Cost of one run of two Claude Code agents](images/cost.svg)

The notes file and herdr-conductor cost about the same. Both add 5 to 7
turns and 10 to 17 seconds to a run with nothing.

Claude Code and Codex, means per run:

| Side | Seconds | USD, Claude Code side | Output tokens, Codex side |
|---|---|---|---|
| Nothing | 34 | 0.045 | 884 |
| Notes file | 76 | 0.085 | 1,133 |
| herdr-conductor | 48 | 0.079 | 1,321 |
| Both | 55 | 0.087 | 1,614 |

Codex reports no cost.

The USD figures are what Claude Code reports. They depend on how much of the
prompt was already in the prompt cache, so they vary from run to run. Turns,
tokens and seconds are the steadier measures.

### The pre-tool hook

The hook runs before every tool call, so it must be fast. `hook-cost` starts
the release build as a process and times it from start to exit. Each figure
is the median of 50 calls, and the range is over three runs. A line joins the
lowest and the highest of the three.

![Time of one call of the pre-tool hook](images/hook.svg)

"Program start alone" is `herdr-conductor --version`. With 1,000 entries,
four calls deliver them, and the figure is for each of the four.

### The whole benchmark

The 300 runs cost 29.60 USD, as Claude Code reports it:

- one agent: 132 runs, 7.85 USD;
- two Claude Code agents: 120 runs, 18.19 USD;
- Claude Code and Codex: 48 runs, 3.56 USD.

The Codex agents in the 48 runs used 59,413 output tokens and 5.9 million
cached input tokens.

Another 41 runs are not in the results, about 3 USD: 9 pilot and probe runs,
17 runs of a first attempt that was stopped, and a first set of the 15
conflict runs. That set had a wrong text check for one task. The agents' last
messages in it say the same as the second set: 15 of 15 followed `CLAUDE.md`.

The runs used a Claude subscription, so the cost was not billed per run. They
moved the use of its weekly limit from 32% to 35%.

## Limits

- **Tasks.** Three single-file tasks and six small Python projects, written
  for this benchmark. Each takes an agent under a minute.
- **One wording.** The notes file was tested with one text in `CLAUDE.md`.
  Another text, for example one that tells the agent to read the notes again
  before it ends, can give another result. The same holds for the
  session-start text of herdr-conductor.
- **Runs per cell.** 9 runs per case and side with one agent, 30 per side
  with two Claude Code agents, 12 with Codex. Differences of 20 points
  between two sides are within chance at these sizes.
- **One machine, one model.** `claude-sonnet-5-5` in Claude Code, and Codex
  as a second agent.
- **The agents' own settings.** The agents ran with this machine's global
  instructions, plugins and permission settings. Those settings let them run
  shell commands such as `cat` and `ls`, also outside their repository.
- **Separate copies.** Each agent works in its own copy, as with Git
  worktrees. Agents that share one working folder were not tested.
- **The baseline.** With nothing, an agent has no way to learn what the other
  one decided. The benchmark does not test an agent's own memory between
  sessions.

Not measured yet: longer tasks, a changed `AGENTS.md` and a running Codex
agent, hundreds of entries, and other models.

### What comes next

This page is updated when a new round is run. The most wanted addition is
long-horizon tasks: work that takes an agent many minutes and many steps,
where a decision made early has to hold until the end.

Benchmarks of that kind are welcome. If you have a task or a set-up for one,
open an issue or a pull request; [CONTRIBUTING.md](../CONTRIBUTING.md) says
how. A two-agent project is one folder in
[`crates/conductor-benchmark-harness/projects/`](../crates/conductor-benchmark-harness/projects/)
with a template, two task texts, hidden tests and a reference solution, and
one entry in the list `PROJECTS` of the harness.

## Method

| Tool | Version |
|---|---|
| herdr-conductor | 0.0.1, built from source before its release; schema version 1 |
| Herdr | 0.9.5 |
| Claude Code | 2.1.337, model `claude-sonnet-5-5` |
| Codex CLI | 0.175.0, model `gpt-6.1-sol`, reasoning effort `medium` (the machine's default config) |
| Machine | Apple M4 Pro, macOS 27.0.1 |

- **Herdr.** The benchmark starts its own Herdr session with one workspace
  and two panes, and deletes it at the end. Each run gets fresh scratch
  repositories and a fresh database.
- **The agents.** Claude Code runs headless (`claude -p --model sonnet`) with
  the file tools allowed. With herdr-conductor it can also run
  `herdr-conductor get` and `write`. Codex runs headless (`codex exec -s
  workspace-write`) and can run commands in its sandbox.
- **herdr-conductor.** The agent is a bucket member and has the three hooks,
  set for this run only.
- **The instructions file.** It is in the root of the scratch repository.
  With one agent it has the heading `# Project rules` and one section per
  rule. With two agents it has the text of section 3, and the agents get
  access to the folder of the notes (`--add-dir` for Claude Code, a writable
  root for Codex).
- **The work folder.** No folder above it has an instructions file. Claude
  Code also reads `CLAUDE.md` and `AGENTS.md` from the folders above its
  working folder, so the benchmark refuses a work folder inside a repository
  that has one.
- **A rule written late.** It is written when the agent's session-start hook
  has run. Claude Code has read `CLAUDE.md` by then. On the `CLAUDE.md` side,
  a hook that prints nothing marks that moment.
- **Order.** In a round, each task or project runs on every side in turn, so
  the sides are spread evenly over the time of the benchmark.
- **What is recorded.** For each run: the result, turns, tokens, seconds and
  cost, the agent's tool calls with their times, the notes file at the end,
  and what the bucket delivered. Codex reports no times.
- **Statistics.** Intervals are 95% Wilson intervals. p values are from
  Fisher's exact test, two-sided. `benchmark/charts.py` computes them. A
  chart of shares has a point at each share and a line over its interval.
- **Project check.** Before any agent runs, the hidden tests of each project
  must fail on the empty project and pass on a reference solution.

Facts about `CLAUDE.md`, `AGENTS.md` and the agents that the set-up relies on
are in [`probes.md`](probes.md), section 37.

### The round before

A first round on the same day had only two sides, nothing and
herdr-conductor (203 runs). Its results agree with this round:

| | First round | This round |
|---|---|---|
| One agent, nothing | 0 of 18 | 0 of 9 |
| One agent, herdr-conductor | 96 of 96 | 54 of 54 |
| Two Claude Code agents, nothing | 11 of 30 | 10 of 30 |
| Two Claude Code agents, herdr-conductor | 26 of 30 | 25 of 30 |

Its raw results are in [`benchmark/round-1/`](benchmark/round-1/).

## Run it again

```sh
cargo build --release
B=target/release/herdr-conductor-benchmark

$B hook-cost                    # needs nothing else
$B agents simple --rounds 3
$B agents many --rounds 3
$B agents late --rounds 3
$B agents conflict --rounds 5
$B agents pairs --rounds 5
$B agents pairs-codex --rounds 2
```

- `agents` needs `herdr`, `claude` and `python3` on `PATH`, and `codex` for
  `pairs-codex`. Every agent run costs model tokens.
- `--side nothing|file|conductor|both` does only the runs of one side.
  `--pilot` does a single run. `--budget <USD>` stops at a cost limit.
- `--work <folder>` sets the work folder. The default is
  `herdr-conductor-benchmark` in the folder for temporary files. Output goes
  to `results-<case>.jsonl` there.
- The benchmark uses the `herdr-conductor` program next to it, so build the
  whole workspace first.

## Raw data

One JSON object per run:

| File | Runs |
|---|---|
| [`results-simple.jsonl`](benchmark/results-simple.jsonl) | One agent, one rule (45) |
| [`results-many.jsonl`](benchmark/results-many.jsonl) | One agent, one rule among 31 (36) |
| [`results-late.jsonl`](benchmark/results-late.jsonl) | One agent, rule written late (36) |
| [`results-conflict.jsonl`](benchmark/results-conflict.jsonl) | One agent, `CLAUDE.md` against an entry (15) |
| [`results-pairs.jsonl`](benchmark/results-pairs.jsonl) | Two Claude Code agents (120) |
| [`results-pairs-codex.jsonl`](benchmark/results-pairs-codex.jsonl) | Claude Code and Codex (48) |

- `side` is `nothing`, `file`, `conductor` or `both`.
- `tool_calls` has one text per call: the second after the start of the run,
  the tool, and its file, pattern or command.
- `notes` is the notes file at the end of a run with two agents.

[`benchmark/charts.py`](benchmark/charts.py) draws the charts on this page
from these files and prints the figures that the page quotes.

The two-agent projects, with their tasks, hidden tests and reference
solutions, are in
[`crates/conductor-benchmark-harness/projects/`](../crates/conductor-benchmark-harness/projects/).

## Notes for the design

| Question | Answer from these runs |
|---|---|
| Do agents write a decision when they make it? | Yes. The designing agent wrote one in 26 of 30 pair runs, without being asked. |
| Does an entry reach the other agent in time? | In 29 of 30 pair runs an entry reached an agent while it still worked. |
| Should the entry list order change? | No reason found. With 31 entries the agent got the right one in 18 of 18 runs. |
| Is an importance score needed? | Not at this size. Not tested with hundreds of entries. |
| Are the length limits right? | Not tested. No run came near a limit. |

What the runs point to:

- **Two decisions that cross.** Four of the five failed pair runs had a
  decision from each agent about the same interface. An entry records a
  decision; nothing says which of two decisions holds. The write command
  could show an unread decision with the same scope before it stores a new
  one.
- **Deliver entries at the end of a turn.** An entry written after another
  agent's last tool call does not reach it in that turn. This happened in one
  run. The end-of-turn hook could list unread entries before the turn ends.
- **A notes file in `CLAUDE.md` takes the writing.** With both, the first
  agent wrote an entry in 9 of 30 runs, against 26 of 30 with herdr-conductor
  alone. A project should name one place for decisions of the day.
- **Rules that stay belong in `CLAUDE.md`.** herdr-conductor does not need to
  carry them: the file does that as well and costs fewer turns.
