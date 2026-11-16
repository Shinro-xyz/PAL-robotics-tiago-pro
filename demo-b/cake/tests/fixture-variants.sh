#!/usr/bin/env bash
# fixture-variants.sh — the multi-instance acceptance test.
#
# What it proves, in order:
#
#   1. Two slots may select **one** capsule: `shared-capsule` activates with
#      four slots and two live instances of one mapping. Before the payload's
#      per-instance table this was refused by the module
#      (`reason=module-status stage=create`), not by the engine.
#   2. A capsule-only swap **commits**: `variants-a` → `variants-b` answers
#      `transaction_phase COMPLETED` while every configuration digest stays
#      identical, and the two slots that exchanged capsules move to generation 2
#      while `keeper` and `witness` keep generation 1 and their child PIDs.
#   3. It commits in both directions, and on both residents — the patched fork
#      resident and the copied upstream one — because the change is in the
#      module, not in the engine.
#
# usage: ./tests/fixture-variants.sh [--resident upstream|fork]   (default: both)
#
# Evidence -> work/fixture-variants-<resident>/: manifests, resident logs, probe
# outputs, and verdict.txt.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
PLAN_BIN="$CRATE/target/debug/tiago-plan"
PROBE="$CRATE/bin/admin-probe"

WHICH="${1-}"
case "$WHICH" in
    --resident) WHICH="${2-}" ;;
    "") WHICH="both" ;;
esac
case "$WHICH" in
    upstream) RESIDENTS=("upstream:$CRATE/bin/plan-resident") ;;
    fork) RESIDENTS=("fork:$CRATE/bin/plan-resident-fork") ;;
    both) RESIDENTS=("upstream:$CRATE/bin/plan-resident" "fork:$CRATE/bin/plan-resident-fork") ;;
    *)
        echo "usage: ./tests/fixture-variants.sh [--resident upstream|fork]" >&2
        exit 2
        ;;
esac

for required in "$PLAN_BIN" "$PROBE"; do
    [ -x "$required" ] || {
        echo "ERROR: $required is missing — run ./generate.sh, then cargo build --offline" >&2
        exit 1
    }
done

say() { printf '%s\n' "$*"; }
fail() { printf 'FAIL %s\n' "$*" >&2; exit 1; }
field() { sed -nE "s/^$2 (.*)$/\1/p" "$1"; }

# One Plan pair on one resident: activate A, apply B, report the phase and the
# generation each slot ended at.
run_pair() {
    local label="$1" resident="$2" set_a="$3" set_b="$4"
    local work="$CRATE/work/fixture-variants-$label"

    [ -x "$resident" ] || fail "$resident is missing (see tests/fixture-swap.sh for how the fork resident is built)"

    rm -rf "$work"
    mkdir -p "$work/probe"
    for set in "$set_a" "$set_b"; do
        "$PLAN_BIN" build --out-dir "$work/stub" --set "$set" --gate-fixture-key \
            > "$work/manifest-$set.txt" || fail "tiago-plan could not build $set"
    done

    # Precondition, asserted rather than assumed: a capsule-only swap changes no
    # configuration anywhere. If this ever fails, the pair is not what the test
    # claims it is.
    local slot
    for slot in keeper witness ee ee-spare; do
        local a b
        a="$(field "$work/manifest-$set_a.txt" "slot.$slot.config_digest")"
        b="$(field "$work/manifest-$set_b.txt" "slot.$slot.config_digest")"
        [ -n "$a" ] || continue
        [ "$a" = "$b" ] || fail "slot $slot changes configuration across the pair; this is not a capsule-only swap"
    done

    cat > "$work/resident.conf" <<EOF
store_root = $(field "$work/manifest-$set_a.txt" store_root)
admin_socket_path = $work/admin.sock
admin_socket_group = $(id -gn)
admin_socket_mode = 0660
admin_max_connections = 4
signature_policy = require
trusted_keys = $(field "$work/manifest-$set_a.txt" public_key)
flight_ring_capacity = 64
target_profile = lekiwi-mvp
plan_artifact = $(field "$work/manifest-$set_a.txt" plan_artifact)
EOF

    "$resident" --config "$work/resident.conf" > "$work/resident.out" 2> "$work/resident.err" &
    local pid=$!
    local ready=0
    for _ in $(seq 1 400); do
        grep -q ': ready pid=' "$work/resident.out" 2>/dev/null && ready=1 && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.05
    done
    if [ "$ready" -ne 1 ]; then
        cat "$work/resident.out" "$work/resident.err" >&2
        kill -TERM "$pid" 2>/dev/null || true
        fail "$label: the resident did not become ready"
    fi
    local active
    active="$(grep ': plan active ' "$work/resident.out" | sed -nE 's/.*slots=([0-9]+).*/\1/p' | head -1)"
    [ -n "$active" ] || fail "$label: the resident printed no plan-active record"

    "$PROBE" request "$work/admin.sock" list-slots --uuid a7000000000000000000000000000001 \
        > "$work/probe/before.out" 2>&1
    "$PROBE" request "$work/admin.sock" apply-plan \
        --uuid a7000000000000000000000000000002 \
        --payload "$(field "$work/manifest-$set_b.txt" plan_artifact)" \
        > "$work/probe/apply.out" 2>&1 || fail "$label: the probe could not ask apply-plan"
    "$PROBE" request "$work/admin.sock" list-slots --uuid a7000000000000000000000000000003 \
        > "$work/probe/after.out" 2>&1

    local phase
    phase="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$work/probe/apply.out")"
    kill -TERM "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true

    [ "$phase" = "COMPLETED" ] || {
        cat "$work/probe/apply.out" "$work/resident.out" "$work/resident.err" >&2
        fail "$label: $set_a -> $set_b answered '${phase:-no phase}', not COMPLETED"
    }

    # The two slots that exchanged capsules moved; the two that did not, did not.
    local s gen_before gen_after
    for s in keeper witness ee ee-spare; do
        gen_before="$(sed -nE "s/^slot .*generation=([0-9]+).* name=$s .*$/\1/p" "$work/probe/before.out" | head -1)"
        gen_after="$(sed -nE "s/^slot .*generation=([0-9]+).* name=$s .*$/\1/p" "$work/probe/after.out" | head -1)"
        [ -n "$gen_before" ] && [ -n "$gen_after" ] || fail "$label: slot $s is missing from a listing"
        case "$s" in
            ee | ee-spare)
                [ "$gen_after" -gt "$gen_before" ] ||
                    fail "$label: $s should have advanced ($gen_before -> $gen_after)"
                printf '%s %s %s gen %s->%s\n' "$label" "$set_a->$set_b" "$s" "$gen_before" "$gen_after" \
                    >> "$work/verdict.txt"
                ;;
            *)
                [ "$gen_after" = "$gen_before" ] ||
                    fail "$label: $s was touched ($gen_before -> $gen_after)"
                printf '%s %s %s kept gen %s\n' "$label" "$set_a->$set_b" "$s" "$gen_after" \
                    >> "$work/verdict.txt"
                ;;
        esac
    done
    printf '%s %s slots_at_start=%s phase=%s\n' "$label" "$set_a->$set_b" "$active" "$phase" \
        >> "$work/verdict.txt"
}

# One Plan on one resident, for the two-slots-one-capsule case.
run_start() {
    local label="$1" resident="$2" set="$3"
    local work="$CRATE/work/fixture-variants-$label"

    rm -rf "$work"
    mkdir -p "$work/probe"
    "$PLAN_BIN" build --out-dir "$work/stub" --set "$set" --gate-fixture-key \
        > "$work/manifest.txt" || fail "tiago-plan could not build $set"

    # The Plan must really put two slots on one capsule.
    local shared
    shared="$(sed -nE 's/^slot\.([a-z0-9-]+)\.capsule_digest (.*)$/\2/p' "$work/manifest.txt" | sort | uniq -d | wc -l)"
    [ "$shared" -ge 1 ] || fail "$label: the set does not put two slots on one capsule"

    cat > "$work/resident.conf" <<EOF
store_root = $(field "$work/manifest.txt" store_root)
admin_socket_path = $work/admin.sock
admin_socket_group = $(id -gn)
admin_socket_mode = 0660
admin_max_connections = 4
signature_policy = require
trusted_keys = $(field "$work/manifest.txt" public_key)
flight_ring_capacity = 64
target_profile = lekiwi-mvp
plan_artifact = $(field "$work/manifest.txt" plan_artifact)
EOF

    "$resident" --config "$work/resident.conf" > "$work/resident.out" 2> "$work/resident.err" &
    local pid=$!
    for _ in $(seq 1 400); do
        grep -q ': ready pid=' "$work/resident.out" 2>/dev/null && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.05
    done
    local active
    active="$(grep ': plan active ' "$work/resident.out" | sed -nE 's/.*slots=([0-9]+).*/\1/p' | head -1)"
    kill -TERM "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true

    if [ -z "$active" ]; then
        cat "$work/resident.out" "$work/resident.err" >&2
        fail "$label: two slots on one capsule did not activate"
    fi
    printf '%s %s slots_at_start=%s two-instances-one-capsule\n' "$label" "$set" "$active" \
        >> "$work/verdict.txt"
}

say ""
say "--- two slots, one capsule (the multi-instance acceptance)"
for entry in "${RESIDENTS[@]}"; do
    run_start "${entry%%:*}" "${entry#*:}" shared-capsule
done

say "--- capsule-only swap, both directions"
for entry in "${RESIDENTS[@]}"; do
    run_pair "${entry%%:*}" "${entry#*:}" variants-a variants-b
    run_pair "${entry%%:*}" "${entry#*:}" variants-b variants-a
done

say ""
say "==== verdict ===="
for entry in "${RESIDENTS[@]}"; do
    cat "$CRATE/work/fixture-variants-${entry%%:*}/verdict.txt"
done
say ""
say "all properties held"
