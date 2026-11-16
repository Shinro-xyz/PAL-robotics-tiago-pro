#!/usr/bin/env bash
# check-fork.sh — prove that engine-fork/shinro-cake/ is exactly
# "upstream at the pinned commit + the patch files in this directory".
#
# Usage:
#   check-fork.sh              verify the tree against the pin + patches
#   check-fork.sh --materialise  (re)create the tree from the pin + patches first
#
# Exit 0 when the rule holds, 1 when it does not (naming every path that
# differs), 2 on usage or a missing pin.
#
# The comparison is a byte compare of two exported trees, never a git
# operation against the upstream checkout: upstream is read only through
# `git archive <pin>`, which writes nothing into it.
#
# The fork tree is not tracked in this repository (see .gitignore): its
# provenance is these two small files — the pin in FORK.md and the patch —
# and `--materialise` is the whole of how it comes into being.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FORK_TREE="$HERE/shinro-cake"
MATERIALISE=0
case "${1-}" in
    --materialise) MATERIALISE=1 ;;
    "") : ;;
    *) echo "usage: check-fork.sh [--materialise]" >&2; exit 2 ;;
esac

CAKE_ROOT="${CAKE_ROOT:-}"
if [ -z "$CAKE_ROOT" ]; then
    for candidate in \
        /mnt/E/github-projects/shinro-repos/shinro-cake \
        "$HOME/github-projects/shinro-repos/shinro-cake"
    do
        if [ -d "$candidate/.git" ]; then CAKE_ROOT="$candidate"; break; fi
    done
fi
[ -n "$CAKE_ROOT" ] && [ -d "$CAKE_ROOT/.git" ] || {
    echo "check-fork: no shinro-cake checkout (set CAKE_ROOT)" >&2
    exit 2
}

# shellcheck disable=SC2016 # $ is a regex anchor here, not a variable
PIN="$(sed -n 's/^| commit | `\([0-9a-f]\{40\}\)` |$/\1/p' "$HERE/FORK.md" | head -1)"
[ -n "$PIN" ] || { echo "check-fork: FORK.md names no pinned commit" >&2; exit 2; }
git -C "$CAKE_ROOT" cat-file -e "$PIN^{commit}" 2>/dev/null || {
    echo "check-fork: pinned commit $PIN is not in $CAKE_ROOT" >&2
    exit 2
}

[ "$MATERIALISE" -eq 1 ] && [ -d "$FORK_TREE" ] && rm -rf "$FORK_TREE"
[ -d "$FORK_TREE" ] || [ "$MATERIALISE" -eq 1 ] || {
    echo "check-fork: $FORK_TREE does not exist (run with --materialise)" >&2
    exit 2
}

WORK="$(mktemp -d)"
DIFF_OUT="$(mktemp)"
trap 'rm -rf "$WORK" "$DIFF_OUT"' EXIT

# The export is the whole of what the fork is allowed to be.
git -C "$CAKE_ROOT" archive "$PIN" | tar -x -C "$WORK" || {
    echo "check-fork: could not export $PIN" >&2
    exit 2
}

shopt -s nullglob
patches=("$HERE"/[0-9]*.patch)
shopt -u nullglob

applied=0
for patch in "${patches[@]}"; do
    if ! patch -d "$WORK" -p1 --forward --silent --input="$patch"; then
        echo "check-fork: $(basename "$patch") does not apply to $PIN" >&2
        exit 1
    fi
    applied=$((applied + 1))
done

if [ "$MATERIALISE" -eq 1 ]; then
    mkdir -p "$FORK_TREE"
    cp -a "$WORK/." "$FORK_TREE/"
    echo "check-fork: materialised $PIN + $applied patch(es) -> $(basename "$FORK_TREE")/"
    exit 0
fi

# Byte compare. Excluded: build output (`target/`, the gate's `evidence/`) and
# the two layout-assert headers the canonical gate **generates** inside
# `fixtures/` on every run — build output that happens to live under a source
# directory. The fork's own bookkeeping lives beside the tree, not in it.
# Caught live: the first full gate run wrote those two and this check named
# them, which is the checker doing its job rather than drifting silently.
if ! diff -r \
    --exclude=.git --exclude=target --exclude=evidence \
    --exclude=generated_layout_asserts.h --exclude=generated_layout_asserts.zig \
    "$WORK" "$FORK_TREE" >"$DIFF_OUT" 2>&1
then
    echo "check-fork: DRIFT — the fork tree is not $PIN + ${applied} patch(es):" >&2
    sed -n '1,120p' "$DIFF_OUT" >&2
    exit 1
fi

echo "check-fork: OK — $(basename "$FORK_TREE") == upstream $PIN + $applied patch(es)"
exit 0
