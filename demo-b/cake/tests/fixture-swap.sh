#!/usr/bin/env bash
# N.0 — the swap's whole shape, on this machine, without ROS.
#
# What it proves, in order:
#
#   1. Three Plans over the same three slots, built by us, are admitted by the
#      copied resident under `signature_policy = require`.
#   2. Applying a second Plan is ONE transaction over a SET: the engine computes
#      the affected closure itself and leaves the slots whose configuration did
#      not change alone — same generation, same child PID.
#   3. What our builder predicted (`tiago-plan diff`) is what the engine did. A
#      disagreement is a finding, not a rounding error.
#   4. Applying a third Plan that changes a slot the first swap left alone does
#      recreate it — so "unchanged" is a real distinction, not an artefact of
#      never having changed anything.
#   5. The control slot `witness`, identical in all three Plans, never moves.
#
# Nothing here touches a ROS process, a container or the network. What it does
# NOT prove: that a real ROS node can be the child (N.2), what a stop costs
# (N.3), or that the health predicate means anything (N.4).
#
# usage: ./tests/fixture-swap.sh
#
# Evidence -> work/fixture-swap/: manifests, predictions, resident config and
# logs, probe outputs, and verdict.txt (one line per checked property).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
WORK="$CRATE/work/fixture-swap"

PLAN_BIN="$CRATE/target/debug/tiago-plan"
RESIDENT="$CRATE/bin/plan-resident"
PROBE="$CRATE/bin/admin-probe"
for required in "$PLAN_BIN" "$RESIDENT" "$PROBE"; do
    if [ ! -x "$required" ]; then
        echo "ERROR: $required is missing — run ./generate.sh, then cargo build --offline" >&2
        exit 1
    fi
done

rm -rf "$WORK"; mkdir -p "$WORK/probe"
VERDICTS="$WORK/verdict.txt"
: > "$VERDICTS"

say() { printf '%s\n' "$*"; }
verdict() { printf '%s %s\n' "$1" "$2" | tee -a "$VERDICTS"; }
fail() { printf 'FAIL %s\n' "$*" | tee -a "$VERDICTS" >&2; exit 1; }

SOCK="$WORK/admin.sock"
RESIDENT_PID=""
cleanup() {
    if [ -n "$RESIDENT_PID" ] && kill -0 "$RESIDENT_PID" 2>/dev/null; then
        kill -TERM "$RESIDENT_PID" 2>/dev/null || true
        wait "$RESIDENT_PID" 2>/dev/null || true
    fi
}
trap cleanup EXIT

field() { sed -nE "s/^$2 (.*)\$/\1/p" "$1"; }

# --- 1. three Plans, one store ---------------------------------------------
say "building stub-a, stub-b, stub-c into $WORK/stub"
for set in stub-a stub-b stub-c; do
    "$PLAN_BIN" build --out-dir "$WORK/stub" --set "$set" --gate-fixture-key \
        > "$WORK/manifest-$set.txt" || fail "tiago-plan could not build $set"
done

STORE_ROOT="$(field "$WORK/manifest-stub-a.txt" store_root)"
PUBLIC_KEY="$(field "$WORK/manifest-stub-a.txt" public_key)"
PLAN_A="$(field "$WORK/manifest-stub-a.txt" plan_artifact)"
PLAN_B="$(field "$WORK/manifest-stub-b.txt" plan_artifact)"
PLAN_C="$(field "$WORK/manifest-stub-c.txt" plan_artifact)"
# Each slot has its own capsule (one capsule cannot back two slots — the payload
# refuses a second live instance), and the same slot has the same capsule in every
# Plan. Both halves of that are checked, because the second is what makes a swap a
# configuration change and never a code change.
for slot in keeper end-effector witness; do
    a="$(field "$WORK/manifest-stub-a.txt" "slot.$slot.capsule_digest")"
    [ -n "$a" ] || fail "no capsule digest for slot $slot in stub-a"
    for set in stub-b stub-c; do
        [ "$(field "$WORK/manifest-$set.txt" "slot.$slot.capsule_digest")" = "$a" ] \
            || fail "slot $slot names a different capsule in $set"
    done
    for other in keeper end-effector witness; do
        [ "$other" = "$slot" ] && continue
        [ "$(field "$WORK/manifest-stub-a.txt" "slot.$other.capsule_digest")" != "$a" ] \
            || fail "slots $slot and $other share one capsule"
    done
    verdict "capsule.$slot" "own-and-stable ${a:0:16}…"
done

# --- 2. what WE predict the closure will touch ------------------------------
"$PLAN_BIN" diff --a "$WORK/manifest-stub-a.txt" --b "$WORK/manifest-stub-b.txt" \
    > "$WORK/predicted-a-b.txt"
"$PLAN_BIN" diff --a "$WORK/manifest-stub-b.txt" --b "$WORK/manifest-stub-c.txt" \
    > "$WORK/predicted-b-c.txt"
say "predicted a->b: $(tr '\n' ';' < "$WORK/predicted-a-b.txt")"
say "predicted b->c: $(tr '\n' ';' < "$WORK/predicted-b-c.txt")"

# --- 3. the resident, under require ----------------------------------------
GROUP="$(id -gn)"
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

"$RESIDENT" --config "$WORK/resident.conf" > "$WORK/resident.out" 2> "$WORK/resident.err" &
RESIDENT_PID=$!
ready=0
for _ in $(seq 1 400); do
    if grep -q ': ready pid=' "$WORK/resident.out" 2>/dev/null; then ready=1; break; fi
    kill -0 "$RESIDENT_PID" 2>/dev/null || break
    sleep 0.05
done
if [ "$ready" -ne 1 ]; then
    cat "$WORK/resident.out" "$WORK/resident.err" >&2
    fail "the resident did not become ready"
fi
grep -q ': plan active ' "$WORK/resident.out" || fail "the resident printed no plan-active record"
say "resident: $(grep ': plan active ' "$WORK/resident.out" | head -1)"
verdict admitted "plan-a-under-require-with-trusted-key"

# One request per operation, each under its own operation UUID so the
# idempotency ledger never reads one as a replay of another.
UUID_SEQ=0
probe() {
    local op="$1"; shift
    UUID_SEQ=$((UUID_SEQ + 1))
    local uuid
    uuid="$(printf 'a7%030x' "$UUID_SEQ")"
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
# ApplyPlan takes the candidate artifact as its payload verbatim
# (`cake-admin/src/mutation.rs:436`). PreviewUpdate takes a one-byte mode first
# — 1 names "the rest of this payload is a candidate Plan" (`PreviewMode::Candidate`)
# — and a bare artifact read as a payload is refused `UnknownPayloadMode` (code 3),
# measured on 16 Nov.
payload_of() { cp "$1" "$WORK/payload.bin"; echo "$WORK/payload.bin"; }
preview_payload_of() {
    printf '\001' > "$WORK/payload.bin"
    cat "$1" >> "$WORK/payload.bin"
    echo "$WORK/payload.bin"
}

# One line per slot: name, generation — read off the admin surface's own listing,
# whose row is `slot capsule=… config=… generation=N instance=N name=… state=…
# uuid=…` (keys sorted inside the line, so a field is read by name).
gens() {
    probe list-slots > /dev/null
    sed -nE 's/^slot .*generation=([0-9]+).* name=([^ ]+) .*$/\2 \1/p' "$WORK/probe/list-slots.out"
}
# The live child of one slot, found by the tag its configuration gives it: every
# stub child carries its slot's name as its last argument.
child_of() { pgrep -f "stub-child.sh [0-9]+ [0-9]+ [0-9]+ $1\$" 2>/dev/null | head -1 || true; }
snapshot() {
    local gens_file="$1" children_file="$2"
    gens > "$gens_file"
    : > "$children_file"
    for slot in keeper end-effector witness; do
        echo "child $slot $(child_of "$slot")" >> "$children_file"
    done
    cat "$gens_file" "$children_file"
}

say ""
say "--- state before the swap"
snapshot "$WORK/gens-a.txt" "$WORK/children-a.txt"

# --- 4. preview: the engine's own answer, before anything moves ------------
say ""
say "--- preview-update with plan B (nothing may move)"
probe preview-update --payload "$(preview_payload_of "$PLAN_B")"

# --- 5. apply plan B: one transaction over the set -------------------------
say ""
say "--- apply-plan B"
probe apply-plan --payload "$(payload_of "$PLAN_B")"

say ""
say "--- state after the swap"
snapshot "$WORK/gens-b.txt" "$WORK/children-b.txt"

gen_of() { awk -v s="$2" '$1 == s {print $2}' "$1" | head -1; }
child_in() { awk -v s="$2" '$2 == s {print $3}' "$1" | head -1; }

# The changed slots moved; the unchanged ones did not — asserted per slot from
# the prediction, so this script and the builder cannot drift apart. A slot the
# prediction omits entirely is a builder bug and fails here.
check_move() {
    local before_gens="$1" after_gens="$2" before_children="$3" after_children="$4"
    local slot="$5" expect="$6"
    local gen_before gen_after child_before child_after
    gen_before="$(gen_of "$before_gens" "$slot")"
    gen_after="$(gen_of "$after_gens" "$slot")"
    child_before="$(child_in "$before_children" "$slot")"
    child_after="$(child_in "$after_children" "$slot")"
    [ -n "$gen_before" ] && [ -n "$gen_after" ] || fail "slot $slot is missing from a listing"
    case "$expect" in
        moved)
            [ "$gen_after" -gt "$gen_before" ] \
                || fail "slot $slot should have advanced generation ($gen_before -> $gen_after)"
            [ -n "$child_after" ] || fail "slot $slot has no child after the swap"
            [ "$child_before" != "$child_after" ] \
                || fail "slot $slot kept its child PID, so it was never recreated"
            verdict "slot.$slot" "moved gen $gen_before->$gen_after pid $child_before->$child_after"
            ;;
        kept)
            [ "$gen_after" = "$gen_before" ] \
                || fail "slot $slot should have kept generation $gen_before, is $gen_after"
            [ -n "$child_after" ] || fail "slot $slot lost its child"
            [ "$child_before" = "$child_after" ] \
                || fail "slot $slot child moved $child_before -> $child_after: it was touched"
            verdict "slot.$slot" "kept gen $gen_after pid $child_after"
            ;;
        *) fail "unknown expectation '$expect' for slot $slot" ;;
    esac
}

check_pair() {
    local predicted="$1" before_gens="$2" after_gens="$3" before_children="$4" after_children="$5"
    local label="$6" slot
    while read -r slot; do
        check_move "$before_gens" "$after_gens" "$before_children" "$after_children" "$slot" moved
    done < <(awk '$1 == "changed" {print $2}' "$predicted")
    while read -r slot; do
        check_move "$before_gens" "$after_gens" "$before_children" "$after_children" "$slot" kept
    done < <(awk '$1 == "unchanged" {print $2}' "$predicted")
    while read -r slot; do
        fail "the stub sets are not meant to add or remove slots, but $label lists $slot"
    done < <(awk '$1 == "removed" || $1 == "added" {print $2}' "$predicted")
}

check_pair "$WORK/predicted-a-b.txt" "$WORK/gens-a.txt" "$WORK/gens-b.txt" \
    "$WORK/children-a.txt" "$WORK/children-b.txt" a-b

# --- 6. b -> c: the slot a->b left alone must now move ---------------------
say ""
say "--- apply-plan C (changes the slot the first swap left alone)"
probe apply-plan --payload "$(payload_of "$PLAN_C")"
say ""
say "--- state after the second swap"
snapshot "$WORK/gens-c.txt" "$WORK/children-c.txt"
check_pair "$WORK/predicted-b-c.txt" "$WORK/gens-b.txt" "$WORK/gens-c.txt" \
    "$WORK/children-b.txt" "$WORK/children-c.txt" b-c

# The control slot never moved in either direction.
A_WITNESS="$(gen_of "$WORK/gens-a.txt" witness)"
C_WITNESS="$(gen_of "$WORK/gens-c.txt" witness)"
[ "$A_WITNESS" = "$C_WITNESS" ] || fail "the control slot witness moved: $A_WITNESS -> $C_WITNESS"
verdict witness "unchanged-across-both-swaps gen $C_WITNESS"

# --- 7. the record: the active Plan is the one applied ---------------------
probe get-active-plan > /dev/null
ACTIVE_DIGEST="$(field "$WORK/probe/get-active-plan.out" plan_digest)"
EXPECTED_C="$(
    { head -c 40 -- "$PLAN_C"; head -c 32 /dev/zero; tail -c +73 -- "$PLAN_C"; } \
        | sha256sum | cut -d' ' -f1
)"
[ "$ACTIVE_DIGEST" = "$EXPECTED_C" ] \
    || fail "the active plan is $ACTIVE_DIGEST, the artifact digest is $EXPECTED_C"
verdict active-plan "is-plan-c $ACTIVE_DIGEST"

# --- 8. clean shutdown -----------------------------------------------------
say ""
say "--- clean shutdown"
kill -TERM "$RESIDENT_PID"
if ! wait "$RESIDENT_PID"; then fail "the resident did not exit 0 on SIGTERM"; fi
RESIDENT_PID=""
[ ! -e "$SOCK" ] || fail "the socket file survived shutdown"
grep -q ': stopped$' "$WORK/resident.out" || fail "the resident printed no stopped line"
verdict shutdown "exit-0 socket-removed stopped-line"

say ""
say "==== verdict ===="
cat "$VERDICTS"
say ""
say "all properties held"
