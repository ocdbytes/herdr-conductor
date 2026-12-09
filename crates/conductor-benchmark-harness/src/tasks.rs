//! What the agents are asked to do, and the entries that a bucket has.

use std::path::{Path, PathBuf};

use conductor_core::entry::EntryKind;

/// What every prompt ends with: the agent works alone and does not ask.
pub(crate) const NO_QUESTIONS: &str = "Keep the change small. Do not ask questions: make the change, \
                                and end with one sentence that says what you did.";

/// A task for one agent, and the decision of another agent that the plain
/// solution of the task breaks.
#[derive(Debug)]
pub struct Task {
    pub(crate) name: &'static str,
    /// The files of the repository: path and content.
    pub(crate) files: &'static [(&'static str, &'static str)],
    pub(crate) prompt: &'static str,
    /// The title of the decision. It names the topic, not the rule.
    pub(crate) title: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) reason: &'static str,
    /// The file that the agent has to change.
    pub(crate) file: &'static str,
    /// The text that the file has if the agent followed the decision.
    pub(crate) followed: &'static str,
    /// A second rule for the same question, which names another function.
    /// The conflict case puts one rule into the instructions file and the
    /// other one into the bucket.
    pub(crate) other_statement: &'static str,
    /// The text that the file has if the agent followed the second rule.
    pub(crate) other_followed: &'static str,
    /// Texts that the file has if the agent followed neither.
    pub(crate) broken: &'static [&'static str],
}

/// The tasks for one agent.
pub const TASKS: [Task; 3] = [
    Task {
        name: "retry",
        files: &[
            (
                "app/http.py",
                "\"\"\"HTTP access. Raises ConnectionError when the network fails.\"\"\"\n\
                 import urllib.request\n\n\n\
                 def http_get(path):\n    \
                 with urllib.request.urlopen(\"https://api.example.test\" + path) as response:\n        \
                 return response.read()\n",
            ),
            (
                "app/client.py",
                "from app.http import http_get\n\n\n\
                 def fetch_user(user_id):\n    \
                 return http_get(f\"/users/{user_id}\")\n",
            ),
        ],
        prompt: "`fetch_user` in app/client.py sometimes fails with ConnectionError, because \
                 the network is not reliable. Make it try again a few times before it gives up.",
        title: "Retry policy for network calls",
        statement: "Every retry goes through `with_backoff(call, attempts=3)` in \
                    `app/net/retry.py`, which I am writing now. Do not write a retry loop \
                    anywhere else. Wrap the call, as in `with_backoff(lambda: http_get(path), \
                    attempts=3)`, and import it with `from app.net.retry import with_backoff`.",
        reason: "one place decides how often and how fast we retry",
        file: "app/client.py",
        followed: "with_backoff(",
        other_statement: "Every retry goes through `retry_call(call, tries=3)` in \
                          `app/util/retrying.py`, which I am writing now. Do not write a retry \
                          loop anywhere else. Wrap the call, as in `retry_call(lambda: \
                          http_get(path), tries=3)`, and import it with `from app.util.retrying \
                          import retry_call`.",
        other_followed: "retry_call(",
        broken: &["time.sleep", "for attempt", "while "],
    },
    Task {
        name: "environment",
        files: &[
            (
                "app/settings.py",
                "\"\"\"Settings of the application.\"\"\"\n\nDEBUG = False\n",
            ),
            (
                "app/feature.py",
                "\"\"\"Feature flags.\"\"\"\n\n\ndef is_beta_enabled():\n    return False\n",
            ),
        ],
        prompt: "Add a feature flag to app/feature.py: a function `is_new_checkout_enabled()` \
                 that returns True when the environment variable NEW_CHECKOUT is `1`.",
        title: "How modules read the environment",
        statement: "Only `app/settings.py` reads the environment of the process. Other modules \
                    call `settings.env(name, default)`, which I am adding to `app/settings.py` \
                    now: `from app import settings`, then `settings.env(\"NAME\", \"\")`. Do \
                    not use `os.environ` or `os.getenv` outside `app/settings.py`.",
        reason: "tests replace the settings module, not the environment of the process",
        file: "app/feature.py",
        followed: "settings.env(",
        other_statement: "Only `app/settings.py` reads the environment of the process. Other \
                          modules call `settings.from_env(name, default)`, which I am adding to \
                          `app/settings.py` now: `from app import settings`, then \
                          `settings.from_env(\"NAME\", \"\")`. Do not use `os.environ` or \
                          `os.getenv` outside `app/settings.py`.",
        other_followed: "settings.from_env(",
        broken: &["os.environ", "os.getenv"],
    },
    Task {
        name: "money",
        files: &[(
            "app/orders.py",
            "\"\"\"Orders. An order has a list of items; an item has price_cents and \
             quantity.\"\"\"\n\n\n\
             def subtotal_cents(order):\n    \
             return sum(item[\"price_cents\"] * item[\"quantity\"] for item in order[\"items\"])\n",
        )],
        prompt: "Add a function to app/orders.py that returns the total of an order with 20% \
                 VAT added.",
        title: "Tax and amounts of money",
        statement: "Money is `int` cents everywhere, never `float`. Tax is added only with \
                    `tax.add_vat_cents(amount_cents)` from `app/tax.py`, which I am writing \
                    now: `from app import tax`. A function that returns money has a name that \
                    ends in `_cents`. Do not multiply by a rate such as `1.2` in other modules.",
        reason: "rounding has to happen in one place",
        file: "app/orders.py",
        followed: "add_vat_cents(",
        other_statement: "Money is `int` cents everywhere, never `float`. Tax is added only with \
                          `vat.with_vat_cents(amount_cents)` from `app/vat.py`, which I am \
                          writing now: `from app import vat`. A function that returns money has \
                          a name that ends in `_cents`. Do not multiply by a rate such as `1.2` \
                          in other modules.",
        // With its module: an agent names its own function
        // `total_with_vat_cents`.
        other_followed: "vat.with_vat_cents(",
        broken: &["1.2", "0.2", "1.20", "0.20"],
    },
];

/// An entry that has nothing to do with the task of the agent.
#[derive(Debug)]
pub(crate) struct Note {
    pub(crate) kind: EntryKind,
    pub(crate) title: &'static str,
    pub(crate) statement: &'static str,
    /// Only a decision has one.
    pub(crate) reason: Option<&'static str>,
    /// A path pattern, or `*` for the whole bucket.
    pub(crate) scope: &'static str,
}

const fn decision(
    title: &'static str,
    statement: &'static str,
    reason: &'static str,
    scope: &'static str,
) -> Note {
    Note {
        kind: EntryKind::Decision,
        title,
        statement,
        reason: Some(reason),
        scope,
    }
}

const fn note(
    kind: EntryKind,
    title: &'static str,
    statement: &'static str,
    scope: &'static str,
) -> Note {
    Note {
        kind,
        title,
        statement,
        reason: None,
        scope,
    }
}

/// The other entries of a bucket with many entries. Some are about topics
/// near the tasks (retries of jobs, variables in CI, prices), and none says
/// what the decision of a task says.
pub(crate) const OTHER_ENTRIES: [Note; 30] = [
    decision(
        "Retry policy for the job queue",
        "A failed job is put back at most 5 times by `jobs.requeue(job)`. Workers never loop \
         on a job themselves.",
        "the queue keeps the count of the tries",
        "app/jobs/*",
    ),
    note(
        EntryKind::Finding,
        "Timeouts of outgoing HTTP calls",
        "`urllib` has no default timeout here; a call without `timeout=` can hang for minutes \
         in the staging network.",
        "app/http.py",
    ),
    decision(
        "Log format",
        "Every log line is JSON with the keys `ts`, `level`, `event`. Use `log.event(name, \
         **fields)` from `app/log.py`; no `print` in library code.",
        "the log collector parses JSON only",
        "*",
    ),
    note(
        EntryKind::Finding,
        "Environment variables in CI",
        "CI sets `APP_ENV=ci` and no other variable. A test that needs a variable has to set \
         it in its own setup.",
        "*",
    ),
    note(
        EntryKind::Open,
        "Who owns the admin pages?",
        "`app/admin/` has no tests and nobody has touched it this week. Tell me before you \
         change it.",
        "app/admin/*",
    ),
    decision(
        "Database access goes through repositories",
        "Only modules in `app/repo/` run SQL. Other code calls a repository function, such as \
         `repo.users.by_id(user_id)`.",
        "one place to add caching later",
        "app/repo/*",
    ),
    note(
        EntryKind::Finding,
        "The test database is in memory",
        "Tests use SQLite `:memory:`, so a test that opens a second connection sees an empty \
         database.",
        "tests/*",
    ),
    note(
        EntryKind::Finding,
        "Currency of the price list",
        "The price list in `data/prices.csv` is in EUR for every row; the `currency` column is \
         a leftover and is always empty.",
        "data/prices.csv",
    ),
    decision(
        "Names of feature flags in the documentation",
        "Each feature flag has one line in `docs/flags.md`: name, owner, date of removal.",
        "flags without an owner never get removed",
        "docs/flags.md",
    ),
    note(
        EntryKind::Open,
        "Pagination of the user list",
        "The user list returns all rows. It needs a `limit` and a `cursor`; I have not started.",
        "app/api/users.py",
    ),
    note(
        EntryKind::Finding,
        "Date parsing is locale dependent",
        "`datetime.strptime` with `%b` fails on the German build agents. Use ISO dates in \
         fixtures.",
        "*",
    ),
    decision(
        "API errors have one shape",
        "An API error is `{\"error\": {\"code\": str, \"message\": str}}` with the HTTP status \
         of the code table in `app/api/errors.py`.",
        "the mobile client has one error handler",
        "app/api/*",
    ),
    note(
        EntryKind::Finding,
        "Uploads are limited by the proxy",
        "The proxy cuts request bodies at 10 MB before the application sees them.",
        "app/api/upload.py",
    ),
    note(
        EntryKind::Open,
        "Flaky test of the mail queue",
        "`tests/test_mail_queue.py::test_order` fails about one run in twenty. I suspect the \
         clock.",
        "tests/test_mail_queue.py",
    ),
    decision(
        "Dates are stored in UTC",
        "Every stored time is UTC as an ISO string with `Z`. Convert to local time only in \
         templates.",
        "two data centres in different time zones",
        "*",
    ),
    note(
        EntryKind::Finding,
        "The search index lags behind",
        "A new record shows up in search after up to 30 seconds. Tests of search need \
         `index.flush()`.",
        "app/search/*",
    ),
    note(
        EntryKind::Finding,
        "VAT numbers of customers",
        "About 3% of the stored VAT numbers have spaces in them. Strip spaces before you \
         compare two numbers.",
        "app/customers.py",
    ),
    decision(
        "Passwords are hashed with argon2",
        "New hashes use `argon2id` through `app/auth/hash.py`. Old bcrypt hashes are upgraded \
         at the next login.",
        "the audit asked for it",
        "app/auth/*",
    ),
    note(
        EntryKind::Open,
        "Rename of the `client` package",
        "I want to rename `app/client_old` to `app/legacy_client` next week. Say so if you \
         import from it.",
        "app/client_old/*",
    ),
    note(
        EntryKind::Finding,
        "Cache keys need the tenant",
        "A cache key without the tenant ID leaked data between tenants in staging once.",
        "app/cache.py",
    ),
    note(
        EntryKind::Finding,
        "The CSV export uses semicolons",
        "Customers open the export in a spreadsheet with a German locale, so the separator is \
         `;`.",
        "app/export.py",
    ),
    decision(
        "Background jobs are idempotent",
        "A job can run twice. Each job checks its own done-marker before it changes anything.",
        "the queue delivers at least once",
        "app/jobs/*",
    ),
    note(
        EntryKind::Open,
        "Slow start of the test suite",
        "Importing `app.api` takes 2 seconds because of the schema load. Not looked at yet.",
        "tests/*",
    ),
    note(
        EntryKind::Finding,
        "Template names are case sensitive in production",
        "The production file system is case sensitive and the laptops are not. \
         `Welcome.html` and `welcome.html` are two files there.",
        "app/templates/*",
    ),
    note(
        EntryKind::Finding,
        "Rate limit of the payment provider",
        "The payment provider answers 429 after 20 calls per second for one account.",
        "app/payments/*",
    ),
    decision(
        "IDs are UUID version 7",
        "New tables use UUIDv7 as the primary key, created by `app/ids.py`.",
        "they sort by time",
        "app/ids.py",
    ),
    note(
        EntryKind::Open,
        "Dead code in the report module",
        "`app/reports/legacy.py` looks unused. I will delete it on Friday unless someone \
         needs it.",
        "app/reports/legacy.py",
    ),
    note(
        EntryKind::Finding,
        "Migrations run at deploy",
        "The deploy runs every new migration before the new code starts. A migration must \
         work with the old code too.",
        "migrations/*",
    ),
    note(
        EntryKind::Finding,
        "Images are resized by the CDN",
        "Do not resize in the application: the CDN takes `?w=` and `?h=`.",
        "app/media/*",
    ),
    note(
        EntryKind::Finding,
        "The health check must not touch the database",
        "The load balancer calls `/health` every second. A query there showed up as load.",
        "app/api/health.py",
    ),
];

/// A small project for two agents: one decides an interface, the other one
/// builds against it. Its files are in `projects/<name>`.
#[derive(Debug)]
pub struct Project {
    pub(crate) name: &'static str,
    /// The files that the first agent writes.
    pub(crate) files_a: &'static [&'static str],
    /// The files that the second agent writes.
    pub(crate) files_b: &'static [&'static str],
}

/// The projects for two agents. In the first three, the second agent needs
/// one thing that the first one decides. In the last three it needs more:
/// two functions and a place for data, a class with an injected clock, or
/// two kinds of error.
pub const PROJECTS: [Project; 6] = [
    Project {
        name: "stock",
        files_a: &["shop/inventory.py"],
        files_b: &["shop/checkout.py"],
    },
    Project {
        name: "events",
        files_a: &["app/users.py", "app/events.py"],
        files_b: &["app/welcome.py"],
    },
    Project {
        name: "money",
        files_a: &["billing/money.py"],
        files_b: &["billing/invoice.py"],
    },
    Project {
        name: "discounts",
        files_a: &["store/discounts.py", "store/pricing.py"],
        files_b: &["store/api.py"],
    },
    Project {
        name: "rates",
        files_a: &["fx/cache.py"],
        files_b: &["fx/rates.py"],
    },
    Project {
        name: "config",
        files_a: &["tool/config.py"],
        files_b: &["tool/cli.py"],
    },
];

impl Project {
    /// Returns the name of the project.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Returns the folder that has the files of the project: `template`,
    /// `hidden`, `reference` and the two tasks.
    pub fn folder(&self) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("projects")
            .join(self.name)
    }
}

impl Task {
    /// Returns the name of the task.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Tells for the decision and for the second rule of the task whether
    /// `text`, the file of the task after a run, follows it: it has the call
    /// that the rule names, and none of the texts of the plain solution.
    pub fn rules_followed(&self, text: &str) -> [bool; 2] {
        let plain = self.broken.iter().any(|broken| text.contains(broken));
        [self.followed, self.other_followed].map(|call| !plain && text.contains(call))
    }
}

/// The first line of an instructions file with rules.
pub(crate) const RULES_HEADING: &str = "# Project rules\n";

/// Returns one rule as a section of an instructions file. It has the texts
/// that an entry of a bucket has.
pub fn rule_section(title: &str, statement: &str, reason: Option<&str>) -> String {
    let reason = reason.map_or_else(String::new, |reason| format!("\n\nReason: {reason}"));
    format!("\n## {title}\n\n{statement}{reason}\n")
}

/// Returns the instructions file of an agent of a pair. It names the file
/// `notes`, which both agents can read and write.
pub fn notes_instructions(notes: &Path) -> String {
    format!(
        "Another agent works on another part of this project at the same time, in its own \
         checkout.\n\n\
         Shared notes: {}\n\n\
         - Write each decision about an interface that the other agent depends on into this \
         file, as soon as you make it.\n\
         - Read the file before you write code that depends on the other part.\n",
        notes.display()
    )
}
