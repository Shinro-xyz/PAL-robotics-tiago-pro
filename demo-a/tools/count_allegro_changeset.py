#!/usr/bin/env python3
"""Demo A, roadmap action #8a: count PAL's Allegro change set from public git history.

Three independent measurements, all from the clones under pal-findings/repos/:

  1. commits  - the commits that added / reworked Allegro support:
                (message matches /allegro/i) union (diff touches a path matching *allegro*),
                merges excluded. Per commit: files touched, insertions, deletions.
  2. files    - the union of files those commits touched, grouped by ROS package.
  3. tree     - what carries Allegro in the checked-out branch today: files and
                occurrences of /allegro/i, grouped by ROS package.

Usage:  python3 demo-a/tools/count_allegro_changeset.py [output.txt]
"""

from __future__ import annotations

import collections
import datetime as dt
import os
import re
import subprocess
import sys

REPOS = (
    "tiago_pro_robot",
    "tiago_pro_moveit_config",
    "tiago_pro_simulation",  # carries the tiago_pro_gazebo and tiago_pro_mujoco packages
    "pal_sea_arm",
    "pal_sea_arm_moveit_config",
    "pal_sea_arm_simulation",
)
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CLONES = os.path.join(ROOT, "pal-findings", "repos")
PATTERN = re.compile(r"allegro", re.IGNORECASE)


def git(repo: str, *args: str) -> str:
    return subprocess.run(
        ("git", "-C", os.path.join(CLONES, repo), *args),
        capture_output=True,
        text=True,
        check=False,
    ).stdout


def packages(repo: str) -> list[tuple[str, str]]:
    """(package_dir, package_name) for every package.xml in the tree, longest path first."""
    out = []
    for path in git(repo, "ls-files").splitlines():
        if path.endswith("package.xml"):
            pkg_dir = os.path.dirname(path)
            name = ""
            for line in git(repo, "show", f"HEAD:{path}").splitlines():
                m = re.search(r"<name>\s*([^<\s]+)\s*</name>", line)
                if m:
                    name = m.group(1)
                    break
            out.append((pkg_dir, name))
    return sorted(out, key=lambda p: -len(p[0]))


def package_of(path: str, pkgs: list[tuple[str, str]]) -> str:
    for pkg_dir, name in pkgs:
        if pkg_dir == "" or path == pkg_dir or path.startswith(pkg_dir + "/"):
            return name or pkg_dir or "(repo root)"
    return "(repo root)"


def commits(repo: str) -> list[dict]:
    """Deduplicated feature commits with their churn."""
    by_message = set(git(repo, "log", "--all", "--no-merges", "-i", "--grep=allegro", "--format=%H").split())
    by_path = set(git(repo, "log", "--all", "--no-merges", "--format=%H", "--", "*allegro*").split())
    rows = []
    for sha in by_message | by_path:
        meta = git(repo, "show", "-s", "--format=%h\t%ad\t%s", "--date=short", sha).strip().split("\t")
        if len(meta) != 3:
            continue
        adds = dels = 0
        files: set[str] = set()
        for line in git(repo, "show", "--numstat", "--format=", sha).splitlines():
            parts = line.split("\t")
            if len(parts) != 3:
                continue
            a, d, path = parts
            files.add(path)
            adds += int(a) if a.isdigit() else 0
            dels += int(d) if d.isdigit() else 0
        rows.append(
            {
                "sha": meta[0],
                "date": meta[1],
                "subject": meta[2],
                "why": ("message" if sha in by_message else "") + ("+path" if sha in by_path else ""),
                "files": files,
                "adds": adds,
                "dels": dels,
            }
        )
    return sorted(rows, key=lambda r: (r["date"], r["sha"]))


def main() -> None:
    out_path = sys.argv[1] if len(sys.argv) > 1 else None
    lines: list[str] = []

    def emit(text: str = "") -> None:
        lines.append(text)

    emit("Allegro change set - counted from public git history")
    emit(f"generated: {dt.datetime.now(dt.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')}")
    emit("clones:    pal-findings/repos/<repo>  (pal-robotics/*, branch humble-devel)")
    emit("method:    commits = (message =~ /allegro/i) UNION (diff touches *allegro*), merges excluded;")
    emit("           churn from `git show --numstat`; files from `git show --name-only`;")
    emit("           tree from `git grep -i -c allegro` on the checked-out branch.")
    emit()

    grand = collections.Counter()
    per_package: collections.Counter[str] = collections.Counter()
    all_files: set[str] = set()

    for repo in REPOS:
        pkgs = packages(repo)
        head = git(repo, "log", "-1", "--format=%h %ad %s", "--date=short").strip()
        branch = git(repo, "rev-parse", "--abbrev-ref", "HEAD").strip()
        rows = commits(repo)
        emit(f"===== {repo}  [{branch}]  {head}")
        if not rows:
            emit("  no Allegro commits, no Allegro paths")
        else:
            emit(f"  {'sha':8}  {'date':10}  {'files':>5}  {'+':>6}  {'-':>6}  why       subject")
            for r in rows:
                emit(
                    f"  {r['sha']:8}  {r['date']:10}  {len(r['files']):5d}  {r['adds']:6d}  "
                    f"{r['dels']:6d}  {r['why']:9} {r['subject'][:60]}"
                )
            emit(
                f"  {'TOTAL':8}  {'':10}  {sum(len(r['files']) for r in rows):5d}  "
                f"{sum(r['adds'] for r in rows):6d}  {sum(r['dels'] for r in rows):6d}"
                "   (churn; a file touched by 3 commits counts 3x)"
            )
            touched = {p for r in rows for p in r["files"]}
            emit(f"  unique files touched: {len(touched)}")
            by_pkg = collections.Counter(package_of(p, pkgs) for p in touched)
            for name, n in sorted(by_pkg.items()):
                emit(f"    {n:3d}  {name}")
            for p in sorted(touched):
                all_files.add(f"{repo}:{p}")
                per_package[package_of(p, pkgs)] += 0  # ensure key exists once
            grand["commits"] += len(rows)
            grand["churn_adds"] += sum(r["adds"] for r in rows)
            grand["churn_dels"] += sum(r["dels"] for r in rows)

        # tree state
        grep = git(repo, "grep", "-i", "-c", "allegro")
        files = [ln for ln in grep.splitlines() if ":" in ln]
        occurrences = 0
        by_pkg_tree: collections.Counter[str] = collections.Counter()
        for ln in files:
            path, _, count = ln.rpartition(":")
            occurrences += int(count) if count.isdigit() else 0
            by_pkg_tree[package_of(path, pkgs)] += 1
        emit(f"  tree now: {len(files)} files mention 'allegro', {occurrences} occurrences")
        for name, n in sorted(by_pkg_tree.items()):
            emit(f"    {n:3d}  {name}")
        grand["tree_files"] += len(files)
        grand["tree_occurrences"] += occurrences
        emit()

    emit("===== totals")
    emit(f"  feature commits            {grand['commits']}")
    emit(f"  unique files touched       {len(all_files)}")
    emit(f"  churn                      +{grand['churn_adds']} / -{grand['churn_dels']}")
    emit(f"  tree files / occurrences   {grand['tree_files']} / {grand['tree_occurrences']}")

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
