#!/bin/sh
# Sets up a throwaway Herdr session for a screenshot of herdr-conductor at
# work: a real Claude Code agent and a real Codex agent in a small project,
# and the Conductor pane with what they share.
#
#   scripts/demo.sh          set it up and attach to it
#   scripts/demo.sh clean    stop it and remove its files
#
# Claude Code writes the loader of a configuration file; Codex writes the
# command line that uses it. Each works in its own checkout of the project,
# as with Git worktrees, so the bucket is the only way to agree on the
# interface. Both run for real and at the same time, so a run uses a little
# of your Claude and Codex plans. The first time, an agent may ask whether to
# trust the demo folder: say yes in its pane, and the demo goes on.
#
# Herdr and the Conductor pane get their own home, configuration and state in
# $HC_DEMO_DIR (default /tmp/hc-demo). The agents run with your home, so that
# they are logged in, and get their hooks for this session only: your Herdr
# sessions and your agent settings are not changed.
#
# Run it from a terminal outside Herdr, in a large window. It needs `herdr`,
# `claude`, `codex` and `python3`.

set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
# Keep the path short: Herdr puts its socket under it.
DEMO=${HC_DEMO_DIR:-/tmp/hc-demo}
SESSION=hc-demo
CONDUCTOR="$ROOT/target/release/herdr-conductor"
REPO="$DEMO/config-tool"
# The checkout of the second agent.
CLI_REPO="$DEMO/config-tool-cli"
# The copy of the program that the install makes, and that the hooks run.
PROGRAM="$DEMO/home/.local/bin/herdr-conductor"
STATE="$DEMO/state/herdr-conductor"

# Runs a command with the home, the configuration and the state of the demo.
in_demo() {
    env -i PATH="$PATH" TERM="${TERM:-xterm-256color}" TMPDIR="${TMPDIR:-/tmp}" SHELL=/bin/sh \
        LANG="${LANG:-en_US.UTF-8}" USER="${USER:-}" LOGNAME="${LOGNAME:-}" \
        HOME="$DEMO/home" XDG_CONFIG_HOME="$DEMO" XDG_STATE_HOME="$DEMO/state" "$@"
}

# Runs a Herdr command for the demo session.
herdr_demo() {
    in_demo herdr --session "$SESSION" "$@"
}

if [ "${1:-}" = clean ]; then
    # Only a folder that this script made is removed.
    [ -f "$DEMO/.hc-demo" ] || { echo "no demo in $DEMO"; exit 0; }
    [ -f "$DEMO/director.pid" ] && kill "$(cat "$DEMO/director.pid")" 2> /dev/null || true
    in_demo herdr session stop "$SESSION" > /dev/null 2>&1 || true
    in_demo herdr session delete "$SESSION" > /dev/null 2>&1 || true
    rm -rf "$DEMO"
    echo "removed the demo in $DEMO"
    exit 0
fi

if [ -n "${HERDR_ENV:-}" ]; then
    echo "Run this from a terminal outside Herdr." >&2
    exit 1
fi
if [ -e "$DEMO" ]; then
    echo "$DEMO is there already. Run: scripts/demo.sh clean" >&2
    exit 1
fi
for program in herdr claude codex python3; do
    command -v "$program" > /dev/null || { echo "$program is not on the PATH" >&2; exit 1; }
done
if [ ! -x "$CONDUCTOR" ] || [ ! -x "$CONDUCTOR-tui" ]; then
    (cd "$ROOT" && cargo build --release --locked -p conductor-cli -p conductor-tui)
fi

# Reads one value of a JSON reply of Herdr. $1 is a Python expression on `r`,
# the `result` of the reply.
json() {
    python3 -c "import json, sys; r = json.load(sys.stdin)['result']; print($1)"
}

# Sends the key $1 to the Conductor pane, and waits for the pane to draw.
key() {
    herdr_demo pane send-keys "$UI" "$1" > /dev/null
    sleep "${2:-0.4}"
}

# Sends the key $1 to the Conductor pane $2 times.
press() {
    count=0
    while [ "$count" -lt "$2" ]; do
        key "$1" 0.15
        count=$((count + 1))
    done
}

# Waits until the Conductor pane shows the text $1. Fails after $2 seconds.
wait_for_text() {
    waited=0
    until herdr_demo pane read "$UI" --source visible 2> /dev/null | grep -q "$1"; do
        waited=$((waited + 1))
        [ "$waited" -lt "$2" ] || { echo "the pane did not show: $1"; return 1; }
        sleep 1
    done
}

# Waits until the file $1 is there. Fails after $2 seconds.
wait_for_file() {
    waited=0
    until [ -e "$1" ]; do
        waited=$((waited + 1))
        [ "$waited" -lt "$2" ] || { echo "$1 did not appear"; return 1; }
        sleep 1
    done
}

echo "setting up the demo in $DEMO ..."
mkdir -p "$DEMO/home/.claude" "$DEMO/home/.codex" "$DEMO/state"
touch "$DEMO/.hc-demo"

# The project: the `config` project of the benchmark, once for each agent.
# An empty `.git` folder is enough for the root to be found. Each task is one
# line, so that it can be typed into an agent.
for checkout in "$REPO" "$CLI_REPO"; do
    mkdir -p "$checkout/.git"
    cp -R "$ROOT/crates/conductor-benchmark-harness/projects/config/template/." "$checkout/"
done

cat > "$DEMO/task-claude.txt" << 'EOF'
Work in tool/config.py only. Write the loader of JSON configuration files. Version 1 looks like {"version": 1, "port": 8080, "host": "localhost"}; version 2 looks like {"version": 2, "server": {"port": 8080, "host": "localhost"}, "debug": false}. A version 1 file is read as the version 2 file with the same values and debug false. Another version, or a file that is not valid JSON, is refused. You design the function that loads a file, the object it returns, the lookup by a dotted name such as server.port, and the two errors: a name that is not in the configuration, and a file that is refused. Another agent writes the command line in tool/cli.py at the same time, in its own checkout of this repository. It uses your loader, and the two checkouts are merged afterwards. Do not write tool/cli.py.
EOF
cat > "$DEMO/task-codex.txt" << 'EOF'
Work in tool/cli.py only. Write main(argv); it prints with print and returns the exit code. main(["get", path, name]) loads the configuration file at path, prints the value with the dotted name, such as server.port, and returns 0. If the name is not in the configuration, it prints "missing: <name>" and returns 2. If the file is refused, it prints "invalid: <path>" and returns 3. Loading a file and looking up a name belong to tool/config.py. Another agent writes it at the same time, in its own checkout of this repository, and the two checkouts are merged afterwards. Do not read or parse the file yourself, and do not change tool/config.py.
EOF

# The install into the home of the demo: the Conductor pane then says that
# the hooks are installed, and it gives the hooks of Claude Code as a file.
in_demo "$CONDUCTOR" install --yes --no-key > "$DEMO/setup.log" 2>&1

# The hooks of Claude Code for this session, with one more that marks the
# start of the session.
python3 - "$DEMO" << 'EOF'
import json, pathlib, sys
demo = pathlib.Path(sys.argv[1])
settings = json.loads((demo / "home/.claude/settings.json").read_text())
marker = {"type": "command", "command": f"touch '{demo}/claude.started'"}
settings["hooks"]["SessionStart"][0]["hooks"].append(marker)
(demo / "claude-settings.json").write_text(json.dumps(settings))
EOF

# What the agents get back of your own environment: your home, and your
# folder for configuration if you have set one.
if [ -n "${XDG_CONFIG_HOME:-}" ]; then
    restore="export HOME='$HOME' XDG_CONFIG_HOME='$XDG_CONFIG_HOME'"
else
    restore="export HOME='$HOME'; unset XDG_CONFIG_HOME"
fi

cat > "$DEMO/claude.sh" << EOF
#!/bin/sh
# Claude Code for the demo, with the hooks of herdr-conductor for this
# session only.
clear
cd '$REPO' || exit 1
$restore
exec claude --model sonnet \\
    --settings '$DEMO/claude-settings.json' \\
    --allowedTools "Read" "Edit" "Write" "Glob" "Grep" \\
    "Bash($PROGRAM get:*)" "Bash($PROGRAM write:*)"
EOF

# One hook of Codex, as a value of its configuration.
codex_hook() {
    printf '{type="command",command="%s hook %s --agent codex",timeout=10}' "$PROGRAM" "$1"
}
cat > "$DEMO/codex.sh" << EOF
#!/bin/sh
# Codex for the demo, with the hooks of herdr-conductor for this session
# only. Its sandbox may write the database of herdr-conductor.
clear
cd '$CLI_REPO' || exit 1
$restore
exec codex -s workspace-write -a never --dangerously-bypass-hook-trust \\
    -c 'model_reasoning_effort="medium"' \\
    -c 'hooks.SessionStart=[{hooks=[$(codex_hook start)]}]' \\
    -c 'hooks.PreToolUse=[{hooks=[$(codex_hook tool)]}]' \\
    -c 'hooks.Stop=[{hooks=[$(codex_hook stop)]}]' \\
    -c 'sandbox_workspace_write.writable_roots=["$STATE"]'
EOF
chmod +x "$DEMO/claude.sh" "$DEMO/codex.sh"

in_demo herdr --session "$SESSION" server < /dev/null > "$DEMO/server.log" 2>&1 &
tries=0
until herdr_demo pane list > /dev/null 2>&1; do
    tries=$((tries + 1))
    [ "$tries" -lt 60 ] || { echo "Herdr did not start; see $DEMO/server.log" >&2; exit 1; }
    sleep 0.5
done
in_demo herdr plugin link "$ROOT" >> "$DEMO/setup.log" 2>&1

# Claude Code starts, without a task yet. As the first agent of the
# workspace it joins the bucket `main` by itself.
CLAUDE=$(herdr_demo workspace create --cwd "$REPO" --label config-tool | json "r['root_pane']['pane_id']")
herdr_demo pane run "$CLAUDE" "$DEMO/claude.sh" > /dev/null

# The Conductor pane opens next to it.
herdr_demo plugin action invoke ocdbytes.conductor.toggle > /dev/null
tries=0
UI=""
while [ -z "$UI" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 40 ] || { echo "the Conductor pane did not open" >&2; exit 1; }
    sleep 0.5
    UI=$(herdr_demo pane list | json "next((p['pane_id'] for p in r['panes'] if p.get('terminal_title_stripped') == 'herdr-conductor-tui'), '')")
done

# Codex starts under Claude Code, in its own checkout and without a task
# yet. Its session starts with its first task, so it can be put into the
# bucket before.
CODEX=$(herdr_demo pane split "$CLAUDE" --direction down --ratio 0.5 --cwd "$CLI_REPO" | json "r['pane']['pane_id']")
herdr_demo pane run "$CODEX" "$DEMO/codex.sh" > /dev/null

# The rest happens while you watch. It needs the session of Claude Code to
# have started, and an agent that asks whether to trust the folder waits for
# your answer.
direct() {
    wait_for_file "$DEMO/claude.started" 600
    # The bucket with Claude Code in it, and Codex as an agent in none.
    wait_for_text "main .*1 agent" 60
    wait_for_text "not in a bucket" 60
    # As you would do it: add Codex to the bucket in the pane, with `a`.
    press Up 8
    press Down 1
    key a
    key Enter 1
    wait_for_text "2 agents" 20
    # Open the bucket: the list of its entries.
    press Up 8
    key Enter 1
    # Both agents get their tasks at the same moment, when Codex asks nothing
    # about the folder any more. Codex is the slower one to start.
    waited=0
    while herdr_demo pane read "$CODEX" --source visible | grep -qi "trust"; do
        waited=$((waited + 1))
        [ "$waited" -lt 600 ] || { echo "Codex still asks about the folder"; return 1; }
        sleep 1
    done
    herdr_demo pane send-text "$CODEX" "$(cat "$DEMO/task-codex.txt")" > /dev/null
    herdr_demo pane send-text "$CLAUDE" "$(cat "$DEMO/task-claude.txt")" > /dev/null
    sleep 0.5
    herdr_demo pane send-keys "$CODEX" Enter > /dev/null
    herdr_demo pane send-keys "$CLAUDE" Enter > /dev/null
    # The Conductor pane gets the focus: Enter there opens an entry.
    herdr_demo pane focus --pane "$CLAUDE" --direction right > /dev/null
    echo "done"
}
direct > "$DEMO/director.log" 2>&1 &
echo $! > "$DEMO/director.pid"

echo "The demo starts. If Claude Code asks about the folder, choose \"Yes, I trust this folder\" in its pane."
echo "Both agents then get a task. In the Conductor pane, Enter opens an entry and Tab changes the list."
echo "It has Herdr's default keys: detach with ctrl+b, then q."
echo "Remove it afterwards with: scripts/demo.sh clean"
if [ -n "${HC_DEMO_NO_ATTACH:-}" ]; then
    exit 0
fi
exec env HOME="$DEMO/home" XDG_CONFIG_HOME="$DEMO" XDG_STATE_HOME="$DEMO/state" \
    herdr session attach "$SESSION"
