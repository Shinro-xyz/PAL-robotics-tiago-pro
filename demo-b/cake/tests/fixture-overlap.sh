#!/usr/bin/env bash
# O.1 — what the transaction does to one slot's children, measured instead of argued.
#
# The question going in was "how long does one slot hold two live generations?",
# from reading the creates loop alone. The answer, measured here, is **never**:
# the transaction quiesces every affected slot before it creates any incoming
# generation, and a supervisor module's `prepare_quiesce` returns only after its
# thread has terminated and reaped the child. So the swap is stop-then-start at
# the child level, and the module *instance* is the only thing held twice.
# `tests/overlap-report.py` carries the code citations; this script produces the
# numbers it reads.
#
# Why the measurement still matters, and to what:
#
#   * `stop-before-start` positive per recreated slot is the property that makes a
#     live PAL swap safe to attempt at all: no two `robot_state_publisher`s on
#     `/robot_description`, no two TF broadcasters, no two `move_group`s.
#   * Everything the retiring generation was serving is gone when the incoming
#     generation starts, so a consumer that needs the new one must WAIT for it —
#     which is a readiness predicate, not an ordering the engine provides.
#   * All incoming children fork in one loop at one phase, so the six PAL slots
#     start as a wave; its width is what those predicates have to tolerate.
#   * The fork order follows the Plan's slot order, so a Plan can be authored to
#     put a provider's slot ahead of its consumer's — necessary, not sufficient
#     (nothing waits), and free to say.
#
# usage: ./tests/fixture-overlap.sh [--resident fork|upstream]
#
# The default is the fork resident, and not for convenience: a configuration
# change does not commit on the upstream resident at all
# (../FINDING-configuration-not-held.md), so nothing would be stopped or started
# there and there would be nothing to measure.
#
# Evidence -> work/fixture-overlap/: manifests, stamps, resident log, verdict.txt.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"

RESIDENT_LABEL="fork"
while [ $# -gt 0 ]; do
    case "$1" in
        --resident)
            RESIDENT_LABEL="${2-}"
            shift 2
            ;;
        -h | --help)
            echo "usage: ./tests/fixture-overlap.sh [--resident fork|upstream]"
            exit 0
            ;;
        *)
            echo "usage: ./tests/fixture-overlap.sh [--resident fork|upstream]" >&2
            exit 1
            ;;
    esac
done
case "$RESIDENT_LABEL" in
    upstream) RESIDENT="$CRATE/bin/plan-resident" ;;
    fork) RESIDENT="$CRATE/bin/plan-resident-fork" ;;
    *)
        echo "usage: ./tests/fixture-overlap.sh [--resident fork|upstream]" >&2
        exit 1
        ;;
esac
WORK="$CRATE/work/fixture-overlap"
PLAN_BIN="$CRATE/target/debug/tiago-plan"
PROBE="$CRATE/bin/admin-probe"
for required in "$PLAN_BIN" "$RESIDENT" "$PROBE" "$HERE/stamp-child.sh"; do
    if [ ! -x "$required" ]; then
        echo "ERROR: $required is missing — run ./generate.sh, then cargo build --offline" >&2
        exit 1
    fi
done

rm -rf "$WORK"; mkdir -p "$WORK/probe"
VERDICTS="$WORK/verdict.txt"
: > "$VERDICTS"
STAMP="$WORK/child-stamps.txt"
: > "$STAMP"

say() { printf '%s\n' "$*"; }
verdict() { printf '%s %s\n' "$1" "$2" | tee -a "$VERDICTS"; }
fail() { printf 'FAIL %s\n' "$*" | tee -a "$VERDICTS" >&2; exit 1; }
field() { sed -nE "s/^$2 (.*)\$/\1/p" "$1"; }

DEPLOY="$WORK/deployment"
say "building order-a and order-b into $DEPLOY"
for set in order-a order-b; do
    "$PLAN_BIN" build --out-dir "$DEPLOY" --set "$set" --gate-fixture-key \
        --child-script "$HERE/stamp-child.sh" --child-env "STAMP_FILE=$STAMP" \
        > "$WORK/manifest-$set.txt" || fail "tiago-plan could not build $set"
done
PLAN_A="$(field "$WORK/manifest-order-a.txt" plan_artifact)"
PLAN_B="$(field "$WORK/manifest-order-b.txt" plan_artifact)"
STORE_ROOT="$(field "$WORK/manifest-order-a.txt" store_root)"
PUBLIC_KEY="$(field "$WORK/manifest-order-a.txt" public_key)"

"$PLAN_BIN" diff --a "$WORK/manifest-order-a.txt" --b "$WORK/manifest-order-b.txt" \
    > "$WORK/predicted.txt"
say "predicted: $(tr '\n' ';' < "$WORK/predicted.txt")"
CHANGED="$(awk '$1 == "changed" {for (i = 2; i <= NF; i++) printf "%s ", $i}' "$WORK/predicted.txt")"
UNCHANGED="$(awk '$1 == "unchanged" {for (i = 2; i <= NF; i++) printf "%s ", $i}' "$WORK/predicted.txt")"
[ "$(echo "$CHANGED" | wc -w)" -ge 2 ] \
    || fail "this fixture needs at least two recreated slots to read an order; got '$CHANGED'"
# The pair's whole point: plan order and alphabetical order disagree, so the
# measured order names the engine's rule instead of agreeing with both.
[ "$CHANGED" != "$(echo "$CHANGED" | tr ' ' '\n' | sort | tr '\n' ' ')" ] \
    || fail "the changed slots are in alphabetical order, so this pair cannot distinguish \
the Plan's order from an alphabetical one: '$CHANGED'"

# The tag each generation carries. `order-a` tags a slot with its own name and
# `order-b` appends `-b` to the two it recreates (tiago-plan's `order-*` sets), so
# the retiring and the incoming child of one slot are distinct processes in the
# table and in the stamps.
TAG_SPEC=""
for slot in $CHANGED; do
    TAG_SPEC="$TAG_SPEC --tag $slot=$slot:$slot-b"
done

GROUP="$(id -gn)"
SOCK="$WORK/admin.sock"
{
    echo "store_root = $STORE_ROOT"
    echo "admin_socket_path = $SOCK"
    echo "admin_socket_group = $GROUP"
    echo "admin_socket_mode = 0660"
    echo "admin_max_connections = 4"
    echo "signature_policy = require"
    echo "trusted_keys = $PUBLIC_KEY"
    echo "flight_ring_capacity = 64"
    echo "target_profile = lekiwi-mvp"
    echo "plan_artifact = $PLAN_A"
} > "$WORK/resident.conf"

RESIDENT_PID=""
cleanup() {
    if [ -n "$RESIDENT_PID" ] && kill -0 "$RESIDENT_PID" 2>/dev/null; then
        kill -TERM "$RESIDENT_PID" 2>/dev/null || true
        wait "$RESIDENT_PID" 2>/dev/null || true
    fi
}
trap cleanup EXIT

"$RESIDENT" --config "$WORK/resident.conf" > "$WORK/resident.out" 2> "$WORK/resident.err" &
RESIDENT_PID=$!
ready=0
for _ in $(seq 1 400); do
    if grep -q ': ready pid=' "$WORK/resident.out" 2>/dev/null; then ready=1; break; fi
    kill -0 "$RESIDENT_PID" 2>/dev/null || break
    sleep 0.05
done
[ "$ready" -eq 1 ] || { cat "$WORK/resident.out" "$WORK/resident.err" >&2; fail "the resident did not become ready"; }
grep -q ': plan active ' "$WORK/resident.out" || fail "the resident printed no plan-active record"
say "resident: $(grep ': plan active ' "$WORK/resident.out" | head -1)"

# Every slot of Plan A must have stamped its fork before the transaction starts,
# or a missing stamp later would be indistinguishable from a child that never ran.
deadline=$((SECONDS + 10))
while [ "$(grep -c '^fork ' "$STAMP" || true)" -lt 4 ]; do
    [ "$SECONDS" -lt "$deadline" ] || fail "only $(grep -c '^fork ' "$STAMP" || true) of 4 children started"
    sleep 0.05
done
verdict start "4-children-stamped-before-the-swap"

UUID_SEQ=0
probe() {
    local op="$1"; shift
    UUID_SEQ=$((UUID_SEQ + 1))
    local uuid
    uuid="$(printf 'b7%030x' "$UUID_SEQ")"
    "$PROBE" request "$SOCK" "$op" --uuid "$uuid" "$@" > "$WORK/probe/$op.out" 2>&1 || {
        cat "$WORK/probe/$op.out" >&2
        fail "the probe could not ask $op"
    }
    grep -qx 'status ok' "$WORK/probe/$op.out" || {
        cat "$WORK/probe/$op.out" >&2
        fail "$op did not answer status ok"
    }
    cat "$WORK/probe/$op.out"
}

cp "$PLAN_B" "$WORK/payload.bin"
say ""
say "--- apply-plan order-b"
BEFORE_FORKS="$(grep -c '^fork ' "$STAMP" || true)"
# The swap's own clock, from before the request to after the answer. It is a
# separate number from the per-slot stamps on purpose: a stall inside the
# transaction and a slow child both widen the gap between two stamps, and only
# this one says whether the resident was the thing that took the time.
APPLY_T0="$(date +%s%N)"
probe apply-plan --payload "$WORK/payload.bin" > /dev/null
APPLY_T1="$(date +%s%N)"
APPLY_MS=$(((APPLY_T1 - APPLY_T0) / 1000000))
PHASE="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$WORK/probe/apply-plan.out")"
if [ "$PHASE" != "COMPLETED" ]; then
    say ""
    say "apply-plan answered transaction_phase $PHASE, not COMPLETED: no window existed to"
    say "measure, because the transaction did not recreate anything. On the upstream"
    say "resident that is the configuration bound (../FINDING-configuration-not-held.md),"
    say "not a regression — and it is why this fixture defaults to the fork resident."
    verdict blocked "apply-plan-$PHASE-$RESIDENT_LABEL"
    exit 3
fi
verdict applied "apply-plan-COMPLETED-$RESIDENT_LABEL"
verdict apply-clock "apply_ms=$APPLY_MS"
say "apply-plan took ${APPLY_MS} ms from request to answer"

# The stamps are written by the children themselves; wait for the retiring ones to
# be gone before reading, or the exit line could still be in flight.
deadline=$((SECONDS + 20))
while [ "$(grep -c '^exit ' "$STAMP" || true)" -lt "$(echo "$CHANGED" | wc -w)" ]; do
    [ "$SECONDS" -lt "$deadline" ] || break
    sleep 0.05
done
say ""
say "--- stamps ($(grep -c '^fork ' "$STAMP" || true) forks, $(grep -c '^exit ' "$STAMP" || true) exits, $(($(grep -c '^fork ' "$STAMP" || true) - BEFORE_FORKS)) new)"
cat "$STAMP"

say ""
say "--- the stamps"
if ! python3 "$HERE/overlap-report.py" --stamps "$STAMP" \
    --plan-order "zeta mid alpha control" $TAG_SPEC --unchanged "$UNCHANGED" \
    | tee "$WORK/overlap.txt"; then
    fail "the stop-before-start report did not hold (see $WORK/overlap.txt)"
fi
verdict stop-before-start "measured-$RESIDENT_LABEL"

say ""
say "--- clean shutdown"
kill -TERM "$RESIDENT_PID"
if ! wait "$RESIDENT_PID"; then fail "the resident did not exit 0 on SIGTERM"; fi
RESIDENT_PID=""
verdict shutdown "exit-0"

say ""
say "==== verdict ===="
cat "$VERDICTS"
say ""
say "window measured ($RESIDENT_LABEL resident)"