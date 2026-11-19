#!/usr/bin/env python3
"""Relance baseline report: cold start -> stack ready, on two clocks.

Reads `runs/<tag>/` directories produced by `test-ee.sh` and prints, per value,
min-of-N for three timings:

  poll      what the probe reported (ros2 CLI polls, ~1-2 s per call)
  log       what actually happened: first log line -> last "Configured and activated"
  delta     the systematic lateness of the poll clock (~4 s)

Why two clocks: criterion 4 compares a swap against a relaunch. If one side is
measured with in-process checks and the other with ros2 CLI polls, the swap gets
several free seconds. This prints both so the choice is explicit.

Usage: python3 demo-a/../pal-findings/timing-report.py <tag> [<tag> ...]
       python3 pal-findings/timing-report.py runs/baseline-*/   (expanded by shell)
"""

from __future__ import annotations

import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RUNS = os.path.join(ROOT, "pal-findings", "runs")
TS = re.compile(r"\[(\d{10}\.\d{6,9})\]")


def read_meta(path: str) -> dict[str, str]:
    meta: dict[str, str] = {}
    try:
        with open(path, encoding="utf8", errors="replace") as fh:
            for line in fh:
                if "=" in line and not line.startswith("#"):
                    key, _, value = line.strip().partition("=")
                    meta[key] = value
    except OSError:
        return {}
    return meta


def stamp(line: str) -> float | None:
    match = TS.search(line)
    return float(match.group(1)) if match else None


def command_derived(tag: str, log_path: str) -> float | None:
    """Command issue -> last 'Configured and activated' timestamp.

    The **headline clock**, and the only one that can be compared with the swap: the swap's
    start is the moment the request leaves the shell, so the relaunch's start has to be the
    moment its command left the shell too (`cmd_issue.stamp`, written immediately before
    `setsid ros2 launch`). `log_derived` starts at the launch's first log line — after
    `ros2 launch` imported ament and built its description — which is why the two arms used to
    look further apart than they are.
    """
    try:
        with open(os.path.join(tag, "cmd_issue.stamp"), encoding="utf8") as fh:
            issued = float(fh.read().strip())
    except (OSError, ValueError):
        return None
    try:
        with open(log_path, encoding="utf8", errors="replace") as fh:
            activated = [
                s for line in fh
                if "Configured and activated" in line and (s := stamp(line)) is not None
            ]
    except OSError:
        return None
    return max(activated) - issued if activated else None


def log_derived(log_path: str) -> float | None:
    """First log timestamp -> last 'Configured and activated' timestamp."""
    try:
        with open(log_path, encoding="utf8", errors="replace") as fh:
            lines = fh.readlines()
    except OSError:
        return None
    stamps = [s for line in lines if (s := stamp(line)) is not None]
    activated = [
        s for line in lines
        if "Configured and activated" in line and (s := stamp(line)) is not None
    ]
    if not stamps or not activated:
        return None
    return max(activated) - min(stamps)


def number(value: str | None) -> float | None:
    try:
        return float(value) if value is not None else None
    except (TypeError, ValueError):
        return None


def main() -> None:
    tags = [a for a in sys.argv[1:] if not a.startswith("-")]
    if not tags:
        tags = sorted(glob.glob(os.path.join(RUNS, "baseline*")))
    else:
        tags = [t if os.path.isdir(t) else os.path.join(RUNS, t) for t in tags]

    rows = []
    for tag in tags:
        meta = read_meta(os.path.join(tag, "meta.txt"))
        if not meta:
            continue
        cmd = meta.get("cmd", "")
        value = (
            "pal-pro-gripper" if "pal-pro-gripper" in cmd
            else "no-end-effector" if "no-end-effector" in cmd
            else "?"
        )
        rows.append(
            {
                "tag": os.path.basename(tag.rstrip("/")),
                "value": value,
                "poll_node": number(meta.get("moveit_node_seconds")),
                "poll_ctrl": number(meta.get("controllers_seconds")),
                "log": log_derived(os.path.join(tag, "launch.log")),
                "cmd": command_derived(tag, os.path.join(tag, "launch.log")),
                "controllers": meta.get("controllers_active"),
                "verdict": meta.get("verdict"),
            }
        )

    if not rows:
        print("no runs found", file=sys.stderr)
        sys.exit(2)

    print(f"{'tag':24} {'value':18} {'poll node':>9} {'poll ctrl':>9} {'log ctrl':>8} "
          f"{'cmd->ctrls':>10} {'d':>4} {'ctrls':>5}  verdict")
    for r in rows:
        delta = (
            f"{r['poll_ctrl'] - r['log']:.1f}"
            if r["poll_ctrl"] is not None and r["log"] is not None else "?"
        )
        fmt = lambda x: f"{x:.1f}" if isinstance(x, float) else "never"  # noqa: E731
        cmd = f"{r['cmd']:.1f}" if isinstance(r["cmd"], float) else "no stamp"
        print(f"{r['tag']:24} {r['value']:18} {fmt(r['poll_node']):>9} "
              f"{fmt(r['poll_ctrl']):>9} {fmt(r['log']):>8} {cmd:>10} {delta:>4} "
              f"{r['controllers'] or '?':>5}  {r['verdict']}")

    print()
    for value in sorted({r["value"] for r in rows}):
        subset = [r for r in rows if r["value"] == value]
        def minimum(key: str, subset: list[dict] = subset) -> str:
            vals = [r[key] for r in subset if isinstance(r[key], float)]
            return f"{min(vals):.1f} s" if vals else "n/a"
        print(f"{value:18} N={len(subset)}  min-of-N: poll node {minimum('poll_node')}, "
              f"poll controllers {minimum('poll_ctrl')}, log-derived {minimum('log')}, "
              f"**command->controllers {minimum('cmd')}**")


if __name__ == "__main__":
    main()
