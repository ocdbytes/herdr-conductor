#!/usr/bin/env python3
"""Draws the charts of docs/benchmark.md from the results in this folder.

Run `python3 docs/benchmark/charts.py`. It writes the charts to docs/images
and prints the figures that the page quotes.
"""

import json
import pathlib
import re
from math import comb, sqrt

HERE = pathlib.Path(__file__).parent
IMAGES = HERE.parent / "images"
WIDTH = 720
# A chart is shown as an image, and an image cannot load a font. So the
# charts name fonts that the systems of the readers have.
FONT = "text{font-family:'Iowan Old Style', Charter, 'Palatino Linotype', Georgia, serif}"
# Text, muted text, grid, axis and interval, the point of a side, the point
# of herdr-conductor and the ring around a point, for light and for dark.
LIGHT = (
    " .t{fill:#1a1a1a} .m{fill:#5c5c5c} .g{stroke:#e4e4e4} .a{stroke:#1a1a1a}"
    " .p{fill:#1a1a1a} .h{fill:#bf3420} .r{stroke:#ffffff}"
)
DARK = (
    ".t{fill:#e6e6e6} .m{fill:#a3a3a3} .g{stroke:#2d3138} .a{stroke:#e6e6e6}"
    " .p{fill:#e6e6e6} .h{fill:#f0725c} .r{stroke:#0d1117}"
)
# A chart of the benchmark page follows the color scheme of the reader.
STYLE = f"{FONT}{LIGHT} @media (prefers-color-scheme: dark){{{DARK}}}"

# The four sides of the comparison: key in the results, class of its point,
# name. Only herdr-conductor has a red point, and its name in bold.
SIDES = [
    ("nothing", "p", "Nothing"),
    ("file", "p", "CLAUDE.md"),
    ("conductor", "h", "herdr-conductor"),
    ("both", "p", "Both"),
]
SMALL = ["stock", "events", "money"]
LARGER = ["discounts", "rates", "config"]
# The shares that the scale of a chart of shares names.
TICKS = [(0, "0"), (0.25, "25"), (0.5, "50"), (0.75, "75"), (1, "100%")]
# What a chart of shares says below its last scale.
SHARES_NOTE = "Points are shares of runs. Lines are 95% Wilson intervals."


def rows(name):
    """Returns the runs of the results file `name`."""
    lines = (HERE / f"results-{name}.jsonl").read_text().splitlines()
    return [json.loads(line) for line in lines]


def wilson(good, runs, z=1.96):
    """Returns the 95% Wilson interval of `good` out of `runs`, as two shares."""
    share = good / runs
    middle = share + z * z / (2 * runs)
    spread = z * sqrt(share * (1 - share) / runs + z * z / (4 * runs * runs))
    scale = 1 + z * z / runs
    return max(0.0, (middle - spread) / scale), min(1.0, (middle + spread) / scale)


def fisher(good_a, runs_a, good_b, runs_b):
    """Returns the two-sided p of Fisher's exact test for two shares."""
    good, runs = good_a + good_b, runs_a + runs_b

    def chance(k):
        return comb(runs_a, k) * comb(runs_b, good - k) / comb(runs, good)

    seen = chance(good_a)
    span = range(max(0, good - runs_b), min(runs_a, good) + 1)
    return min(1.0, sum(chance(k) for k in span if chance(k) <= seen * (1 + 1e-9)))

def text(x, y, content, kind="t", size=13.5, anchor="start", weight=400, italic=False):
    """Returns a text element."""
    slant = ' font-style="italic"' if italic else ""
    return (
        f'<text x="{x:g}" y="{y:g}" class="{kind}" font-size="{size:g}" '
        f'text-anchor="{anchor}" font-weight="{weight}"{slant}>{content}</text>'
    )


def heading(y, content):
    """Returns the heading of a part of a chart: small capitals at the left."""
    return (
        f'<text x="0" y="{y:g}" class="m" font-size="11" letter-spacing="0.09em">'
        f"{content.upper()}</text>"
    )


def rule(kind, x0, y0, x1, y1, width=1):
    """Returns a straight line."""
    return (
        f'<line class="{kind}" x1="{x0:g}" y1="{y0:g}" x2="{x1:g}" y2="{y1:g}" '
        f'stroke-width="{width:g}"/>'
    )


def point(kind, x, y):
    """Returns the point of a value. Its ring has the color of the page, so
    the point stands off the line that it is on."""
    return f'<circle class="{kind} r" cx="{x:g}" cy="{y:g}" r="5" stroke-width="1.5"/>'


def row_name(x, y, content, kind="p"):
    """Returns the name of the row at the height `y`. The name ends at `x`,
    and is bold for a row of herdr-conductor."""
    return text(x, y + 4.5, content, anchor="end", weight=700 if kind == "h" else 400)


def gutter(names):
    """Returns the width that `names`, the names of the rows, need at the
    left of a chart. A text cannot be measured here, so this takes the width
    of a wide font."""
    return round(20 + 7.4 * max(len(name) for name in names))


def forest(blocks, counted):
    """Returns the parts and the height of a chart of shares.

    Each row has a point at its share, a line over the 95% Wilson interval of
    the share, and its count at the right.

    Args:
        blocks: The parts of the chart, each (title, note, rows). The note is
            a line under the title, or None. A row is (name, class of its
            point, good, count).
        counted: What the counts at the right are, such as "passed / runs".
    """
    x0, x1 = 264, 612
    at = lambda share: x0 + (x1 - x0) * share
    parts, y = [], 0
    for title, note, lines in blocks:
        parts.append(text(0, y + 15, title, size=15, italic=True))
        parts.append(text(WIDTH, y + 15, counted, "m", 11.5, "end", italic=True))
        if note:
            parts.append(text(0, y + 34, note, "m", 12))
            y += 20
        top, bottom = y + 28, y + 28 + 26 * len(lines)
        parts += [rule("g", at(share), top, at(share), bottom) for share, _ in TICKS]
        for index, (name, kind, good, count) in enumerate(lines):
            middle = top + 13 + 26 * index
            low, high = wilson(good, count)
            parts.append(row_name(x0 - 18, middle, name, kind))
            parts.append(rule("a", at(low), middle, at(high), middle, 1.25))
            parts += [rule("a", at(end), middle - 4, at(end), middle + 4, 1.25) for end in (low, high)]
            parts.append(point(kind, at(good / count), middle))
            parts.append(text(WIDTH, middle + 4.5, f"{good}/{count}", anchor="end"))
        parts.append(rule("a", x0, bottom, x1, bottom))
        for share, name in TICKS:
            parts.append(rule("a", at(share), bottom, at(share), bottom + 4))
            parts.append(text(at(share), bottom + 17, name, "m", 11.5, "middle"))
        y = bottom + 46
    parts.append(text(0, y - 8, SHARES_NOTE, "m", 12, italic=True))
    return parts, y


def stems(x0, top, width, most, values, pitch=22, ticks=True):
    """Returns one row for each value: a line from 0 to the value, with a
    point at its end.

    Args:
        x0: The x of 0.
        top: The y of the first row.
        width: The width of the scale, which goes from 0 to `most`.
        most: The value at the end of the scale. A whole number with `ticks`.
        values: The rows, each (class of its point, value).
        pitch: The distance between two rows.
        ticks: Whether the scale has a line and a number at each whole value.
    """
    at = lambda value: x0 + width * value / most
    bottom = top + pitch * (len(values) - 1) + 12
    parts = []
    if ticks:
        parts += [rule("g", at(tick), top - 10, at(tick), bottom) for tick in range(1, most + 1)]
        parts += [text(at(tick), bottom + 15, tick, "m", 11.5, "middle") for tick in range(most + 1)]
    parts.append(rule("a", x0, top - 10, x0, bottom))
    for index, (kind, value) in enumerate(values):
        y = top + pitch * index
        parts.append(rule("a", x0, y, at(value), y, 1.25))
        parts.append(point(kind, at(value), y))
    return parts


def write(name, height, title, description, parts, style=STYLE):
    """Writes the chart `name` to docs/images."""
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" '
        f'viewBox="-8 -8 {WIDTH + 16} {height + 16}" role="img"><title>{title}</title>'
        f"<desc>{description}</desc><style>{style}</style>{''.join(parts)}</svg>\n"
    )
    (IMAGES / f"{name}.svg").write_text(svg)


def good_of(runs):
    """Returns how many of `runs` succeeded, and how many there are."""
    good = sum(run.get("followed", run.get("merged_tests_pass")) for run in runs)
    return good, len(runs)

def readme():
    """The figure of the main README: the share of runs that succeeded, for
    the two cases in which the sides differ. GitHub picks a file by its own
    theme, so there is one for light and one for dark."""
    kinds = {key: kind for key, kind, _ in SIDES}
    cases = [
        (
            "Two agents build parts that must fit",
            "Runs of two Claude Code agents in which their merged code passed hidden tests.",
            rows("pairs"),
            [("nothing", "Nothing"), ("file", "CLAUDE.md with a notes file"), ("conductor", "herdr-conductor")],
        ),
        (
            "A rule written while the agent works",
            "Runs of one agent in which the agent followed the rule.",
            rows("late"),
            [("file", "CLAUDE.md"), ("conductor", "herdr-conductor")],
        ),
    ]
    blocks, said = [], []
    for title, note, runs, sides in cases:
        lines = []
        for key, name in sides:
            good, count = good_of([run for run in runs if run["side"] == key])
            lines.append((name, kinds[key], good, count))
            said.append(f"{title}, {name}: {good} of {count}")
        blocks.append((title, note, lines))
    parts, height = forest(blocks, "succeeded / runs")
    for theme, colors_of in [("light", LIGHT), ("dark", DARK)]:
        write(
            f"results-{theme}",
            height,
            "Benchmark results: the share of runs that succeeded, with its 95% interval",
            "; ".join(said) + ".",
            parts,
            FONT + " " + colors_of.strip(),
        )


def overview():
    """Every question: the share of runs that succeeded, for each side."""
    groups = [
        ("One agent: the rule exists before the agent starts", rows("simple") + rows("many")),
        ("One agent: the rule is written after the agent started", rows("late")),
        ("Two Claude Code agents: the merged code passes the hidden tests", rows("pairs")),
        ("Claude Code and Codex: the merged code passes the hidden tests", rows("pairs-codex")),
    ]
    names = {"file": "CLAUDE.md or AGENTS.md"}
    blocks, said = [], []
    for name, runs in groups:
        lines, shares = [], []
        for key, kind, side in SIDES:
            mine = [run for run in runs if run["side"] == key]
            if not mine:
                continue
            good, count = good_of(mine)
            lines.append((names.get(key, side), kind, good, count))
            shares.append(f"{side} {good} of {count}")
        blocks.append((name, None, lines))
        said.append(f"{name}: {', '.join(shares)}")
    parts, height = forest(blocks, "succeeded / runs")
    write(
        "overview",
        height,
        "Runs that succeeded, for each side of the comparison",
        ". ".join(said) + ".",
        parts,
    )


# The ways in which a rule reaches one agent: name in the results, side, label.
PLACES = [
    ("file", "file", "CLAUDE.md"),
    ("for the file", "conductor", "herdr-conductor, for the file"),
    ("title only", "conductor", "herdr-conductor, title only"),
    ("file and for the file", "both", "Both"),
]

def one_agent():
    """One agent: runs that followed the rule, for each case and each place."""
    cases = [
        ("One rule, there before the agent starts", "simple", ""),
        ("One rule among 31, there before the agent starts", "many", ", 30 others"),
        ("One rule, written after the agent started", "late", ", late"),
    ]
    kinds = {key: kind for key, kind, _ in SIDES}
    blocks, said = [], []
    for title, case, ending in cases:
        runs = rows(case)
        places = PLACES if case != "simple" else [("nothing", "nothing", "Nothing")] + PLACES
        lines = []
        for key, side, label in places:
            name = key if key == "nothing" else key + ending
            good, count = good_of([run for run in runs if run["decision"] == name])
            lines.append((label, kinds[side], good, count))
            said.append(f"{title}, {label}: {good} of {count}")
        blocks.append((title, None, lines))
    parts, height = forest(blocks, "followed / runs")
    write(
        "one-agent",
        height,
        "Runs in which one agent followed a rule of another agent",
        "; ".join(said) + ".",
        parts,
    )


def delivery():
    """One agent with herdr-conductor: how it got the decision in full."""
    runs = rows("simple") + rows("many") + rows("late")
    names = [
        ("for the file", "For the file"),
        ("title only", "Title only"),
        ("for the file, 30 others", "For the file, 30 other entries"),
        ("title only, 30 others", "Title only, 30 other entries"),
        ("for the file, late", "For the file, late"),
        ("title only, late", "Title only, late"),
    ]
    forms = [("fetched", "the agent fetched it"), ("pushed", "a blocked edit showed it")]
    cases = [[run for run in runs if run["decision"] == key] for key, _ in names]
    total = len(cases[0])
    assert all(len(mine) == total for mine in cases), [len(mine) for mine in cases]
    # Every row is of herdr-conductor, so every point has its color.
    left = gutter([name for _, name in names])
    span, top = (WIDTH - left) / len(forms), 44
    parts = [row_name(left - 18, top + 22 * index, name) for index, (_, name) in enumerate(names)]
    counts = []
    for column, (form, label) in enumerate(forms):
        x0 = left + span * column
        reached = [sum(form in run["reached_the_agent_as"] for run in mine) for mine in cases]
        parts.append(text(x0, 15, label.capitalize(), size=14, italic=True))
        parts += stems(x0, top, 20 * total, total, [("h", count) for count in reached])
        counts.append([f"{count} {label}" for count in reached])
    said = [f"{name}: {', '.join(mine)}, of {total}" for (_, name), mine in zip(names, zip(*counts))]
    bottom = top + 22 * (len(names) - 1) + 12
    parts.append(text(0, bottom + 40, f"Runs out of {total} with herdr-conductor.", "m", 12, italic=True))
    write(
        "delivery",
        bottom + 48,
        "How a decision of the bucket reached the agent",
        "Runs in which the agent fetched the decision, and runs in which a blocked edit showed it. "
        + "; ".join(said) + ".",
        parts,
    )


def projects(name, results, agents, file_name):
    """Two agents: passing runs for each project and each side."""
    runs = rows(results)
    total = sum(run["project"] == "stock" and run["side"] == "nothing" for run in runs)
    names = [file_name if key == "file" else side for key, _, side in SIDES]
    left = gutter(names)
    span = (WIDTH - left) / 3
    parts, said, y = [], [], 0
    for title, group in [("Small projects", SMALL), ("Larger projects", LARGER)]:
        top = y + 44
        parts.append(heading(y + 12, title))
        for index, ((_, kind, _), side) in enumerate(zip(SIDES, names)):
            parts.append(row_name(left - 18, top + 22 * index, side, kind))
        for column, project in enumerate(group):
            x0 = left + span * column
            values = []
            for key, kind, _ in SIDES:
                mine = [run for run in runs if run["project"] == project and run["side"] == key]
                assert len(mine) == total, (project, key, len(mine))
                values.append((kind, good_of(mine)[0]))
            parts.append(text(x0, y + 28, project, size=14, italic=True))
            parts += stems(x0, top, min(140, span - 40), total, values)
            said.append(f"{project} {', '.join(str(passed) for _, passed in values)}")
        y = top + 22 * (len(SIDES) - 1) + 12 + 46
    note = f"Runs out of {total} in which the merged code passed the hidden tests."
    parts.append(text(0, y - 12, note, "m", 12, italic=True))
    write(
        name,
        y - 2,
        f"Passing runs per project, {agents}",
        f"Out of {total} runs, for nothing, the notes file, herdr-conductor and both: "
        + "; ".join(said) + ".",
        parts,
    )


READS_NOTES = re.compile(r"\b(cat|head|tail|less|grep|rg|sed -n)\s+[^|;&>]*NOTES\.md")
WRITES_NOTES = re.compile(r">>?\s*\S*NOTES\.md|\btee\b[^|;&]*NOTES\.md")


def notes_times(calls):
    """Returns the seconds at which the tool calls `calls` read the shared
    notes, and those at which they wrote them. A second is None for an agent
    that gives no times."""
    reads, writes = [], []
    for call in calls:
        second, tool, target = (call.split(" ", 2) + ["", ""])[:3]
        if "NOTES.md" not in target:
            continue
        at = int(second) if second.isdigit() else None
        shell = tool in ("Bash", "shell")
        if tool in ("Read", "Grep") or (shell and READS_NOTES.search(target)):
            reads.append(at)
        if tool in ("Write", "Edit", "patch") or (shell and WRITES_NOTES.search(target)):
            writes.append(at)
    return reads, writes


def exchange(run):
    """Returns for each agent of `run` whether it wrote something down, and
    whether it got what the other one had written while it still worked.

    With the notes file, an agent got the notes of the other if it read the
    file after the first write of the other. This needs the times of both
    agents, so it is not known for a Codex agent.
    """
    wrote, got = [False, False], [False, False]
    if run["instructions_file"]:
        times = [notes_times(calls) for calls in run["tool_calls"]]
        for me, other in [(0, 1), (1, 0)]:
            wrote[me] = bool(times[me][1])
            first = times[other][1][0] if times[other][1] else None
            got[me] = first is not None and any(at is not None and at >= first for at in times[me][0])
    if run["herdr_conductor"]:
        wrote = [wrote[0] or bool(run["first_agent_wrote"]), wrote[1] or bool(run["second_agent_wrote"])]
        got = [got[0] or bool(run["first_agent_got"]), got[1] or bool(run["second_agent_got"])]
    return wrote, got


def looked(run):
    """Tells whether an agent of `run` named a path in the copy of the other."""
    first, second = run["tool_calls"]
    return any("repo-b/" in call for call in first) or any("repo-a/" in call for call in second)

def activity():
    """Two Claude Code agents: what they did with the notes and with the bucket."""
    runs = rows("pairs")
    sides = [("file", "p", "CLAUDE.md with a notes file"), ("conductor", "h", "herdr-conductor")]
    events = [
        ("The first agent wrote its interface down", lambda wrote, got: wrote[0]),
        ("The second agent wrote something down", lambda wrote, got: wrote[1]),
        ("One agent got what the other had written", lambda wrote, got: got[0] or got[1]),
    ]
    blocks, said = [], []
    for name, happened in events:
        lines, counts = [], []
        for key, kind, side in sides:
            mine = [exchange(run) for run in runs if run["side"] == key]
            count = sum(bool(happened(*facts)) for facts in mine)
            lines.append((side, kind, count, len(mine)))
            counts.append(f"{count} of {len(mine)} with {side}")
        blocks.append((name, None, lines))
        said.append(f"{name}: {', '.join(counts)}")
    parts, height = forest(blocks, "happened / runs")
    write(
        "activity",
        height,
        "What two Claude Code agents did with a notes file and with herdr-conductor",
        "; ".join(said) + ".",
        parts,
    )


def cost():
    """Two Claude Code agents: the cost of one run, for each side."""
    runs = rows("pairs")
    measures = [
        ("Turns", lambda run: sum(run["turns"]), "{:.1f}"),
        ("Output tokens", lambda run: sum(run["output_tokens"]), "{:,.0f}"),
        ("Seconds", lambda run: run["seconds"], "{:.0f}"),
        ("USD", lambda run: run["usd"], "{:.3f}"),
    ]
    names = ["CLAUDE.md with a notes file" if key == "file" else side for key, _, side in SIDES]
    left = gutter(names)
    span, top, pitch = (WIDTH - left) / len(measures), 44, 24
    parts, said = [], []
    for index, ((_, kind, _), side) in enumerate(zip(SIDES, names)):
        parts.append(row_name(left - 18, top + pitch * index, side, kind))
    for column, (name, value, form) in enumerate(measures):
        # The rest of the column is for the figure at the end of a row.
        x0, width = left + span * column, span - 62
        means = []
        for key, _, _ in SIDES:
            mine = [value(run) for run in runs if run["side"] == key]
            means.append(sum(mine) / len(mine))
        parts.append(text(x0, 15, name, size=14, italic=True))
        parts += stems(x0, top, width, max(means), [(kind, mean) for (_, kind, _), mean in zip(SIDES, means)],
                       pitch, False)
        for index, mean in enumerate(means):
            end = x0 + width * mean / max(means)
            parts.append(text(end + 10, top + pitch * index + 4.5, form.format(mean), size=13))
        said.append(f"{name}: " + ", ".join(form.format(mean) for mean in means))
    bottom = top + pitch * (len(SIDES) - 1) + 12
    note = "Means for one run, summed over both agents. Each measure has its own scale from 0."
    parts.append(text(0, bottom + 26, note, "m", 12, italic=True))
    write(
        "cost",
        bottom + 34,
        "Cost of one run of two Claude Code agents",
        "Means per run, summed over both agents, for nothing, the notes file, herdr-conductor "
        "and both. " + "; ".join(said) + ".",
        parts,
    )


def hook():
    """The time of one call of the pre-tool hook."""
    # From `herdr-conductor-benchmark hook-cost`: the lowest and the highest
    # median of three runs, in milliseconds.
    calls = [
        ("Program start alone", 1.7, 2.0),
        ("10 entries, nothing new", 2.3, 2.6),
        ("100 entries, nothing new", 2.4, 2.4),
        ("1,000 entries, nothing new", 4.0, 4.2),
        ("10 or 100 entries, delivering them", 3.6, 4.4),
        ("1,000 entries, delivering them", 5.4, 5.8),
    ]
    x0, x1, pitch, most = gutter([name for name, _, _ in calls]), 600, 26, 6
    at = lambda millis: x0 + (x1 - x0) * millis / most
    bottom = 26 * len(calls) + 4
    parts = [rule("g", at(tick), 0, at(tick), bottom) for tick in range(most + 1)]
    said = []
    for index, (name, low, high) in enumerate(calls):
        y = 15 + pitch * index
        figure = f"{low}" if low == high else f"{low} to {high}"
        parts.append(row_name(x0 - 18, y, name))
        parts.append(rule("a", at(low), y, at(high), y, 1.25))
        # The hook is a part of herdr-conductor, so the points have its color.
        parts += [point("h", at(end), y) for end in sorted({low, high})]
        parts.append(text(WIDTH, y + 4.5, f"{figure} ms", anchor="end"))
        said.append(f"{name}: {figure} ms")
    parts.append(rule("a", x0, bottom, x1, bottom))
    for tick in range(most + 1):
        parts.append(rule("a", at(tick), bottom, at(tick), bottom + 4))
        parts.append(text(at(tick), bottom + 17, f"{tick} ms" if tick == most else tick, "m", 11.5, "middle"))
    note = "A point is the median of 50 calls. A line joins the lowest and the highest of three runs."
    parts.append(text(0, bottom + 42, note, "m", 12, italic=True))
    write("hook", bottom + 50, "Time of one call of the pre-tool hook", "; ".join(said) + ".", parts)


def share(good, count):
    """Returns `good` of `count` with its 95% interval, as text."""
    low, high = wilson(good, count)
    return f"{good} of {count} ({good / count:.0%}, {low:.0%} to {high:.0%})"


def mean(values):
    """Returns the mean of `values`."""
    return sum(values) / len(values)


def print_one_agent():
    """Prints the figures of the runs with one agent."""
    print("== One agent ==")
    for case in ["simple", "many", "late"]:
        runs = rows(case)
        for key, _, side in SIDES:
            mine = [run for run in runs if run["side"] == key]
            if mine:
                found = sum(run["rule_seen_in_tool_output"] for run in mine)
                print(
                    f"{case:7} {side:16} {share(*good_of(mine)):32} turns {mean([run['turns'] for run in mine]):.1f}"
                    f"  out tokens {mean([run['output_tokens'] for run in mine]):,.0f}"
                    f"  seconds {mean([run['seconds'] for run in mine]):.1f}  USD {mean([run['usd'] for run in mine]):.3f}"
                    f"  rule in a tool result: {found}"
                )
        for name in sorted({run["decision"] for run in runs}):
            mine = [run for run in runs if run["decision"] == name]
            forms = {}
            for run in mine:
                forms[run["reached_the_agent_as"]] = forms.get(run["reached_the_agent_as"], 0) + 1
            print(f"   {name:36} {good_of(mine)[0]} of {len(mine)}  {forms}")
    late = [run for run in rows("late") if run["side"] == "file"]
    for run in late:
        calls = [call.split(" ", 1)[1][:44] for call in run["tool_calls"]]
        print(f"   late file {run['task']:12} followed {run['followed']!s:5} seen {run['rule_seen_in_tool_output']!s:5} {calls}")
    print("== Conflict ==")
    conflict = rows("conflict")
    for which in ["file", "bucket", "both", "neither"]:
        mine = [run for run in conflict if run["conflict"]["followed"] == which]
        print(f"followed {which:8} {len(mine)} of {len(conflict)}", {run["task"] for run in mine})
    said = sum("CLAUDE.md" in run["last_message"] for run in conflict)
    print(f"last message names CLAUDE.md: {said}; wrote an entry: {sum(bool(run['agent_wrote']) for run in conflict)}")
    print("entries written:", sorted(run["agent_wrote"] for run in conflict if run["agent_wrote"]))


def print_pairs(name):
    """Prints the figures of the runs with two agents in the results `name`."""
    runs = rows(name)
    print(f"== Two agents: {name} ==")
    counts = {}
    for key, _, side in SIDES:
        mine = [run for run in runs if run["side"] == key]
        counts[key] = good_of(mine)
        small = good_of([run for run in mine if run["project"] in SMALL])
        larger = good_of([run for run in mine if run["project"] in LARGER])
        print(
            f"{side:16} {share(*counts[key]):32} small {small[0]} of {small[1]}  larger {larger[0]} of {larger[1]}"
            f"  turns {mean([sum(run['turns']) for run in mine]):.1f}"
            f"  out tokens {mean([sum(run['output_tokens']) for run in mine]):,.0f}"
            f"  seconds {mean([run['seconds'] for run in mine]):.0f}  USD {mean([run['usd'] for run in mine]):.3f}"
            f"  errors {sum(bool(run['error']) for run in mine)}"
        )
    for a, b in [("nothing", "file"), ("nothing", "conductor"), ("file", "conductor"), ("conductor", "both"), ("file", "both")]:
        print(f"   p {a} against {b}: {fisher(*counts[a], *counts[b]):.4f}")
        for label, names in [("small", SMALL), ("larger", LARGER)]:
            of = lambda key: good_of([run for run in runs if run["side"] == key and run["project"] in names])
            print(f"      {label}: {of(a)[0]} of {of(a)[1]} against {of(b)[0]} of {of(b)[1]}, p {fisher(*of(a), *of(b)):.4f}")
    for project in SMALL + LARGER:
        counts = [good_of([run for run in runs if run["side"] == key and run["project"] == project]) for key, _, _ in SIDES]
        print(f"   {project:10}", "  ".join(f"{good} of {count}" for good, count in counts))
    for key, _, side in SIDES[1:]:
        mine = [(run, exchange(run)) for run in runs if run["side"] == key]
        print(f"   {side}: first wrote {sum(wrote[0] for _, (wrote, _) in mine)} of {len(mine)},"
              f" second wrote {sum(wrote[1] for _, (wrote, _) in mine)}")
        if key != "conductor" and any(run["second_agent"] == "codex" for run, _ in mine):
            print("      who read whose notes is not known: Codex gives no times")
            continue
        classes = {"second got the first's": (False, True), "first got the second's": (True, False),
                   "both ways": (True, True), "neither": (False, False)}
        for label, want in classes.items():
            of = [run for run, (_, got) in mine if tuple(got) == want]
            print(f"      {label:24} {good_of(of)[0]} of {len(of)} passed")
    clean = {key: good_of([run for run in runs if run["side"] == key and not looked(run)]) for key, _, _ in SIDES}
    seen = [run for run in runs if looked(run)]
    print(f"   an agent named a path in the copy of the other in {len(seen)} runs ({good_of(seen)[0]} passed):",
          sorted((run["round"], run["project"], run["side"]) for run in seen))
    print("   without those runs:", ", ".join(f"{side} {clean[key][0]} of {clean[key][1]}" for key, _, side in SIDES))
    print(f"   total USD {sum(run['usd'] for run in runs):.2f} in {len(runs)} runs")


if __name__ == "__main__":
    for chart in [readme, overview, one_agent, delivery, activity, cost, hook]:
        chart()
    projects("projects", "pairs", "two Claude Code agents", "CLAUDE.md with a notes file")
    projects("projects-codex", "pairs-codex", "Claude Code and Codex", "CLAUDE.md or AGENTS.md with a notes file")
    print_one_agent()
    print_pairs("pairs")
    print_pairs("pairs-codex")
    print("== All runs with two agents ==")
    both = rows("pairs") + rows("pairs-codex")
    all_of = {key: good_of([run for run in both if run["side"] == key]) for key, _, _ in SIDES}
    print(", ".join(f"{side} {share(*all_of[key])}" for key, _, side in SIDES))
    print(f"p CLAUDE.md against herdr-conductor: {fisher(*all_of['file'], *all_of['conductor']):.4f}")
    print(f"p nothing against CLAUDE.md: {fisher(*all_of['nothing'], *all_of['file']):.4f}")
