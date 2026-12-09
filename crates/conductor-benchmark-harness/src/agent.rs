//! Starting one agent for one run, and reading what it reports.

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use conductor_core::agent::{AgentKind, HOOKS};
use conductor_core::install::with_hooks;
use serde_json::{Value, json};

use crate::error::Error;

/// What the agents of a run have for learning what another agent decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Side {
    /// Neither an instructions file nor herdr-conductor.
    Nothing,
    /// An instructions file in the repository.
    File,
    /// herdr-conductor: a bucket and the hooks.
    Conductor,
    /// The instructions file and herdr-conductor.
    Both,
}

impl Side {
    /// Every side, in the order of the runs.
    pub const ALL: [Self; 4] = [Self::Nothing, Self::File, Self::Conductor, Self::Both];

    /// Returns the name of the side, as it is typed and as the results have
    /// it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::File => "file",
            Self::Conductor => "conductor",
            Self::Both => "both",
        }
    }

    /// Tells whether the repository has an instructions file.
    pub fn has_file(self) -> bool {
        matches!(self, Self::File | Self::Both)
    }

    /// Tells whether the agents have herdr-conductor.
    pub fn has_plugin(self) -> bool {
        matches!(self, Self::Conductor | Self::Both)
    }
}

/// Returns the name of the file with instructions for a project that an
/// agent of `kind` reads when it starts.
pub fn instructions_file(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Codex => "AGENTS.md",
        _ => "CLAUDE.md",
    }
}

/// One agent of a run.
#[derive(Debug, Clone, Copy)]
pub struct Launch<'a> {
    kind: AgentKind,
    tag: &'a str,
    repo: &'a Path,
    prompt: &'a str,
    /// The `herdr-conductor` program and the folder of its database.
    plugin: Option<(&'a Path, &'a Path)>,
    /// A folder outside the repository that the agent may read and write.
    shared: Option<&'a Path>,
    start_marker: bool,
    model: &'a str,
}

impl<'a> Launch<'a> {
    /// Describes an agent of `kind` that works on `prompt` in the repository
    /// `repo`, without herdr-conductor. `tag` names its files in the work
    /// folder, and `model` is the model of a Claude Code agent.
    pub fn new(
        kind: AgentKind,
        tag: &'a str,
        repo: &'a Path,
        prompt: &'a str,
        model: &'a str,
    ) -> Self {
        Self {
            kind,
            tag,
            repo,
            prompt,
            plugin: None,
            shared: None,
            start_marker: false,
            model,
        }
    }

    /// Gives the agent the hooks and the commands of the `herdr-conductor`
    /// at `program`, whose database is in the folder `state`.
    #[must_use]
    pub fn with_plugin(mut self, program: &'a Path, state: &'a Path) -> Self {
        self.plugin = Some((program, state));
        self
    }

    /// Lets the agent read and write the folder `shared`, which is outside
    /// its repository.
    #[must_use]
    pub fn with_shared(mut self, shared: &'a Path) -> Self {
        self.shared = Some(shared);
        self
    }

    /// Makes a Claude Code agent without herdr-conductor write
    /// `<tag>.started` into the work folder when its session starts. With
    /// herdr-conductor, the bucket has that time.
    #[must_use]
    pub fn with_start_marker(mut self) -> Self {
        self.start_marker = true;
        self
    }

    /// Writes the program that runs the agent into `work`, and returns its
    /// path. The agent writes `<tag>.done` into `work` when it ends, and its
    /// result into `<tag>.result`.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if a file cannot be written, or if the harness
    /// cannot start an agent of this kind.
    pub fn script(&self, work: &Path) -> Result<PathBuf, Error> {
        let tag = self.tag;
        let prompt = work.join(format!("{tag}.prompt.txt"));
        fs::write(&prompt, self.prompt).map_err(Error::file("write", &prompt))?;
        for ending in ["done", "result", "stderr.txt", "started"] {
            let _ = fs::remove_file(work.join(format!("{tag}.{ending}")));
        }
        let command = match self.kind {
            AgentKind::Claude => self.claude(work)?,
            AgentKind::Codex => self.codex(work),
            other => return Err(Error::Setup(format!("the harness cannot start {other}"))),
        };
        let folder = work.display();
        let script = format!(
            "#!/bin/sh\n\
             # One agent of a benchmark run. It works in its own scratch repository.\n\
             cd '{repo}' || exit 1\n\
             {command} \\\n  \
             < /dev/null > '{folder}/{tag}.result' 2> '{folder}/{tag}.stderr.txt'\n\
             echo \"exit $?\" > '{folder}/{tag}.done'\n",
            repo = self.repo.display(),
        );
        let file = work.join(format!("{tag}.sh"));
        fs::write(&file, script).map_err(Error::file("write", &file))?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700))
            .map_err(Error::file("change the mode of", &file))?;
        Ok(file)
    }

    /// Returns the command line of a headless Claude Code run. It has the
    /// file tools and, with herdr-conductor, the `get` and `write` commands.
    fn claude(&self, work: &Path) -> Result<String, Error> {
        let (folder, tag) = (work.display(), self.tag);
        let mut tools = String::from("\"Read\" \"Edit\" \"Write\" \"Glob\" \"Grep\"");
        let mut settings = String::new();
        if let Some((program, _)) = self.plugin {
            let program = program.display().to_string();
            // invariant: `{}` is JSON, and it has no part of another shape.
            let hooks = with_hooks("{}", &HOOKS, AgentKind::Claude, &program)
                .expect("hooks can be added to an empty object");
            let file = work.join(format!("{tag}.settings.json"));
            fs::write(&file, hooks).map_err(Error::file("write", &file))?;
            settings = format!("--settings '{}' ", file.display());
            tools.push_str(&format!(
                " \"Bash({program} get:*)\" \"Bash({program} write:*)\""
            ));
        } else if self.start_marker {
            // A hook that prints nothing: the agent does not see it.
            let command = format!("touch '{folder}/{tag}.started'");
            let hooks = json!({
                "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": command}]}]}
            });
            let file = work.join(format!("{tag}.settings.json"));
            fs::write(&file, hooks.to_string()).map_err(Error::file("write", &file))?;
            settings = format!("--settings '{}' ", file.display());
        }
        let shared = self.shared.map_or_else(String::new, |shared| {
            format!("--add-dir '{}' ", shared.display())
        });
        // Without auto memory: a run must not learn from the run before.
        Ok(format!(
            "CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 claude -p \"$(cat '{folder}/{tag}.prompt.txt')\" \\\n  \
             --model '{model}' {settings}{shared}--allowedTools {tools} \\\n  \
             --output-format stream-json --verbose --no-session-persistence",
            model = self.model,
        ))
    }

    /// Returns the command line of a headless Codex run. Its sandbox lets it
    /// write the repository, the shared folder and, with herdr-conductor,
    /// the database.
    fn codex(&self, work: &Path) -> String {
        let (folder, tag) = (work.display(), self.tag);
        let mut plugin = String::new();
        let mut writable = Vec::new();
        if let Some((program, state)) = self.plugin {
            // The hooks are given for this run only, so the configuration of
            // the user is not changed and no trust is stored.
            plugin.push_str("--dangerously-bypass-hook-trust ");
            let program = program.display().to_string();
            for hook in &HOOKS {
                let line = hook.command_line(&program, AgentKind::Codex);
                plugin.push_str(&format!(
                    "\\\n  -c 'hooks.{}=[{{hooks=[{{type=\"command\",command=\"{line}\",timeout=10}}]}}]' ",
                    hook.event()
                ));
            }
            writable.push(state);
        }
        writable.extend(self.shared);
        if !writable.is_empty() {
            let roots: Vec<String> = writable
                .iter()
                .map(|root| format!("\"{}\"", root.display()))
                .collect();
            plugin.push_str(&format!(
                "\\\n  -c 'sandbox_workspace_write.writable_roots=[{}]' ",
                roots.join(",")
            ));
        }
        format!(
            "codex exec -s workspace-write --skip-git-repo-check --ephemeral \\\n  \
             -c 'model_reasoning_effort=\"medium\"' {plugin}\\\n  \
             --json \"$(cat '{folder}/{tag}.prompt.txt')\""
        )
    }
}

/// What an agent reports about its run.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    cost: f64,
    turns: f64,
    output_tokens: f64,
    cached_tokens: f64,
    /// The last message of a Claude Code agent.
    message: String,
    calls: Vec<ToolCall>,
    /// What the tools gave back, as one text.
    results: String,
    error: Option<String>,
}

/// One tool call of an agent.
#[derive(Debug, Clone, PartialEq)]
struct ToolCall {
    /// The time of the call as seconds of its day, if the agent reports it.
    at: Option<f64>,
    name: String,
    /// The file, the pattern or the command of the call.
    target: String,
}

/// Returns the seconds of the day of a time such as
/// `2026-12-09T12:01:25.962Z`.
// ponytail: the day is not read, so a run must be shorter than a day.
fn seconds_of_day(timestamp: &str) -> Option<f64> {
    let time = timestamp.split_once('T')?.1.trim_end_matches('Z');
    let mut parts = time.splitn(3, ':').map(str::parse::<f64>);
    let (hours, minutes, seconds) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

impl Report {
    /// Returns the cost in USD as Claude Code reports it. Codex reports
    /// none, so it is 0 for a Codex agent.
    pub fn cost(&self) -> f64 {
        self.cost
    }

    /// Returns the turns of a Claude Code agent, or the completed items of
    /// a Codex agent.
    pub fn turns(&self) -> f64 {
        self.turns
    }

    /// Returns the output tokens of the run.
    pub fn output_tokens(&self) -> f64 {
        self.output_tokens
    }

    /// Returns the input tokens that were read from the cache.
    pub fn cached_tokens(&self) -> f64 {
        self.cached_tokens
    }

    /// Returns the last message of a Claude Code agent. It is empty for a
    /// Codex agent.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the tool calls of the agent in order, each as
    /// `<second> <tool> <target>`. The second counts from `start`, and is
    /// `?` if the agent reports no time. A path below `work` is given from
    /// `work`. A path in the home folder of the user is given as the name of
    /// its file only: the results are public.
    pub fn tool_calls(&self, start: SystemTime, work: &Path) -> Vec<String> {
        let start = start
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0.0, |time| time.as_secs_f64() % 86_400.0);
        let work = format!("{}/", work.display());
        let home = env::var("HOME").unwrap_or_default();
        let in_home =
            |word: &str| word.contains("~/") || (!home.is_empty() && word.contains(&home));
        self.calls
            .iter()
            .map(|call| {
                let second = call.at.map_or_else(
                    || "?".to_owned(),
                    |at| format!("{:.0}", (at - start).rem_euclid(86_400.0)),
                );
                let target = call.target.replace(&work, "");
                let words: Vec<&str> = target
                    .split(' ')
                    .map(|word| match word.rsplit_once('/') {
                        Some((_, name)) if in_home(word) => name,
                        _ => word,
                    })
                    .collect();
                let target: String = words.join(" ").chars().take(160).collect();
                format!("{second} {} {target}", call.name)
            })
            .collect()
    }

    /// Tells whether a tool gave `text` back to the agent.
    pub fn got_from_a_tool(&self, text: &str) -> bool {
        self.results.contains(text)
    }

    /// Returns why the run has no usable result, if it has none.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Reads the result that the agent `tag` wrote into `work`.
    pub fn read(work: &Path, tag: &str, kind: AgentKind) -> Self {
        let text = fs::read_to_string(work.join(format!("{tag}.result"))).unwrap_or_default();
        match kind {
            AgentKind::Codex => Self::of_codex(&text),
            _ => Self::of_claude(&text),
        }
    }

    /// Returns the report of a run that gave no result, for `reason`.
    pub fn failed(reason: impl Into<String>) -> Self {
        Self {
            cost: 0.0,
            turns: 0.0,
            output_tokens: 0.0,
            cached_tokens: 0.0,
            message: String::new(),
            calls: Vec::new(),
            results: String::new(),
            error: Some(reason.into()),
        }
    }

    /// Reads the events that `claude -p --output-format stream-json`
    /// prints, one in each line. The last one is the result.
    pub fn of_claude(text: &str) -> Self {
        let events: Vec<Value> = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let Some(result) = events.iter().rfind(|event| event["type"] == "result") else {
            return Self::failed("Claude Code printed no result");
        };
        let mut calls = Vec::new();
        let mut results = String::new();
        for event in &events {
            let content = &event["message"]["content"];
            if event["type"] == "user" {
                // As JSON: the text of a result is searched, not shown.
                results.push_str(&content.to_string());
            }
            let at = event["timestamp"].as_str().and_then(seconds_of_day);
            for part in content.as_array().into_iter().flatten() {
                if event["type"] == "assistant" && part["type"] == "tool_use" {
                    let input = &part["input"];
                    let target = ["file_path", "pattern", "command", "path"]
                        .iter()
                        .find_map(|name| input[name].as_str())
                        .unwrap_or_default();
                    calls.push(ToolCall {
                        at,
                        name: part["name"].as_str().unwrap_or_default().to_owned(),
                        target: target.to_owned(),
                    });
                }
            }
        }
        let number = |value: &Value| value.as_f64().unwrap_or(0.0);
        Self {
            cost: number(&result["total_cost_usd"]),
            turns: number(&result["num_turns"]),
            output_tokens: number(&result["usage"]["output_tokens"]),
            cached_tokens: number(&result["usage"]["cache_read_input_tokens"]),
            message: result["result"].as_str().unwrap_or_default().to_owned(),
            calls,
            results,
            error: (result["is_error"] == true).then(|| result["result"].to_string()),
        }
    }

    /// Reads the events that `codex exec --json` prints, one in each line.
    pub fn of_codex(text: &str) -> Self {
        let events: Vec<Value> = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let of_type = |name: &'static str| events.iter().filter(move |event| event["type"] == name);
        let Some(usage) = of_type("turn.completed")
            .next_back()
            .map(|event| &event["usage"])
        else {
            let last = events.last().map_or_else(String::new, Value::to_string);
            return Self::failed(format!("Codex did not complete its turn: {last}"));
        };
        let number = |value: &Value| value.as_f64().unwrap_or(0.0);
        // Codex counts no turns; its completed items stand for them.
        let items = u32::try_from(of_type("item.completed").count()).unwrap_or(u32::MAX);
        // Codex gives no times. Its commands and its changes of files stand
        // for its tool calls.
        let commands = || of_type("item.completed").map(|event| &event["item"]);
        let calls = commands()
            .filter_map(|item| {
                let changed = || {
                    let paths = item["changes"].as_array()?.iter();
                    let paths: Vec<&str> =
                        paths.filter_map(|change| change["path"].as_str()).collect();
                    Some(("patch", paths.join(" ")))
                };
                let command = item["command"]
                    .as_str()
                    .map(|text| ("shell", text.to_owned()));
                command.or_else(changed)
            })
            .map(|(name, target)| ToolCall {
                at: None,
                name: name.to_owned(),
                target,
            })
            .collect();
        let results = commands()
            .filter_map(|item| item["aggregated_output"].as_str())
            .collect();
        Self {
            cost: 0.0,
            turns: f64::from(items),
            output_tokens: number(&usage["output_tokens"]),
            cached_tokens: number(&usage["cached_input_tokens"]),
            message: String::new(),
            calls,
            results,
            error: None,
        }
    }
}
