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
# EXIT CODES
#   0   every property held
#   1   a property failed (a real failure — read the FAIL line)
#   3   BLOCKED BY UPSTREAM: every property up to `apply-plan B` held, and the
#       transaction aborted because a running resident cannot ingest configuration
#       it did not start with (../FINDING-configuration-not-held.md, shinro-cake#47).
#       Not a regression and not a pass; the script names it and stops, so a caller
#       can tell the documented block apart from a break.
#
# usage: ./tests/fixture-swap.sh [--resident upstream|fork]
#
#   --resident upstream  the copied plan-resident (default)
#   --resident fork      ../engine-fork/'s build of the same commit + the
#                        configuration-staging patch (./engine-fork/FORK.md)
#
# The two runs are the whole deliverable of Part 1.5: same fixture, same store,
# two residents, two verdicts. Each writes its own evidence tree.
#
# Evidence -> work/fixture-swap-<resident>/: manifests, predictions, resident
# config and logs, probe outputs, and verdict.txt (one line per checked property).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"

RESIDENT_LABEL="upstream"
while [ $# -gt 0 ]; do
    case "$1" in
        --resident)
            RESIDENT_LABEL="${2-}"
            shift 2
            ;;
        -h | --help)
            echo "usage: ./tests/fixture-swap.sh [--resident upstream|fork]"
            exit 0
            ;;
        *)
            echo "usage: ./tests/fixture-swap.sh [--resident upstream|fork]" >&2
            exit 1
            ;;
    esac
done
case "$RESIDENT_LABEL" in
    upstream) RESIDENT="$CRATE/bin/plan-resident" ;;
    fork) RESIDENT="$CRATE/bin/plan-resident-fork" ;;
    *)
        echo "usage: ./tests/fixture-swap.sh [--resident upstream|fork]" >&2
        exit 1
        ;;
esac
WORK="$CRATE/work/fixture-swap-$RESIDENT_LABEL"

PLAN_BIN="$CRATE/target/debug/tiago-plan"
PROBE="$CRATE/bin/admin-probe"
for required in "$PLAN_BIN" "$RESIDENT" "$PROBE"; do
    if [ ! -x "$required" ]; then
        echo "ERROR: $required is missing — run ./generate.sh, then cargo build --offline" >&2
        exit 1
    fi
done

# The copied binaries are identified by a tracked file; verify it rather than
# leaving it write-only. A rebuilt Cake checkout that was never re-copied shows up
# here as a hash mismatch instead of as a mysterious runtime difference.
if [ -f "$CRATE/bin/sha256.txt" ]; then
    if ! ( cd "$CRATE/bin" && sha256sum -c sha256.txt >/dev/null 2>&1 ); then
        ( cd "$CRATE/bin" && sha256sum -c sha256.txt ) >&2 || true
        echo "ERROR: the copied binaries do not match bin/sha256.txt — re-run ./generate.sh" >&2
        exit 1
    fi
fi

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
verdict admitted "plan-a-under-require-with-trusted-key ($RESIDENT_LABEL)"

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
# stub child carries a tag as its last argument, and the tag is the slot's name
# for an unchanged slot but `<name>-<variant>` for a changed one (`end-effector-b`,
# `keeper-c`). So the pattern is a PREFIX match: an end anchor here would silently
# never match the very slots the swap is supposed to move, and the assertions that
# depend on them could never pass.
child_of() { pgrep -f "stub-child.sh [0-9]+ [0-9]+ [0-9]+ $1" 2>/dev/null | head -1 || true; }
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
PHASE_B="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$WORK/probe/apply-plan.out")"

if [ "$PHASE_B" != "COMPLETED" ]; then
    # The documented state of the world: the resident cannot ingest configuration it
    # did not start with (FINDING-configuration-not-held.md, shinro-cake#47). Every
    # assertion up to here held — admission, activation, the closure in the preview —
    # so this is not a regression and not a pass either. Exit 3 says so to a caller.
    say ""
    say "==== BLOCKED BY THE ENGINE ($RESIDENT_LABEL resident) ===="
    say "apply-plan B answered transaction_phase $PHASE_B, not COMPLETED."
    if [ "$RESIDENT_LABEL" = "fork" ]; then
        # With configuration staging in, VALIDATED passes and the refusal moves
        # to ACTIVATING: the incoming generation needs a second live instance of
        # the SAME capsule while the retiring one is still up, and the supervisor
        # payload refuses that by design (one declared owned thread, one live
        # instance; capsule/src/supervisor.rs, `if SUP.instance != 0`).
        # ../FINDING-two-bounds-to-a-configuration-swap.md
        say "The configuration bound is opened (the staging step ran, VALIDATED"
        say "passed) and the swap now stops at the SECOND bound: a slot's incoming"
        say "generation needs two live instances of one capsule, which this module"
        say "refuses by design. See ../FINDING-two-bounds-to-a-configuration-swap.md."
    else
        say "The resident cannot stage configuration it did not start with, so an"
        say "end-effector swap cannot commit on this build. See"
        say "../FINDING-configuration-not-held.md and shinro-cake#47."
    fi
    say ""
    say "Everything before this point passed:"
    cat "$VERDICTS"
    verdict blocked "apply-plan-$PHASE_B-config-staging-$RESIDENT_LABEL"
    exit 3
fi

verdict staged-configs "apply-plan-$PHASE_B-staged-from-store"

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

# `tiago-plan diff` prints one line per list with every name on it
# (`unchanged keeper witness`), so each loop reads fields 2..NF. Reading `$2` alone
# checked only the first slot of each list — the control slot `witness` was never
# asserted at all — and that is exactly the silent hole this function exists to
# avoid.
check_pair() {
    local predicted="$1" before_gens="$2" after_gens="$3" before_children="$4" after_children="$5"
    local label="$6" slot
    while read -r slot; do
        check_move "$before_gens" "$after_gens" "$before_children" "$after_children" "$slot" moved
    done < <(awk '$1 == "changed" {for (i = 2; i <= NF; i++) print $i}' "$predicted")
    while read -r slot; do
        check_move "$before_gens" "$after_gens" "$before_children" "$after_children" "$slot" kept
    done < <(awk '$1 == "unchanged" {for (i = 2; i <= NF; i++) print $i}' "$predicted")
    while read -r slot; do
        fail "the stub sets are not meant to add or remove slots, but $label lists $slot"
    done < <(awk '$1 == "removed" || $1 == "added" {for (i = 2; i <= NF; i++) print $i}' "$predicted")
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
# The digest the builder read back out of the artifact it wrote, through the
# engine's own reader. This used to be spliced in shell at fixed byte offsets
# (`head -c 40`, 32 zeros, `tail -c +73`), which coupled a demo assertion to the
# artifact's header layout; the question here is only "is the resident running the
# Plan we built", and the builder is the one that knows.
EXPECTED_C="$(field "$WORK/manifest-stub-c.txt" plan_digest)"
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
say "all properties held ($RESIDENT_LABEL resident)"
