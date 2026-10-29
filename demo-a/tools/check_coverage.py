#!/usr/bin/env python3
"""Demo A: does one block cover every declaration file PAL maintains?

For each end-effector block, walk the declaration files measured by
`compare_end_effectors.py` (same rules: content match, generated families and
CHANGELOGs excluded), map every file to the block field that should carry its
fact, and check that the field actually exists in the block. Anything that maps
to nothing, or to a field the block does not have, is printed as a gap.

This is the mechanical form of Demo A's done-when: "one block per end effector
covers every entry, and any gap is listed".

Usage: python3 demo-a/tools/check_coverage.py [output.txt]
"""

from __future__ import annotations

import datetime as dt
import os
import re
import subprocess
import sys

try:
    import yaml
except ImportError:  # Debian ships PyYAML outside the venv's sys.path
    sys.path.append("/usr/lib/python3/dist-packages")
    import yaml

REPOS = (
    "tiago_pro_robot",
    "tiago_pro_moveit_config",
    "tiago_pro_simulation",
    "pal_sea_arm",
    "pal_sea_arm_moveit_config",
)
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CLONES = os.path.join(ROOT, "pal-findings", "repos")
BLOCKS = os.path.join(ROOT, "demo-a", "blocks")

# end-effector value -> content token family (see compare_end_effectors.py)
VALUES = {
    "pal-pro-gripper": ("pal-pro-gripper", "pal_pro_gripper"),
    "allegro-hand": ("allegro",),
    "no-end-effector": ("no-end-effector", "no-ee"),
    "custom": ("custom",),
    "hey5": ("hey5",),   # no PAL file names it: 0 files to map, 0 gaps
}

# ordered: first match wins. Each entry is (regex on the repo-relative path, block path)
RULES: tuple[tuple[str, str], ...] = (
    (r"config/motions/.*\.yaml$", "capabilities.motions"),
    (r"params/joy_teleop/end_effectors/", "params.joy_teleop"),
    (r"launch_utils\.py$", "description.urdf"),
    (r"\.setup_assistant$", "generation"),
    (r"config/controllers/controllers\.yaml\.em$", "generation.controllers"),
    (r"config/motion_planner/motion_planner\.yaml\.em$", "generation.planner"),
    (r"config/srdf/end_effectors/", "srdf.end_effector"),
    (r"config/srdf/disable_collisions/", "generation.collisions"),
    (r"config/srdf/scripts/", "generation.collisions"),
    (r"launch/.*move_group.*\.launch\.py$", "runtime.modules"),
    (r"launch/.*joystick_teleop.*\.launch\.py$", "params.joy_teleop"),
    (r"launch/.*play_motion2.*\.launch\.py$", "capabilities.motions"),
    (r"config/.*configuration\.yaml$", "id"),
    (r"robots/.*\.urdf\.xacro$", "description.urdf"),
    (r"ros2_control/.*\.xacro$", "hardware"),
    (r"urdf/end_effector/.*\.xacro$", "description.urdf"),
    (r"urdf/gripper.*\.xacro$", "description.urdf"),
    (r"package\.xml$", "admission.requires"),
    (r"test/test_xacro\.py$", "admission.tests"),
    (r"launch/.*gazebo.*\.launch\.py$", "admission.simulation"),
    (r"launch/gripper_grasper\.launch\.py$", "capabilities.grasp_service"),
    (r"launch/.*default_controllers.*\.launch\.py$", "controllers"),
    (r"scripts/regen_em_file\.py$", "generation.enumerations"),
    (r"CMakeLists\.txt$", "generation.enumerations"),
    (r"config/srdf/.*\.srdf\.xacro$", "srdf.root"),
)


def git(repo: str, *args: str) -> str:
    return subprocess.run(
        ("git", "-C", os.path.join(CLONES, repo), *args),
        capture_output=True,
        text=True,
        check=False,
    ).stdout


def declaration_files(repo: str, tokens: tuple[str, ...]) -> set[str]:
    found: set[str] = set()
    for token in tokens:
        for line in git(repo, "grep", "-i", "-c", token).splitlines():
            path, _, count = line.rpartition(":")
            if not count.isdigit():
                continue
            if "disable_collisions/" in path or "motion_planner/" in path:
                continue
            if "CHANGELOG" in path or "LICENSE" in path:
                continue
            found.add(path)
    return found


def field_state(block: dict, dotted: str) -> str:
    """'present' | 'null' (the block answers "nothing") | 'missing'."""
    node: object = block
    for part in dotted.split("."):
        if not isinstance(node, dict) or part not in node:
            return "missing"
        node = node[part]
    return "null" if node is None else "present"


def main() -> None:
    out_path = sys.argv[1] if len(sys.argv) > 1 else None
    lines: list[str] = []

    def emit(text: str = "") -> None:
        lines.append(text)

    emit("Demo A coverage check - does one block carry every declaration file?")
    emit(f"generated: {dt.datetime.now(dt.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')}")
    emit("rule: every declaration file PAL maintains must map to a block field that exists;")
    emit("      files that map to nothing, or to a field the block lacks, are gaps.")
    emit()

    for value, tokens in VALUES.items():
        path = os.path.join(BLOCKS, f"{value}.yaml")
        try:
            with open(path, encoding="utf8") as fh:
                block = yaml.safe_load(fh)
        except OSError as exc:
            emit(f"===== {value}: cannot read {path}: {exc}")
            continue
        emit(f"===== {value}  (block: {os.path.relpath(path, ROOT)})")
        covered = gaps = nulls = 0
        for repo in REPOS:
            files = declaration_files(repo, tokens)
            if not files:
                continue
            emit(f"  {repo}")
            for f in sorted(files):
                field = ""
                for pattern, candidate in RULES:
                    if re.search(pattern, f):
                        field = candidate
                        break
                state = field_state(block, field) if field else "missing"
                if state == "missing":
                    kind = "unmapped" if not field else field
                    emit(f"    GAP  {kind:20} {f}")
                    gaps += 1
                elif state == "null":
                    emit(f"    null {field:20} {f}")
                    covered += 1
                    nulls += 1
                else:
                    emit(f"    ok   {field:20} {f}")
                    covered += 1
        emit(f"  -- answered {covered} ({nulls} of them \"nothing\"), gaps {gaps}")
        emit()

    text = "\n".join(lines) + "\n"
    if out_path:
        try:
            with open(out_path, "w", encoding="utf8") as fh:
                fh.write(text)
        except OSError as exc:
            print(f"cannot write {out_path}: {exc}", file=sys.stderr)
            sys.exit(1)
        print(f"wrote {out_path} ({len(lines)} lines)")
    else:
        print(text)


if __name__ == "__main__":
    main()
