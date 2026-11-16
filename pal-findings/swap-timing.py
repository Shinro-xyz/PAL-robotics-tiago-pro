#!/usr/bin/env python3
"""Swap timing, on the same clock as the relaunch baseline.

The hand-run rehearsal (`SWAP-REHEARSAL-2026-10-29.md`) reported 144-149 s from
"stop the affected set" to "after-state reached" — but 120 s of each run was
`default_controllers.launch.py` never returning (it also starts a `twist_relay`
that dies and is restarted forever, so the step ran until its timeout while the
controllers activated normally). That figure is a property of the script, not of
the swap, and it is useless for criterion 4, which compares a swap against a full
relaunch *on one clock*.

This derives the number the controllers actually took, from the run's own logs:

  relaunch  `timing-report.py`  first log line  -> last "Configured and activated"
  swap      this script         stop command    -> last "Configured and activated"

Same end predicate (all expected controllers active), same instrument (the ROS
log stamp on the `spawner` line), different start (a cold launch vs the stop
command). Per-stage breakdown comes from `logs/trace.txt`, which `test-swap.sh`
writes at second resolution unless a newer version stamps whole seconds with
fractions.

Why the log clock and not `ros2 control list_controllers`: each CLI poll costs
1-2 s to connect, and the baseline measured that lateness at a systematic 3.4-4.0
s. Using polls on one side and in-process state on the other would hand that side
free seconds.

Usage: python3 pal-findings/swap-timing.py pal-findings/runs/swap-1 [...]
       python3 pal-findings/swap-timing.py            (every runs/swap-* directory)
"""

from __future__ import annotations

import datetime
import glob
import os
import re
import sys
from dataclasses import dataclass, field

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RUNS = os.path.join(ROOT, "pal-findings", "runs")

EPOCH = re.compile(r"\[(\d{10}\.\d+)\]")
TRACE_UTC = re.compile(r"^\[(\d\d):(\d\d):(\d\d)\] ?(.*)$")
TRACE_EPOCH = re.compile(r"^\[(\d{10}\.\d+)\] ?(.*)$")

# Stage boundaries, in the order test-swap.sh emits them. The text is matched
# as a prefix of the trace message so the value interpolated into it (the end
# effector name) does not have to be known here.
STAGES = [
    ("stop", "stopping the affected set"),
    ("stopped", "survivors after stop"),
    ("delete", "deleting the gazebo entity"),
    ("rsp", "robot_state_publisher with"),
    ("spawn", "spawning the new model"),
    ("spawners", "controller spawners with"),
    ("after-state", "waiting for the after-state"),
    ("ready", "after-state reached"),
]

# Processes a swap must never touch: criterion 1's witnesses.
WITNESSES = ("gzserver", "twist_mux", "twist_marker", "joystick_relay", "add_analyzer")


@dataclass
class Swap:
    run: str
    direction: str
    stages: dict[str, float] = field(default_factory=dict)
    stop_to_active: float | None = None
    stop_to_ready: float | None = None
    spawners_span: float | None = None
    activated: int = 0
    controllers_before: str = "?"
    controllers_after: str = "?"
    expected: str = "?"
    plan_rc: str = "?"
    ok: bool = True
    legacy: bool = False
    kept: list[str] = field(default_factory=list)
    moved: list[str] = field(default_factory=list)
    recorded_swap_seconds: str = ""


def read_meta(path: str) -> tuple[dict[str, str], str]:
    """(fields, the '### swap rehearsal FROM -> TO' header) — older runs recorded
    the direction only in that header line."""
    meta: dict[str, str] = {}
    header = ""
    try:
        with open(path, encoding="utf8", errors="replace") as fh:
            for line in fh:
                if line.startswith("### swap rehearsal"):
                    header = line.split("tag=")[0].removeprefix("### swap rehearsal").strip()
                    continue
                if "=" in line and not line.startswith("#"):
                    key, _, value = line.strip().partition("=")
                    meta[key] = value
    except OSError:
        return {}, ""
    return meta, header


def run_date(meta: dict[str, str]) -> datetime.datetime | None:
    raw = meta.get("date", "")
    try:
        return datetime.datetime.strptime(raw, "%Y-%m-%dT%H:%M:%SZ").replace(
            tzinfo=datetime.timezone.utc
        )
    except ValueError:
        return None


def label_for(message: str) -> str:
    for label, prefix in STAGES:
        if message.startswith(prefix):
            return label
    return ""


def trace_stages(path: str, day: datetime.datetime | None) -> dict[str, float]:
    """stage label -> epoch seconds, first occurrence wins."""
    stages: dict[str, float] = {}
    try:
        with open(path, encoding="utf8", errors="replace") as fh:
            lines = fh.read().splitlines()
    except OSError:
        return stages
    for line in lines:
        epoch = TRACE_EPOCH.match(line)
        if epoch:
            label = label_for(epoch.group(2))
            if label:
                stages.setdefault(label, float(epoch.group(1)))
            continue
        utc = TRACE_UTC.match(line)
        if not utc or day is None:
            continue
        hh, mm, ss, message = utc.groups()
        label = label_for(message)
        if not label:
            continue
        stamp = day.replace(hour=0, minute=0, second=0) + datetime.timedelta(
            hours=int(hh), minutes=int(mm), seconds=int(ss)
        )
        stages.setdefault(label, stamp.timestamp())
    return stages


def stamp_stages(path: str) -> dict[str, float]:
    """The same, from `logs/stamps.txt`: `<message> <epoch>`, whole seconds with
    fractions, written by test-swap.sh so a stage boundary is not rounded down.
    Preferred over the trace when present."""
    stages: dict[str, float] = {}
    try:
        with open(path, encoding="utf8", errors="replace") as fh:
            lines = fh.read().splitlines()
    except OSError:
        return stages
    for line in lines:
        message, _, epoch = line.rpartition(" ")
        label = label_for(message)
        try:
            value = float(epoch)
        except ValueError:
            continue
        if label:
            stages.setdefault(label, value)
    return stages


def stamps(path: str, needle: str | None = None) -> list[float]:
    """Every ROS log stamp in a file, optionally only on lines containing needle."""
    found: list[float] = []
    try:
        with open(path, encoding="utf8", errors="replace") as fh:
            lines = fh.readlines()
    except OSError:
        return found
    for line in lines:
        if needle is not None and needle not in line:
            continue
        match = EPOCH.search(line)
        if match:
            found.append(float(match.group(1)))
    return found


def pids(path: str) -> dict[str, list[str]]:
    out: dict[str, list[str]] = {}
    try:
        with open(path, encoding="utf8", errors="replace") as fh:
            lines = fh.readlines()
    except OSError:
        return out
    for line in lines:
        key, _, value = line.strip().partition("=")
        if key:
            out[key] = value.split()
    return out


def analyse(run: str) -> Swap | None:
    meta, header = read_meta(os.path.join(run, "meta.txt"))
    if not meta:
        return None
    name = os.path.basename(run.rstrip("/"))
    stages = trace_stages(os.path.join(run, "logs", "trace.txt"), run_date(meta))
    stages.update(stamp_stages(os.path.join(run, "logs", "stamps.txt")))
    direction = f"{meta.get('from_ee', '?')} -> {meta.get('to_ee', '?')}"
    if "?" in direction and header:
        direction = header
    row = Swap(
        run=name,
        direction=direction,
        stages=stages,
        controllers_before=meta.get("controllers_active_before", "?"),
        controllers_after=meta.get("controllers_active_after", "?"),
        expected=meta.get("expected_controllers_after", "?"),
        plan_rc=meta.get("plan_check_rc", "?"),
        legacy="spawners_ready_seconds" not in meta,
        recorded_swap_seconds=meta.get("swap_seconds", ""),
    )
    # A run is good only if the after-state is the one the swap promised: the
    # expected controller count AND a passing plan check. A stall can reach the
    # last activation inside the good range with a controller missing
    # (runs/rswap-2), so the clock alone cannot decide. Runs from before the
    # spawners step was fixed are listed but kept out of min-of-N: their flow
    # waited on a process that never exits.
    count_ok = row.expected in ("", "?") or row.controllers_after == row.expected
    row.ok = row.plan_rc == "0" and count_ok and not row.legacy

    activations = stamps(os.path.join(run, "logs", "spawners.log"), "Configured and activated")
    row.activated = len(activations)
    # The spawner step's own start: the exact stamp when this script has one,
    # otherwise the trace line rounded down to the whole second.
    start = row.stages.get("spawners")

    if activations and row.stages.get("stop"):
        row.stop_to_active = max(activations) - row.stages["stop"]
    if activations and start:
        row.spawners_span = max(activations) - start
    if row.stages.get("stop") and row.stages.get("ready"):
        row.stop_to_ready = row.stages["ready"] - row.stages["stop"]

    before = pids(os.path.join(run, "before", "pids.txt"))
    after = pids(os.path.join(run, "after", "pids.txt"))
    for key in WITNESSES:
        if not before.get(key) or not after.get(key):
            continue
        (row.kept if before[key] == after[key] else row.moved).append(key)
    return row


def fmt(value: float | None, suffix: str = " s") -> str:
    return f"{value:.1f}{suffix}" if isinstance(value, float) else "n/a"


def stage_table(row: Swap) -> None:
    stop = row.stages.get("stop")
    print(f"  {'stage':12} {'at':>8}  {'since stop':>10}")
    for label, _ in STAGES:
        if label not in row.stages:
            continue
        at = row.stages[label]
        since = f"{at - stop:6.1f} s" if stop else "n/a"
        print(f"  {label:12} {at:8.0f}  {since:>10}")


def main() -> None:
    args = [a for a in sys.argv[1:] if not a.startswith("-")]
    if args:
        runs = [a if os.path.isdir(a) else os.path.join(RUNS, a) for a in args]
    else:
        runs = sorted(
            d for d in glob.glob(os.path.join(RUNS, "*swap-*")) if os.path.isdir(d)
        )
    rows = [r for r in (analyse(run) for run in runs) if r is not None]
    if not rows:
        print("no swap runs found", file=sys.stderr)
        sys.exit(2)

    print("per run — every time on the ROS log clock (see the module docstring)")
    for row in rows:
        print()
        mark = "" if row.ok else ("   (old script)" if row.legacy else "   ** FAILED RUN **")
        print(f"{row.run}  {row.direction}{mark}")
        stage_table(row)
        print(f"  {'':12} stop -> last controller activated   {fmt(row.stop_to_active)}"
              f"   ({row.activated} activations, spawner step alone "
              f"{fmt(row.spawners_span)})")
        print(f"  {'':12} stop -> after-state predicate      {fmt(row.stop_to_ready)}")
        print(f"  {'':12} controllers {row.controllers_before} -> "
              f"{row.controllers_after} (expected {row.expected}), "
              f"plan check rc={row.plan_rc}")
        moved = f"; MOVED: {', '.join(row.moved)}" if row.moved else ""
        print(f"  {'':12} witnesses with identical PIDs: "
              f"{', '.join(row.kept) or 'none'}{moved}")
        if row.recorded_swap_seconds:
            print(f"  {'':12} script's own clock (incl. any timeout) was "
                  f"{row.recorded_swap_seconds} s")

    good = [row for row in rows if row.ok]
    by_direction: dict[str, list[float]] = {}
    for row in good:
        if isinstance(row.stop_to_active, float):
            by_direction.setdefault(row.direction, []).append(row.stop_to_active)
    print()
    print("min-of-N over good runs only (after-state reached AND plan check passed)")
    for direction, values in sorted(by_direction.items()):
        print(f"  {direction:34} N={len(values)}  {min(values):.1f} s")

    spans = [row.spawners_span for row in good if isinstance(row.spawners_span, float)]
    if spans:
        print(f"  {'spawner step alone (min-of-N)':34} N={len(spans)}  {min(spans):.1f} s")

    ready = [row.stop_to_ready for row in good if isinstance(row.stop_to_ready, float)]
    if ready:
        print(f"  {'stop -> after-state (min-of-N)':34} N={len(ready)}  {min(ready):.1f} s"
              "   (includes any step that waited on a process)")

    failed = [row for row in rows if not row.ok]
    if failed:
        print()
        print("excluded from min-of-N:")
        for row in failed:
            why = "old script" if row.legacy else "failed"
            print(f"  {row.run:20} {row.direction:34} {why:10} "
                  f"{row.controllers_after}/{row.expected} controllers, "
                  f"plan rc={row.plan_rc}")


if __name__ == "__main__":
    main()
