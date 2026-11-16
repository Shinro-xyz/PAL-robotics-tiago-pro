#!/usr/bin/env bash
# run-gate.sh — run a shinro-cake tree's canonical gate (tests/run-all.sh) with a
# clean descriptor table.
#
# Why this exists: the `unit` lane's `cake-admission --test evidence` asserts that
# this process holds **zero** memfd-backed descriptors (`cake_loader::census::
# memfd_descriptors`, `/proc/self/fd`), which is the measurement behind "this crate
# cannot map or seal anything". A command launched from a harness that keeps a
# memfd inherited in fds > 2 (this box: `fd 83 -> /memfd:lp_dma_buf (deleted)`,
# from the parent agent process) fails that assertion with `left: 1, right: 0`,
# and takes `admission`, `loader`, `public`, `race`, `signature`,
# `signature-policy`, `supervisor` and `unit` down with it — on an unmodified tree.
#
# So the gate is run with every descriptor above 2 closed in the child before
# exec. Nothing else about the environment is changed.
#
# usage: run-gate.sh <tree> <log>
#   exit status is the gate's own.
set -uo pipefail

[ $# -eq 2 ] || { echo "usage: run-gate.sh <tree> <log>" >&2; exit 2; }
TREE="$1"
LOG="$2"
[ -f "$TREE/tests/run-all.sh" ] || {
    echo "run-gate.sh: $TREE has no tests/run-all.sh" >&2
    exit 2
}

exec python3 - "$TREE" "$LOG" <<'PY'
import os
import subprocess
import sys

tree, log = sys.argv[1], sys.argv[2]


def clean_descriptors() -> None:
    """Close every descriptor above 2 in the child, before exec."""
    os.closerange(3, 4096)


env = dict(os.environ)
env["CARGO_NET_OFFLINE"] = "true"
with open(log, "wb") as sink:
    result = subprocess.run(
        ["bash", "tests/run-all.sh"],
        cwd=tree,
        preexec_fn=clean_descriptors,
        stdout=sink,
        stderr=subprocess.STDOUT,
        env=env,
    )
sys.exit(result.returncode)
PY
