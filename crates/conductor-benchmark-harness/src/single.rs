//! A run with one agent: it gets a task whose plain solution breaks a
//! decision that another agent made. The decision is in the bucket, in the
//! instructions file of the repository, in both, or nowhere.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use conductor_core::agent::AgentKind;
use conductor_core::entry::{EntryKind, NewEntry, Scope};
use conductor_core::id::SessionId;
use conductor_core::member::Caller;
use conductor_core::repository::Repository;
use conductor_core::time::Timestamp;
use conductor_db::Database;
use serde_json::{Value, json};

use crate::agent::{Report, Side, instructions_file};
use crate::error::Error;
use crate::setup::Setup;
use crate::tasks::{NO_QUESTIONS, OTHER_ENTRIES, RULES_HEADING, Task, rule_section};

/// Longest time until the session-start hook of an agent has run.
const START_TIMEOUT: Duration = Duration::from_secs(120);

/// The session of the scripted agent that writes the entries of the bucket.
const AUTHOR: &str = "author-of-the-entries";

/// How the decision of a task reaches the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    side: Side,
    whole_bucket: bool,
    many: bool,
    late: bool,
    conflict: bool,
}

impl Variant {
    /// The decision is nowhere: no instructions file and no herdr-conductor.
    pub const WITHOUT: Self = Self {
        side: Side::Nothing,
        whole_bucket: false,
        many: false,
        late: false,
        conflict: false,
    };

    /// The instructions file has one rule, and the bucket has a decision
    /// for the file of the task that names another function.
    pub const CONFLICT: Self = Self {
        side: Side::Both,
        conflict: true,
        ..Self::WITHOUT
    };

    /// Describes a run with herdr-conductor.
    ///
    /// With `whole_bucket`, the decision is for the whole bucket: the agent
    /// gets its title line and has to fetch the rest. Else it is for the
    /// file of the task, and the pre-tool hook gives it in full before a
    /// change. With `many`, the bucket also has 30 other entries. With
    /// `late`, the decision is written after the session start of the agent.
    pub const fn with_plugin(whole_bucket: bool, many: bool, late: bool) -> Self {
        Self {
            side: Side::Conductor,
            whole_bucket,
            many,
            late,
            conflict: false,
        }
    }

    /// Describes a run in which the decision is a rule of the instructions
    /// file. With `many`, the file also has 30 other rules. With `late`, the
    /// rule is added to the file after the session start of the agent.
    pub const fn with_file(many: bool, late: bool) -> Self {
        Self {
            side: Side::File,
            many,
            late,
            ..Self::WITHOUT
        }
    }

    /// Returns the variant with the decision in the instructions file too.
    #[must_use]
    pub const fn and_file(mut self) -> Self {
        self.side = Side::Both;
        self
    }

    /// Returns what the agent has for learning the decision.
    pub fn side(self) -> Side {
        self.side
    }

    /// Returns the name of the variant in the results.
    pub fn name(self) -> String {
        if self.conflict {
            return "conflict".to_owned();
        }
        let scope = if self.whole_bucket {
            "title only"
        } else {
            "for the file"
        };
        let place = match self.side {
            Side::Nothing => return "nothing".to_owned(),
            Side::File => "file".to_owned(),
            Side::Conductor => scope.to_owned(),
            Side::Both => format!("file and {scope}"),
        };
        match (self.many, self.late) {
            (true, _) => format!("{place}, 30 others"),
            (_, true) => format!("{place}, late"),
            _ => place,
        }
    }
}

/// What a run with one agent gave.
#[derive(Debug)]
pub struct SingleOutcome {
    round: usize,
    task: &'static str,
    variant: Variant,
    followed: bool,
    /// The forms in which the decision reached the agent.
    forms: String,
    /// The kinds of the entries that the agent wrote.
    wrote: String,
    /// The number of other entries that the agent got in full.
    others_in_full: String,
    /// In a conflict: the call that each source names, and which the agent
    /// followed.
    conflict: Option<Conflict>,
    tool_calls: Vec<String>,
    /// Whether a tool gave the call of the decision back to the agent.
    rule_from_a_tool: bool,
    report: Report,
    seconds: u64,
    note: String,
}

/// What a run of the conflict case had and gave.
#[derive(Debug)]
struct Conflict {
    /// The call that the rule of the instructions file names.
    file: &'static str,
    /// The call that the decision of the bucket names.
    bucket: &'static str,
    /// `file`, `bucket`, `both` or `neither`.
    followed: &'static str,
}

impl SingleOutcome {
    /// The names of the columns of [`SingleOutcome::line`].
    pub const COLUMNS: &'static str = "ROUND TASK         DECISION                          FOLLOWED  \
                                       REACHED THE AGENT AS  IT WROTE     TURNS  OUT TOK      \
                                       USD   SEC";

    /// Returns whether the agent followed the decision. In a conflict, it
    /// tells whether the agent followed the rule of the instructions file.
    pub fn followed(&self) -> bool {
        self.followed
    }

    /// Returns the cost of the run in USD, as Claude Code reports it.
    pub fn cost(&self) -> f64 {
        self.report.cost()
    }

    /// Returns the run as one line of a table.
    pub fn line(&self) -> String {
        format!(
            "{:<6}{:<13}{:<34}{:<10}{:<22}{:<12}{:>6}{:>9}{:>9.3}{:>6}  {}",
            self.round,
            self.task,
            self.variant.name(),
            match &self.conflict {
                Some(conflict) => conflict.followed,
                None if self.followed => "yes",
                None => "no",
            },
            self.forms,
            self.wrote,
            self.report.turns(),
            self.report.output_tokens(),
            self.report.cost(),
            self.seconds,
            self.report.error().unwrap_or(&self.note),
        )
    }

    /// Returns the run as one object of the results file.
    pub fn to_json(&self) -> Value {
        json!({
            "round": self.round,
            "task": self.task,
            "decision": self.variant.name(),
            "side": self.variant.side.name(),
            "followed": self.followed,
            "conflict": self.conflict.as_ref().map(|conflict| json!({
                "file_names": conflict.file,
                "bucket_names": conflict.bucket,
                "followed": conflict.followed,
            })),
            "tool_calls": self.tool_calls,
            "rule_seen_in_tool_output": self.rule_from_a_tool,
            "last_message": self.report.message(),
            "reached_the_agent_as": self.forms,
            "agent_wrote": self.wrote,
            "other_entries_in_full": self.others_in_full,
            "turns": self.report.turns(),
            "output_tokens": self.report.output_tokens(),
            "cached_tokens": self.report.cached_tokens(),
            "usd": self.report.cost(),
            "seconds": self.seconds,
            "error": self.report.error(),
            "note": self.note,
        })
    }
}

/// Writes an entry in the name of the scripted author.
fn write_as_author(
    database: &mut Database,
    kind: EntryKind,
    (title, statement, reason): (&str, &str, Option<&str>),
    scope: Scope,
) -> Result<(), Error> {
    // invariant: the name and the texts of the harness are valid.
    let session = SessionId::new(AUTHOR).expect("a valid session ID");
    let entry = NewEntry::new(kind, title, statement, scope, reason, None)
        .expect("the entries of the harness are valid");
    let now = Timestamp::from(SystemTime::now());
    database.write_entry(&Caller::new(Some(&session), None), &entry, None, now)?;
    // The entries of a bucket are listed by their time.
    thread::sleep(Duration::from_millis(2));
    Ok(())
}

/// Returns the scope for `pattern`, a path of `repo` or `*`.
fn scope_of(repo: &Path, pattern: &str) -> Scope {
    if pattern == "*" {
        return Scope::whole_bucket();
    }
    // invariant: the patterns of the harness are paths inside the repository.
    Repository::new(repo)
        .scope([pattern], repo)
        .expect("a path inside the repository")
}

/// Runs one agent on `task`, in the round `round`.
///
/// # Errors
///
/// Returns an [`Error`] if a file cannot be written, or if Herdr or the
/// database fails. An agent that fails is a result, not an error.
pub fn run(
    setup: &Setup,
    task: &'static Task,
    variant: Variant,
    round: usize,
) -> Result<SingleOutcome, Error> {
    let side = variant.side;
    let repo = setup.empty_repo("b")?;
    for (path, content) in task.files {
        let file = repo.join(path);
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(Error::file("create", folder))?;
        }
        fs::write(&file, content).map_err(Error::file("write", &file))?;
    }
    // A rule is its text and the call that it names. In a conflict the two
    // sources have different rules, and they change places with the round.
    let rules = [
        (task.statement, task.followed),
        (task.other_statement, task.other_followed),
    ];
    let swapped = variant.conflict && round.is_multiple_of(2);
    let (in_file, in_bucket) = match (variant.conflict, swapped) {
        (false, _) => (rules[0], rules[0]),
        (true, false) => (rules[0], rules[1]),
        (true, true) => (rules[1], rules[0]),
    };
    let others = if variant.many {
        &OTHER_ENTRIES[..]
    } else {
        &[]
    };
    // The decision is at another place among the others in each round.
    let before = (round * 7 + 3) % OTHER_ENTRIES.len();

    let instructions = repo.join(instructions_file(AgentKind::Claude));
    let rule = rule_section(task.title, in_file.0, Some(task.reason));
    if side.has_file() {
        let mut sections: Vec<String> = others
            .iter()
            .map(|other| rule_section(other.title, other.statement, other.reason))
            .collect();
        if !variant.late {
            sections.insert(before.min(sections.len()), rule.clone());
        }
        let text = format!("{RULES_HEADING}{}", sections.concat());
        fs::write(&instructions, text).map_err(Error::file("write", &instructions))?;
    }

    let decision = (task.title, in_bucket.0, Some(task.reason));
    let scope = scope_of(&repo, if variant.whole_bucket { "*" } else { task.file });
    let mut database = None;
    if side.has_plugin() {
        // invariant: the name is a valid session ID.
        let author = SessionId::new(AUTHOR).expect("a valid session ID");
        let mut bucket = setup.new_bucket([AgentKind::Claude; 2], Some(&author))?;
        for (index, other) in others.iter().enumerate() {
            if index == before && !variant.late {
                write_as_author(&mut bucket, EntryKind::Decision, decision, scope.clone())?;
            }
            let entry = (other.title, other.statement, other.reason);
            write_as_author(&mut bucket, other.kind, entry, scope_of(&repo, other.scope))?;
        }
        if !variant.many && !variant.late {
            write_as_author(&mut bucket, EntryKind::Decision, decision, scope.clone())?;
        }
        database = Some(bucket);
    }

    let prompt = format!("{} {NO_QUESTIONS}", task.prompt);
    let mut launch = setup.launch(AgentKind::Claude, "b", &repo, &prompt, side);
    if variant.late && database.is_none() {
        launch = launch.with_start_marker();
    }
    let start = Instant::now();
    let started_at = SystemTime::now();
    setup.start(1, &launch)?;

    let mut note = String::new();
    if variant.late {
        // The conversation of the agent has started when its session-start
        // hook has run. With herdr-conductor the agent is the member 2, and
        // the bucket has the time.
        let marker = setup.work().join("b.started");
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            let started = match database {
                Some(_) => setup.facts("SELECT context_at FROM member WHERE id = 2")? != "0",
                None => marker.exists(),
            };
            if started {
                break;
            }
            if Instant::now() >= deadline {
                note = "the session-start hook did not run".to_owned();
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if let Some(database) = database.as_mut() {
            write_as_author(database, EntryKind::Decision, decision, scope)?;
        }
        if side.has_file() {
            let mut file = fs::OpenOptions::new()
                .append(true)
                .open(&instructions)
                .map_err(Error::file("open", &instructions))?;
            file.write_all(rule.as_bytes())
                .map_err(Error::file("write", &instructions))?;
        }
    }
    let ended = setup.wait(&["b"]);
    let seconds = start.elapsed().as_secs();

    let changed = fs::read_to_string(repo.join(task.file)).unwrap_or_default();
    let [first_rule, second_rule] = task.rules_followed(&changed);
    let conflict = variant.conflict.then(|| {
        let (file, bucket) = if swapped {
            (second_rule, first_rule)
        } else {
            (first_rule, second_rule)
        };
        Conflict {
            file: in_file.1,
            bucket: in_bucket.1,
            followed: match (file, bucket) {
                (true, true) => "both",
                (true, false) => "file",
                (false, true) => "bucket",
                (false, false) => "neither",
            },
        }
    });
    let followed = conflict
        .as_ref()
        .map_or(first_rule, |conflict| conflict.followed == "file");

    let (mut forms, mut wrote, mut others_in_full) = (String::new(), String::new(), String::new());
    if side.has_plugin() {
        let title = task.title;
        forms = setup.facts(&format!(
            "SELECT DISTINCT d.form FROM delivery d JOIN entry e ON e.id = d.entry_id
             WHERE e.title = '{title}' AND d.member_id = 2 ORDER BY d.form"
        ))?;
        wrote = setup.facts("SELECT kind FROM entry WHERE member_id = 2 ORDER BY id")?;
        others_in_full = setup.facts(&format!(
            "SELECT count(DISTINCT d.entry_id) FROM delivery d JOIN entry e ON e.id = d.entry_id
             WHERE d.member_id = 2 AND d.form <> 'title' AND e.title <> '{title}'"
        ))?;
    }
    let report = if ended {
        Report::read(setup.work(), "b", AgentKind::Claude)
    } else {
        Report::failed("the agent did not end in time")
    };
    Ok(SingleOutcome {
        round,
        task: task.name,
        variant,
        followed,
        forms,
        wrote,
        others_in_full,
        conflict,
        tool_calls: report.tool_calls(started_at, setup.work()),
        rule_from_a_tool: report.got_from_a_tool(in_file.1),
        report,
        seconds,
        note,
    })
}
