#!/usr/bin/env python3
"""Rung 1: is the block telling the truth?

Executes demo-a/checks/<block>.yaml — every claim a block makes, asserted
against the artefact that carries it, including the absence claims (the hand's
packages really are in no public repository; the gripper's really are in the
image). Nothing here reads the block's own prose: a claim passes only if the
file on disk agrees.

Usage: python3 demo-a/tools/verify_blocks.py [--only <block>] [output.txt]
Exit code is 1 if any assertion fails, so it can gate a commit.
"""

from __future__ import annotations

import fnmatch
import glob
import os
import re
import sys

try:
    import yaml
except ImportError:  # Debian ships PyYAML outside the venv's sys.path
    sys.path.append("/usr/lib/python3/dist-packages")
    import yaml

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CHECKS = os.path.join(ROOT, "demo-a", "checks")


def resolve(path: str, base: dict[str, str]) -> str:
    for alias, target in base.items():
        path = path.replace("{" + alias + "}", target)
    return path if os.path.isabs(path) else os.path.join(ROOT, path)


def read(path: str) -> str | None:
    try:
        with open(path, encoding="utf8", errors="replace") as fh:
            return fh.read()
    except OSError:
        return None


def run_check(check: dict, base: dict[str, str]) -> tuple[bool, str]:
    kind = check["kind"]
    path = resolve(check["path"], base)

    if kind == "file_exists":
        return os.path.isfile(path), "exists" if os.path.isfile(path) else "missing"

    if kind == "file_absent":
        exists = os.path.isfile(path)
        return not exists, "absent" if not exists else "PRESENT"

    if kind == "count_files":
        found = glob.glob(os.path.join(path, check["glob"]))
        want = int(check["value"])
        return len(found) == want, f"{len(found)} (want {want})"

    if kind == "absent_in_tree":
        suffix = (".yaml", ".yml", ".py", ".xacro", ".xml", ".urdf", ".srdf",
                  ".txt", ".rst", ".md", ".sh", ".em", ".toml", ".launch")
        needle = check["value"]
        hits = 0
        for root, dirs, files in os.walk(path):
            dirs[:] = [d for d in dirs if d not in {".git", "meshes", "__pycache__"}]
            for name in files:
                if not name.endswith(suffix):
                    continue
                text = read(os.path.join(root, name))
                if text and needle in text:
                    hits += 1
        return hits == 0, f"{hits} file(s) name it" + ("" if not hits else "")

    if kind == "dir_absent":
        hits = []
        for root, dirs, _ in os.walk(path):
            for d in dirs:
                if fnmatch.fnmatch(d, check["glob"]):
                    hits.append(os.path.relpath(os.path.join(root, d), ROOT))
        return not hits, f"{len(hits)} found" + (f": {hits[0]}" if hits else "")

    text = read(path)
    if text is None:
        return False, f"cannot read {os.path.relpath(path, ROOT)}"

    if kind == "contains":
        ok = check["value"] in text
        return ok, "found" if ok else "NOT found"

    if kind == "absent":
        ok = check["value"] not in text
        return ok, "absent" if ok else "PRESENT"

    if kind == "count_matches":
        n = len(re.findall(check["regex"], text, re.MULTILINE))
        want = int(check["value"])
        return n == want, f"{n} (want {want})"

    return False, f"unknown kind {kind}"


def main() -> None:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    out_path = args[0] if args else None

    lines: list[str] = []
    failures = 0
    total = 0

    try:
        names = sorted(os.listdir(CHECKS))
    except OSError as exc:
        print(f"cannot list {CHECKS}: {exc}", file=sys.stderr)
        sys.exit(2)

    for name in names:
        if not name.endswith(".yaml"):
            continue
        block_id = name[: -len(".yaml")]
        if only and block_id != only:
            continue
        try:
            with open(os.path.join(CHECKS, name), encoding="utf8") as fh:
                spec = yaml.safe_load(fh)
        except OSError as exc:
            print(f"cannot read {name}: {exc}", file=sys.stderr)
            sys.exit(2)
        base = spec.get("base") or {}
        lines.append(f"===== {spec['block']}  ({len(spec['checks'])} assertions)")
        for check in spec["checks"]:
            ok, detail = run_check(check, base)
            total += 1
            if not ok:
                failures += 1
            lines.append(f"  {'PASS' if ok else 'FAIL'}  {check['claim']}")
            lines.append(f"        {detail:28} {check['kind']}: {check['path']}")
        lines.append("")

    lines.append(f"--- {total - failures}/{total} passed, {failures} failed")
    text = "\n".join(lines) + "\n"

    if out_path:
        try:
            with open(out_path, "w", encoding="utf8") as fh:
                fh.write(text)
        except OSError as exc:
            print(f"cannot write {out_path}: {exc}", file=sys.stderr)
            sys.exit(2)
        print(f"wrote {out_path} ({total - failures}/{total} passed)")
    else:
        print(text)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
