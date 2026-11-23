#!/usr/bin/env python3
"""Check that what the documents cite is on disk.

Two classes of claim, both cheap to check and both wrong at least once in this
repository's history:

1. **relative links** — `[text](path)` and `![alt](path)`, resolved against the
   file that makes them;
2. **run citations** — every `pal-findings/runs/<tag>` mentioned in prose exists
   as a directory. `README.md` cited `cake-swap-10` for a clock of 12.4 s; there
   is no such run and there never was, and nothing caught it until a reader
   went looking.

What this does not check, on purpose:

- URLs. A 404 on someone else's server is not this repo's defect, and a CI job
  that needs the network fails for reasons that are not about the claim.
- fenced code blocks, where paths are examples rather than citations.
- files that are deliberately untracked (`pal-findings/repos/`,
  `parked/`, a capture's `master.mkv`). Those are named by rule, not checked.

Usage: python3 .github/scripts/check-docs.py [path ...]
Exit: 0 clean, 1 findings, 2 usage.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# Paths this repository says out loud it does not track. A citation of one of
# these is not a broken link: it is a pointer to something re-derivable.
UNTRACKED_PREFIXES = (
    "pal-findings/repos/",
    "parked/",
    "demo-b/cake/engine-fork/shinro-cake/",
    "demo-b/cake/target/",
    # Cake internals, absent by rule: the validation fork (pin, patch, verifier)
    # is recorded in FINDING-configuration-not-held.md, not carried here.
    "demo-b/cake/engine-fork/",
    # The payload's source: Cake internals. Its built ELF is tracked in
    # demo-b/cake/artifacts/ and identified by sha256.
    "demo-b/cake/payload/",
)

LINK = re.compile(r"!?\[[^\]]*\]\(([^)\s]+)\)")
# A citation is `pal-findings/runs/<tag>`, possibly a brace list
# (`cake-swap-{10,18}`) or a bare file (`README.txt`). The character class is
# wide on purpose: it has to capture the braces so they can be expanded, and
# the expansion is what decides whether a tag is real.
RUN_CITATION = re.compile(r"pal-findings/runs/([A-Za-z0-9._{}*,/-]+)")
FENCE = re.compile(r"^(```|~~~)")


def cited_tags(token: str) -> list[str]:
    """Expand one captured run reference into the tags it names.

    `{10,18}` becomes two tags; a placeholder (`N`, `*`, a trailing `-`) names
    nothing and is dropped; a tag never nests, so only the first path segment
    is a run directory (`cake-swap-18/record.jsonl` cites `cake-swap-18`).
    """
    token = token.rstrip("/.,").split("/", 1)[0]
    if "{" in token and token.endswith("}"):
        head, _, rest = token.partition("{")
        parts = rest[:-1].split(",")
    else:
        head, parts = token, [""]

    tags = []
    for part in parts:
        tag = f"{head}{part}".strip()
        if not tag or tag.endswith("-") or "*" in tag:
            continue
        # `placement-N` is the ledger's plan language for "the Nth run of that
        # probe", written before the run existed. It names no tag.
        if tag.rsplit("-", 1)[-1] == "N":
            continue
        tags.append(tag)
    return tags


def tracked_markdown() -> list[str]:
    out = subprocess.run(
        ["git", "-C", ROOT, "ls-files", "-z", "--", "*.md"],
        capture_output=True,
        check=True,
    ).stdout
    return [p for p in out.decode().split("\0") if p]


def tracked_paths() -> set[str]:
    """Every path git has, so a link is judged by what a clone contains.

    The filesystem is the wrong oracle here: a file this repository deliberately
    stops tracking (the module source, the engine patch) still sits on the
    author's disk, so a filesystem check passes locally and breaks for everyone
    else. This is the same class of error as the missing run citation.
    """
    out = subprocess.run(
        ["git", "-C", ROOT, "ls-files", "-z"],
        capture_output=True,
        check=True,
    ).stdout
    return {p for p in out.decode().split("\0") if p}


def in_clone(resolved: str, tracked: set[str]) -> bool:
    return resolved in tracked or any(p.startswith(resolved + "/") for p in tracked)


def prose_lines(text: str) -> list[tuple[int, str]]:
    """The lines outside fenced code blocks, with their 1-based numbers."""
    kept, inside = [], False
    for number, line in enumerate(text.splitlines(), start=1):
        if FENCE.match(line.lstrip()):
            inside = not inside
            continue
        if not inside:
            kept.append((number, line))
    return kept


def check_file(relative: str, tracked: set[str]) -> list[str]:
    path = os.path.join(ROOT, relative)
    try:
        with open(path, encoding="utf-8") as handle:
            text = handle.read()
    except OSError as error:
        # A named path that cannot be read is a finding, not a traceback: this
        # also runs against whatever a caller passes on argv.
        return [f"{relative}: cannot be read ({error.strerror})"]
    findings: list[str] = []
    base = os.path.dirname(relative)

    for number, line in prose_lines(text):
        for target in LINK.findall(line):
            if target.startswith(("http://", "https://", "mailto:", "#")):
                continue
            local = target.split("#", 1)[0]
            if not local:
                continue
            resolved = os.path.normpath(os.path.join(base, local))
            if resolved.startswith("../"):
                findings.append(
                    f"{relative}:{number}: link points outside the repository: {target}"
                )
                continue
            if any(resolved.startswith(prefix) for prefix in UNTRACKED_PREFIXES):
                continue
            if not in_clone(resolved, tracked):
                findings.append(f"{relative}:{number}: link target is not in the repository: {target}")

        for token in RUN_CITATION.findall(line):
            for tag in cited_tags(token):
                target = os.path.join("pal-findings", "runs", tag)
                if os.path.exists(os.path.join(ROOT, target)):
                    continue
                findings.append(
                    f"{relative}:{number}: cites {target}, which does not exist"
                )

    return findings


def main(argv: list[str]) -> int:
    if argv[:1] in (["-h"], ["--help"]):
        print(__doc__)
        return 0

    files = argv or tracked_markdown()
    if not files:
        print("check-docs: nothing to check", file=sys.stderr)
        return 2

    findings: list[str] = []
    tracked = tracked_paths()
    for relative in files:
        findings.extend(check_file(relative, tracked))

    # A line can trip both checks for the same path; say it once.
    findings = list(dict.fromkeys(findings))

    for finding in findings:
        print(finding)
    print(f"check-docs: {len(files)} file(s), {len(findings)} finding(s)")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
