#!/usr/bin/env python3
"""Demo A: the same measurement applied to each end-effector value.

For every value PAL offers in its launch menu, count what it costs in the six
public repositories, split by where the cost sits:

  declarations  - content files outside the generated sets and not a CHANGELOG
  generated     - content files under disable_collisions/ or motion_planner/
  notes         - CHANGELOG files
  named files   - files whose *path* names the value (per-combination artefacts)

Usage: python3 demo-a/tools/compare_end_effectors.py [output.txt]
"""

from __future__ import annotations

import datetime as dt
import os
import subprocess
import sys

REPOS = (
    "tiago_pro_robot",
    "tiago_pro_moveit_config",
    "tiago_pro_simulation",
    "pal_sea_arm",
    "pal_sea_arm_moveit_config",
    "pal_sea_arm_simulation",
)
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CLONES = os.path.join(ROOT, "pal-findings", "repos")

# One token family per value: the launch string plus every spelling that names
# this end effector's own artefacts (so `allegro` also catches
# allegro_hand_system / allegro_ros2_control, and the gripper catches the
# package and macro names). Counting one family per value is what keeps the
# columns comparable; a narrower token would silently undercount the one whose
# artefacts are not named after its launch value.
VALUES = {
    "pal-pro-gripper": ("pal-pro-gripper", "pal_pro_gripper"),
    "allegro-hand": ("allegro",),
    "no-end-effector": ("no-end-effector", "no-ee"),
    "custom": ("custom",),
}
GENERATED = ("config/srdf/disable_collisions/", "config/motion_planner/")


def git(repo: str, *args: str) -> str:
    return subprocess.run(
        ("git", "-C", os.path.join(CLONES, repo), *args),
        capture_output=True,
        text=True,
        check=False,
    ).stdout


def main() -> None:
    out_path = sys.argv[1] if len(sys.argv) > 1 else None
    out: list[str] = []

    def emit(s: str = "") -> None:
        out.append(s)

    emit("End-effector cost matrix - six public repositories, humble-devel, full history")
    emit(f"generated: {dt.datetime.now(dt.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')}")
    emit("method:    per value and token family, files whose CONTENT matches: `git grep -i -c <token>`;")
    emit("           decl = those files outside the generated sets and not a CHANGELOG;")
    emit("           generated = content files under config/srdf/disable_collisions/ or config/motion_planner/;")
    emit("           named = files whose PATH matches the family, and how many of those are generated.")
    emit()

    def cls(path: str) -> str:
        if any(g in path for g in GENERATED):
            return "gen"
        if "CHANGELOG" in path:
            return "notes"
        return "decl"

    for value, tokens in VALUES.items():
        emit(f"===== {value}   (content tokens: {', '.join(tokens)})")
        total = {"decl": 0, "gen": 0, "notes": 0, "named": 0, "namedgen": 0, "declocc": 0}
        for repo in REPOS:
            buckets: dict[str, set[str]] = {"decl": set(), "gen": set(), "notes": set()}
            occ_decl = 0
            names: list[str] = []
            for token in tokens:
                for line in git(repo, "grep", "-i", "-c", token).splitlines():
                    path, _, count = line.rpartition(":")
                    if count.isdigit():
                        kind = cls(path)
                        buckets[kind].add(path)
                        if kind == "decl":
                            occ_decl += int(count)
                names += [p for p in git(repo, "ls-files").splitlines() if token.lower() in p.lower()]
            named = set(names)
            gen_named = {p for p in named if any(g in p for g in GENERATED)}
            if any(buckets.values()) or named:
                emit(
                    f"  {repo:26} decl {len(buckets['decl']):3d} / {occ_decl:4d} occ   "
                    f"generated {len(buckets['gen']):3d}   notes {len(buckets['notes']):2d}   "
                    f"named {len(named):3d} (gen {len(gen_named):3d})"
                )
            total["decl"] += len(buckets["decl"])
            total["declocc"] += occ_decl
            total["gen"] += len(buckets["gen"])
            total["notes"] += len(buckets["notes"])
            total["named"] += len(named)
            total["namedgen"] += len(gen_named)
        emit(
            f"  {'TOTAL':26} decl {total['decl']:3d} / {total['declocc']:4d} occ   "
            f"generated {total['gen']:3d}   notes {total['notes']:2d}   "
            f"named {total['named']:3d} (gen {total['namedgen']:3d})"
        )
        emit()

    text = "\n".join(out) + "\n"
    if out_path:
        try:
            with open(out_path, "w", encoding="utf8") as fh:
                fh.write(text)
        except OSError as exc:
            print(f"cannot write {out_path}: {exc}", file=sys.stderr)
            sys.exit(1)
        print(f"wrote {out_path} ({len(out)} lines)")
    else:
        print(text)


if __name__ == "__main__":
    main()
