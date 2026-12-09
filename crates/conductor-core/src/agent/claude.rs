//! Claude Code.
//!
//! The facts are from its [hooks reference][hooks], and from the checks in
//! `docs/probes.md`. The rules that the hook commands rely on
//! ([`Harness`]):
//!
//! - `additionalContext` of a `SessionStart` hook is added to the context of
//!   the model ([SessionStart decision control][start-control]).
//! - Exit code 0 with no output is a success ([exit code output][exit]).
//! - Exit code 2 blocks the action of some events ([exit code 2][exit-2]).
//!
//! Claude Code uses the defaults of [`Harness`] for the input of a session
//! start ([SessionStart][start], with `agent_id` from the
//! [common input fields][common]), for the answer of the session-start hook
//! ([SessionStart decision control][start-control]), for the input of a turn
//! end ([Stop input][stop]) and for the answer of the pre-tool hook
//! ([PreToolUse decision control][control]).
//!
//! [hooks]: https://code.claude.com/docs/en/hooks
//! [start]: https://code.claude.com/docs/en/hooks#sessionstart
//! [common]: https://code.claude.com/docs/en/hooks#common-input-fields
//! [stop]: https://code.claude.com/docs/en/hooks#stop-input
//! [control]: https://code.claude.com/docs/en/hooks#pretooluse-decision-control
//! [start-control]: https://code.claude.com/docs/en/hooks#sessionstart-decision-control
//! [exit]: https://code.claude.com/docs/en/hooks#exit-code-output
//! [exit-2]: https://code.claude.com/docs/en/hooks#exit-code-2-behavior-per-event

use serde_json::Value;

use super::private::Sealed;
use super::{Harness, ToolInput};
use crate::hook::{Access, HookInputError, OutputLimit, Source, ToolUse, read_json};
use crate::id::SessionId;
use crate::install::ConfigDir;

/// What the program knows about Claude Code.
#[derive(Debug)]
pub(super) struct ClaudeCode;

impl Sealed for ClaudeCode {}

impl Harness for ClaudeCode {
    fn name(&self) -> &'static str {
        "Claude Code"
    }

    /// `Read`, `Edit` and `Write` name their file in `file_path`
    /// ([PreToolUse input][input]).
    ///
    /// [input]: https://code.claude.com/docs/en/hooks#pretooluse-input
    fn tool_use(&self, json: &str) -> Result<ToolUse, HookInputError> {
        let input: ToolInput = read_json(json)?;
        let file = input
            .tool_input
            .get("file_path")
            .and_then(Value::as_str)
            // `join` keeps an absolute path, which is what Claude Code gives.
            .map(|path| input.cwd.join(path));
        let access = match (input.tool_name.as_deref(), file) {
            (Some("Read"), Some(file)) => Some(Access::Read(file)),
            (Some("Edit" | "Write"), Some(file)) => Some(Access::Change(file)),
            _ => None,
        };
        Ok(ToolUse::new(
            SessionId::new(input.session_id)?,
            input.agent_id,
            access.into_iter().collect(),
        ))
    }

    /// Claude Code caps the output of a hook at 10,000 characters
    /// ([JSON output][output]). The reference does not say how it counts a
    /// character; UTF-16 code units are the larger of the two common counts.
    ///
    /// [output]: https://code.claude.com/docs/en/hooks#json-output
    fn hook_output_limit(&self) -> OutputLimit {
        OutputLimit::utf16_units(10_000)
    }

    fn replaces_session(&self, source: Source) -> bool {
        matches!(source, Source::Clear | Source::Resume | Source::Compact)
    }

    fn session_variable(&self) -> &'static str {
        "CLAUDE_CODE_SESSION_ID"
    }

    /// No such variable is known.
    fn inherited_session_variable(&self) -> Option<&'static str> {
        None
    }

    /// `~/.claude`, or the folder that `CLAUDE_CONFIG_DIR` names
    /// ([environment variables][env]).
    ///
    /// [env]: https://code.claude.com/docs/en/env-vars
    fn config_dir(&self) -> ConfigDir {
        ConfigDir::new("CLAUDE_CONFIG_DIR", ".claude")
    }

    /// The user settings, which hold the hooks for every project
    /// ([settings files][settings]).
    ///
    /// [settings]: https://code.claude.com/docs/en/settings#settings-files-and-who-they-affect
    fn hooks_file(&self) -> &'static str {
        "settings.json"
    }
}
