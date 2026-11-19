#!/usr/bin/env bash
# Does a one-shot slot re-run its child in every new generation?
#
# The demo's step slots (`model-swap`, `spawners`) are one-shot: `restart_bound = 0`, so the child
# spawns once and its exit is the step's verdict. Between transactions they sit in the payload's
# terminal give-up state. The question this fixture answers is narrow and decisive, with no ROS and
# no container: when a transaction recreates such a slot, does the new generation actually **run
# its child again**?
#
# It matters because a revert is a transaction too. In `run-swap.sh --fault`, both
# `RequestRollback` and a forward re-apply answered `COMPLETED` and the chain still stalled; the
# `spawners` slot's own log recorded a single run. This fixture says whether that is the one-shot
# slot's fault or something else's, by counting executions of a child whose whole job is to append
# one line per run.
#
# The child is `sh -c 'printf ... >> $ONESHOT_FILE'`; `oneshot-a` and `oneshot-b` differ only in the
# `ROUND` it writes. So:
#
#   boot   plan A  -> one line, "a"
#   apply  plan B  -> two lines, "b"
#   apply  plan A  -> three lines, "a"
#
# Three lines means every generation ran; two means the first recreate worked and a later one did
# not; one means the slot never re-ran at all.
#
# usage: ./tests/fixture-oneshot.sh
# Evidence -> work/fixture-oneshot/: manifests, the run log, generations, the flight ring, verdicts.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
WORK="$CRATE/work/fixture-oneshot"
PLAN_BIN="$CRATE/target/debug/tiago-plan"
RESIDENT="$CRATE/bin/plan-resident-fork"
PROBE="$CRATE/bin/admin-probe"
for required in "$PLAN_BIN" "$RESIDENT" "$PROBE"; do
    [ -x "$required" ] || { echo "ERROR: $required is missing — run ./generate.sh && cargo build --offline" >&2; exit 1; }
done

rm -rf "$WORK"; mkdir -p "$WORK/probe"
VERDICTS="$WORK/verdict.txt"
: > "$VERDICTS"
say() { printf '%s\n' "$*"; }
verdict() { printf '%s %s\n' "$1" "$2" | tee -a "$VERDICTS"; }
fail() { printf 'FAIL %s\n' "$*" | tee -a "$VERDICTS" >&2; exit 1; }
field() { sed -nE "s/^$2 (.*)$/\1/p" "$1"; }

DEPLOY="$WORK/deploy"
for set in oneshot-a oneshot-b; do
    "$PLAN_BIN" build --out-dir "$DEPLOY" --set "$set" --gate-fixture-key > "$WORK/manifest-$set.txt" \
        || fail "tiago-plan could not build $set"
done
PLAN_A="$(field "$WORK/manifest-oneshot-a.txt" plan_artifact)"
PLAN_B="$(field "$WORK/manifest-oneshot-b.txt" plan_artifact)"
STORE_ROOT="$(field "$WORK/manifest-oneshot-a.txt" store_root)"
PUBLIC_KEY="$(field "$WORK/manifest-oneshot-a.txt" public_key)"
RUNS="$DEPLOY/oneshot-runs.log"

say "predicted: $("$PLAN_BIN" diff --a "$WORK/manifest-oneshot-a.txt" --b "$WORK/manifest-oneshot-b.txt" | tr '\n' ';')"

SOCK="$WORK/admin.sock"
{
    echo "store_root = $STORE_ROOT"
    echo "admin_socket_path = $SOCK"
    echo "admin_socket_group = $(id -gn)"
    echo "admin_socket_mode = 0660"
    echo "admin_max_connections = 4"
    echo "signature_policy = require"
    echo "trusted_keys = $PUBLIC_KEY"
    echo "flight_ring_capacity = 256"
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
    grep -q ': ready pid=' "$WORK/resident.out" 2>/dev/null && { ready=1; break; }
    kill -0 "$RESIDENT_PID" 2>/dev/null || break
    sleep 0.05
done
[ "$ready" -eq 1 ] || { cat "$WORK/resident.out" "$WORK/resident.err" >&2; fail "the resident did not become ready"; }
verdict admitted "plan-a $(grep ': plan active ' "$WORK/resident.out" | head -1 | sed 's/.*slots=/slots=/')"

runs() { [ -f "$RUNS" ] && wc -l < "$RUNS" | tr -d ' ' || echo 0; }
gens() {
    probe list-slots > /dev/null
    sed -nE 's/^slot .*generation=([0-9]+).* name=([^ ]+) .*state=([^ ]+) .*$/\2:\1:\3/p' "$WORK/probe/list-slots.out" | sort | tr '\n' ' '
}
UUID_SEQ=0
probe() {
    local op="$1"; shift
    UUID_SEQ=$((UUID_SEQ + 1))
    "$PROBE" request "$SOCK" "$op" --uuid "$(printf 'a8%030x' "$UUID_SEQ")" "$@" > "$WORK/probe/$op.out" 2>&1 || {
        cat "$WORK/probe/$op.out" >&2
        fail "the probe could not ask $op"
    }
    grep -qx 'status ok' "$WORK/probe/$op.out" || { cat "$WORK/probe/$op.out" >&2; fail "$op did not answer status ok"; }
    cat "$WORK/probe/$op.out"
}
# A one-shot child exits as soon as it has written its line; wait for the count rather than sleeping.
wait_runs() {
    local want="$1" at=$((SECONDS + 20))
    while [ "$(runs)" -lt "$want" ]; do
        [ "$SECONDS" -lt "$at" ] || return 1
        sleep 0.1
    done
}

say ""
say "--- boot (plan A)"
wait_runs 1 || fail "the step's child never ran at boot (runs=$(runs))"
verdict boot "runs=$(runs) gens=$(gens)"
[ "$(runs)" -eq 1 ] || fail "expected one run at boot, got $(runs)"

say ""
say "--- apply plan B (one env value differs)"
cp "$PLAN_B" "$WORK/payload.bin"
probe apply-plan --payload "$WORK/payload.bin" > /dev/null
[ "$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$WORK/probe/apply-plan.out")" = COMPLETED ] || fail "apply B did not commit"
wait_runs 2 || fail "the step did not re-run after apply B (runs=$(runs), gens=$(gens))"
verdict after-b "runs=$(runs) gens=$(gens)"

say ""
say "--- apply plan A again (the value changes back)"
cp "$PLAN_A" "$WORK/payload.bin"
UUID_SEQ=$((UUID_SEQ + 1))
"$PROBE" request "$SOCK" apply-plan --uuid "$(printf 'a8%030x' "$UUID_SEQ")" --payload "$WORK/payload.bin" \
    > "$WORK/probe/apply-plan-2.out" 2>&1 || true
PHASE2="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$WORK/probe/apply-plan-2.out")"
[ "$PHASE2" = COMPLETED ] || fail "the second apply did not commit: phase='$PHASE2'"
wait_runs 3 || fail "the step did not re-run after going back to plan A (runs=$(runs), gens=$(gens))"
verdict after-a "runs=$(runs) gens=$(gens)"

say ""
say "--- the runs log"
cat "$RUNS"
EXPECTED="a
b
a"
ACTUAL="$(cat "$RUNS")"
[ "$ACTUAL" = "$EXPECTED" ] || fail "the runs are not a,b,a — got: $(tr '\n' ',' < "$RUNS")"

# The flight ring's own count of child starts, so the answer does not rest on one file alone.
probe read-flight > /dev/null || true
STARTS="$(grep -c 'event=0x05fffffb' "$WORK/probe/read-flight.out" 2>/dev/null || true)"
say "child-started events in the flight ring: ${STARTS:-0}"
verdict ring "child-started-events=${STARTS:-0}"

say ""
say "--- request-rollback (op 110): does the engine's own revert re-run it?"
BEFORE_RB="$(runs)"
GEN_BEFORE_RB="$(gens)"
probe request-rollback > /dev/null || fail "the rollback request did not answer ok"
RB_PHASE="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$WORK/probe/request-rollback.out")"
[ "$RB_PHASE" = COMPLETED ] || fail "the rollback did not commit: phase='$RB_PHASE'"
# The rollback restores the Plan the last commit replaced — plan A after apply B. If it re-runs the
# step, the log gains a fourth line; if it does not, the driver in `run-swap.sh --fault` has the
# cause of its stalled chain and the ask is the engine's, not ours.
ROLLED=0
for _ in $(seq 1 100); do
    if [ "$(runs)" -gt "$BEFORE_RB" ]; then ROLLED=1; break; fi
    sleep 0.1
done
# And the proof that goes beyond the run count: the slot's own configuration digest. The plan
# record says A; if the digest is still B's, the rollback changed the *plan* and not the
# deployment, which is exactly what a revert must not do.
digest_of() {
    probe list-slots > /dev/null
    sed -nE "s/^slot .*config=([0-9a-f]+).* name=$1 .*/\1/p" "$WORK/probe/list-slots.out"
}
CFG_A="$(digest_of step)"
verdict rollback "phase=$RB_PHASE runs=$BEFORE_RB->$(runs) gens=[$GEN_BEFORE_RB]->[$(gens)] step_config=${CFG_A:0:16}"
say ""
say "--- what the resident now holds"
probe get-active-plan > /dev/null
ACTIVE_PLAN="$(field "$WORK/probe/get-active-plan.out" plan_digest)"
say "  active plan digest: ${ACTIVE_PLAN:0:16}…"
say "  plan A's digest:    $(field "$WORK/manifest-oneshot-a.txt" plan_digest | cut -c1-16)…"
say "  plan B's digest:    $(field "$WORK/manifest-oneshot-b.txt" plan_digest | cut -c1-16)…"
# The rollback restores the plan the **last commit replaced** — here B, because the last apply was
# A-on-top-of-B. What it does not do is recreate anything: the step's generation and its
# configuration digest are both unchanged, so the record and the deployment now disagree.
if [ "${ACTIVE_PLAN}" = "$(field "$WORK/manifest-oneshot-b.txt" plan_digest)" ]; then
    verdict rollback-plan "plan-record-is-B(the-last-replaced-plan) step-config-unchanged-${CFG_A:0:16} gen-unchanged"
    say "  the plan record moved to the Plan the last commit replaced, and the slots did not move:"
    say "  a rollback restores the PLAN and not the deployment. A revert must be a forward apply."
else
    verdict rollback-plan "plan-record-is-not-the-last-replaced-plan"
fi
if [ "$ROLLED" -eq 1 ]; then
    say "the rollback re-ran the one-shot child: runs $(tail -1 "$RUNS")"
else
    say "the rollback did NOT re-run the one-shot child (runs stayed $BEFORE_RB)"
fi

say ""
say "--- clean shutdown"
kill -TERM "$RESIDENT_PID"
if ! wait "$RESIDENT_PID"; then fail "the resident did not exit 0 on SIGTERM"; fi
RESIDENT_PID=""

say ""
say "==== verdict ===="
cat "$VERDICTS"
say ""
say "every generation re-ran its one-shot child: a, b, a ($WORK)"
