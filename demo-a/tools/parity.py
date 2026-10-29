#!/usr/bin/env python3
"""Rung 3: does the declaration predict what the image actually does?

For every end-effector value PAL's menu offers, put two verdicts side by side:
what the block says about the public simulation target, and what the Phase 0
probe measured (`pal-findings/runs/*/meta.txt`). A value with no block is
refused by construction -- which is the point of the fourth row.

Usage: python3 demo-a/tools/parity.py [output.txt]
Exit code is 1 on any disagreement.
"""

from __future__ import annotations

import os
import sys

try:
    import yaml
except ImportError:  # Debian ships PyYAML outside the venv's sys.path
    sys.path.append("/usr/lib/python3/dist-packages")
    import yaml

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
RUNS = os.path.join(ROOT, "pal-findings", "runs")
BLOCKS = os.path.join(ROOT, "demo-a", "blocks")
MENU = ("pal-pro-gripper", "no-end-effector", "custom", "allegro-hand")
MEASURED = {"survived_window": "accept", "died_before_sample": "refuse"}


def read_block(value: str) -> dict | None:
    path = os.path.join(BLOCKS, f"{value}.yaml")
    try:
        with open(path, encoding="utf8") as fh:
            return yaml.safe_load(fh)
    except OSError:
        return None


def read_run(value: str) -> dict:
    path = os.path.join(RUNS, f"ee-{value}", "meta.txt")
    meta: dict[str, str] = {}
    try:
        with open(path, encoding="utf8") as fh:
            for line in fh:
                if "=" in line:
                    key, _, val = line.strip().partition("=")
                    meta[key] = val
    except OSError:
        return {}
    return meta


def main() -> None:
    out_path = sys.argv[1] if len(sys.argv) > 1 else None
    lines: list[str] = []
    disagree = 0

    lines.append("Parity - what the declaration says vs what the image did")
    lines.append("")
    lines.append("| value | block says (humble_public_sim) | measured 26 Oct | agree |")
    lines.append("| --- | --- | --- | --- |")

    for value in MENU:
        block = read_block(value)
        if block is None:
            said = "refuse (no block)"
        else:
            said = (block.get("admission") or {}).get("targets", {}).get(
                "humble_public_sim", "(unstated)"
            )
        meta = read_run(value)
        verdict = meta.get("verdict", "(no run)")
        observed = MEASURED.get(verdict, verdict)
        ok = said.split()[0] == observed
        if not ok:
            disagree += 1
        lines.append(f"| `{value}` | {said} | {verdict} -> {observed} | {'yes' if ok else 'NO'} |")

    lines.append("")
    details = []
    for value in MENU:
        meta = read_run(value)
        if meta:
            details.append(
                f"  {value:18} controllers={meta.get('controllers_active','?'):>2}"
                f"  orphans={meta.get('orphans_at_sample','?'):<28}"
                f" errors_pre_shutdown={meta.get('errors_pre_shutdown','?')}"
            )
    lines.append("Measured detail (from runs/ee-*/meta.txt):")
    lines.extend(details)
    lines.append("")
    lines.append(f"--- {len(MENU) - disagree}/{len(MENU)} agree")

    text = "\n".join(lines) + "\n"
    if out_path:
        try:
            with open(out_path, "w", encoding="utf8") as fh:
                fh.write(text)
        except OSError as exc:
            print(f"cannot write {out_path}: {exc}", file=sys.stderr)
            sys.exit(2)
        print(f"wrote {out_path} ({len(MENU) - disagree}/{len(MENU)} agree)")
    else:
        print(text)
    sys.exit(1 if disagree else 0)


if __name__ == "__main__":
    main()
