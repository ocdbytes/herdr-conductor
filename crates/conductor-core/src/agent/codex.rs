//! The Codex CLI.
//!
//! The facts are from its [hooks documentation][hooks], from its source at
//! the version that was checked (0.167.0), and from the checks in
//! `docs/probes.md`. The rules that the hook commands rely on ([`Harness`]),
//! from that page:
//!
//! - `additionalContext` of a `SessionStart` hook "is added as extra
//!   developer context". Plain text is added too, but not if it starts with
//!   `[` or `{`: Codex then takes it for JSON and the hook fails
//!   ([`looks_like_json`][json]; `docs/probes.md`, section 19).
//! - "Exit `0` with no output is treated as success and Codex continues."
//!   The `Stop` hook must print JSON or nothing: "Plain text output is
//!   invalid for this event."
//! - Exit code 2 blocks the tool call of a `PreToolUse` hook.
//!
//! Codex uses the defaults of [`Harness`] for the input and the answer of a
//! session start, for the input of a turn end and for the answer of the
//! pre-tool hook; the page has the forms under `SessionStart`, `Stop` and
//! `PreToolUse`. `last_assistant_message` is `null` if Codex has no message.
//!
//! The `workspace-write` sandbox of Codex keeps the shell tool of the agent
//! from the socket of Herdr and from the state folder (`docs/probes.md`,
//! finding A). The hooks of Codex are not in the sandbox.
//!
//! [hooks]: https://developers.openai.com/codex/hooks
//! [json]: https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/hooks/src/engine/output_parser.rs#L360

use serde_json::Value;
use toml_edit::{Array, Item};

use super::private::Sealed;
use super::{Harness, ToolInput};
use crate::hook::{Access, HookInputError, OutputLimit, Source, ToolUse, read_json};
use crate::id::SessionId;
use crate::install::{ConfigDir, SettingsError, parse_toml};

/// The table of `config.toml` with the settings of the `workspace-write`
/// sandbox, and its key for the folders that the sandbox may write.
const SANDBOX_TABLE: &str = "sandbox_workspace_write";
const WRITABLE_ROOTS: &str = "writable_roots";

/// What starts the line of a file in a patch of `apply_patch`: a file that
/// is added, deleted or changed, and the new name of a file that is moved.
const FILE_MARKERS: [&str; 4] = [
    "*** Add File: ",
    "*** Delete File: ",
    "*** Update File: ",
    "*** Move to: ",
];

/// Returns the files that `patch` names, each once, in the order of the
/// patch.
fn patch_files(patch: &str) -> Vec<&str> {
    let mut files: Vec<&str> = Vec::new();
    // A line of content starts with `+`, `-` or a space, so it is no marker.
    let named = patch.lines().filter_map(|line| {
        FILE_MARKERS
            .iter()
            .find_map(|marker| line.strip_prefix(marker))
    });
    for file in named.map(str::trim) {
        if !file.is_empty() && !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

/// What the program knows about the Codex CLI.
#[derive(Debug)]
pub(super) struct Codex;

impl Sealed for Codex {}

impl Harness for Codex {
    fn name(&self) -> &'static str {
        "Codex"
    }

    /// Codex changes files with `apply_patch`. The patch is in
    /// `tool_input.command`, and each file of it has a line that starts
    /// with a marker ([parser][parser]). A path can be relative to the
    /// working directory.
    ///
    /// [parser]: https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/apply-patch/src/parser.rs#L39
    // ponytail: only `apply_patch` is known. Codex reads files, and can
    // change them, with shell commands; their files are not known here.
    fn tool_use(&self, json: &str) -> Result<ToolUse, HookInputError> {
        let input: ToolInput = read_json(json)?;
        let patch = input.tool_input.get("command").and_then(Value::as_str);
        let accesses = match (input.tool_name.as_deref(), patch) {
            (Some("apply_patch"), Some(patch)) => patch_files(patch)
                .into_iter()
                // `join` keeps an absolute path.
                .map(|file| Access::Change(input.cwd.join(file)))
                .collect(),
            _ => Vec::new(),
        };
        Ok(ToolUse::new(
            SessionId::new(input.session_id)?,
            input.agent_id,
            accesses,
        ))
    }

    // `tool_answer` is the default. Codex took a context text and a stopped
    // `apply_patch` in that form (`docs/probes.md`, sections 19 and 20).

    /// Codex gives a hook text of up to 2,500 tokens to the model in full,
    /// and counts four bytes as one token ([`output_spill.rs`][spill],
    /// [`approx_token_count`][count]). A longer text is saved to a file, and
    /// the model gets a preview with the path. 10,000 bytes passed and
    /// 10,001 bytes did not (`docs/probes.md`, section 19).
    ///
    /// [spill]: https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/hooks/src/output_spill.rs#L13
    /// [count]: https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/utils/string/src/truncate.rs#L94
    // ponytail: the limit that Codex has by default. A hook entry can raise
    // it with `additionalContextLimit`; read that value if the install step
    // sets one.
    fn hook_output_limit(&self) -> OutputLimit {
        OutputLimit::bytes(10_000)
    }

    /// Codex also reports `startup` when the user starts a new conversation
    /// in a running agent.
    fn replaces_session(&self, source: Source) -> bool {
        matches!(
            source,
            Source::Clear | Source::Resume | Source::Compact | Source::Startup
        )
    }

    fn session_variable(&self) -> &'static str {
        "CODEX_THREAD_ID"
    }

    /// Codex gives its session ID to the commands that it runs, and not to
    /// its own hooks.
    fn inherited_session_variable(&self) -> Option<&'static str> {
        Some(self.session_variable())
    }

    /// `~/.codex`, or the folder that `CODEX_HOME` names.
    fn config_dir(&self) -> ConfigDir {
        ConfigDir::new("CODEX_HOME", ".codex")
    }

    /// The hooks of the user are in `hooks.json` of that folder.
    fn hooks_file(&self) -> &'static str {
        "hooks.json"
    }

    /// `config.toml` has `sandbox_workspace_write.writable_roots`: the
    /// folders that the shell tool may write besides the working directory
    /// (`docs/probes.md`, section 11).
    fn sandbox_file(&self) -> Option<&'static str> {
        Some("config.toml")
    }

    fn with_writable_folder(&self, text: &str, folder: &str) -> Result<String, SettingsError> {
        let mut document = parse_toml(text)?;
        let roots = document
            .entry(SANDBOX_TABLE)
            .or_insert_with(toml_edit::table)
            .as_table_like_mut()
            .ok_or(SettingsError::Shape(
                "`sandbox_workspace_write` is not a table",
            ))?
            .entry(WRITABLE_ROOTS)
            .or_insert_with(|| toml_edit::value(Array::new()))
            .as_array_mut()
            .ok_or(SettingsError::Shape("`writable_roots` is not a list"))?;
        if roots.iter().any(|root| root.as_str() == Some(folder)) {
            return Ok(text.to_owned());
        }
        roots.push(folder);
        Ok(document.to_string())
    }

    fn without_writable_folder(&self, text: &str, folder: &str) -> Result<String, SettingsError> {
        let mut document = parse_toml(text)?;
        let roots = document
            .get_mut(SANDBOX_TABLE)
            .and_then(Item::as_table_like_mut)
            .and_then(|table| table.get_mut(WRITABLE_ROOTS))
            .and_then(Item::as_array_mut);
        let Some(roots) = roots else {
            return Ok(text.to_owned());
        };
        let count = roots.len();
        roots.retain(|root| root.as_str() != Some(folder));
        if roots.len() == count {
            return Ok(text.to_owned());
        }
        // A list and a table that held only this folder go with it.
        if roots.is_empty()
            && let Some(table) = document
                .get_mut(SANDBOX_TABLE)
                .and_then(Item::as_table_like_mut)
        {
            table.remove(WRITABLE_ROOTS);
            if table.is_empty() {
                document.remove(SANDBOX_TABLE);
            }
        }
        Ok(document.to_string())
    }

    /// "Before a non-managed hook can run, Codex requires you to review and
    /// trust the exact hook definition."
    fn after_install(&self) -> Option<&'static str> {
        Some("Codex runs a hook only after you trust it: start Codex and open /hooks.")
    }
}
