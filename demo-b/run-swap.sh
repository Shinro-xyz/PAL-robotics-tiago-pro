#!/usr/bin/env bash
# N.4 / N.6 — the Cake-run swap, end to end, inside the container.
#
# Two Plans of the same eight slots, built into ONE container root (a slot's configuration
# carries absolute paths, so its digest is deployment-local and two Plans built into different
# roots are not comparable). The resident starts on A, the whole stack is waited for, B is
# applied over the real admin socket, and then the roadmap's questions are answered from state
# rather than from logs:
#
#   * criterion 1 — does the gazebo slot keep its PID, and does anything outside the affected
#     set move at all?
#   * criterion 2 — are the target end effector's controllers the ones that end up active?
#   * criterion 3 — when the swap is wrong, does the record NAME the failed check, and does
#     RequestRollback put Plan A back?
#
# **The transaction commits before the children are done.** `bring_up_incoming` forks every
# changed slot's child in one wave and the composition layer never polls a child's verdict (a
# spawned child reads as HEALTHY), so `transaction_phase COMPLETED` is the beginning of the
# question, not the answer: the helpers' verdict files and the health predicate decide whether
# the swap is KEPT. That is why this script has a rollback path, and why the record is written
# either way.
#
# usage: ./demo-b/run-swap.sh [--from SET] [--to SET] [--keep] [--no-rollback]
#
#   --from / --to   pal-gripper | pal-noee   (default: pal-gripper -> pal-noee)
#   --keep          leave the container running for inspection
#   --no-rollback   keep a failed swap in place and exit 4, instead of rolling back
#   --fault         apply the criterion-3 injection (`pal-noee-fault`: a Plan whose spawners
#                   expectation names a controller this robot cannot activate), so the swap
#                   commits and the checks fail — the case the revert path exists for
#
# Exit codes: 0 every criterion held and the shutdown was clean · 1 a criterion failed and was
# reverted (or the revert itself failed) · 2 usage · 3 blocked by the environment, named in the
# output · 4 failed with rollback disabled · 5 the swap held but the shutdown left processes
# behind · 6 **a `--fault` run did its job** — the injected check was named and the revert
# recovered the stack. The 6 exists because a fault run is a *proving* run: its record contains an
# `ok:false` row on purpose, so without it a consumer would read the demonstration of criterion 3
# as a failed swap. `teardown` is excluded from the proof, exactly as 5 excludes it from "the swap
# held" — it is a separate axis (F2, an upstream drain bound) and it is still printed and recorded;
# the only `ok:false` rows a 6 may carry are `target-stack` (the injected fault), `verdict` (the
# rollback path's own summary) and `teardown`. Any other one means the fault run also broke
# something, and that is exit 1.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$HERE/cake"
IMAGE="${SWAP_IMAGE:-palrobotics/public-simulation-humble-public:latest}"
FROM_SET="pal-gripper"
TO_SET="pal-noee"
KEEP=0
ROLLBACK=1
FAULT=0
while [ $# -gt 0 ]; do
    case "$1" in
        --from) FROM_SET="${2-}"; shift 2 ;;
        --to) TO_SET="${2-}"; shift 2 ;;
        --keep) KEEP=1; shift ;;
        --no-rollback) ROLLBACK=0; shift ;;
        --fault) TO_SET="pal-noee-fault"; FAULT=1; shift ;;
        -h | --help) sed -n '2,42p' "${BASH_SOURCE[0]}"; exit 0 ;;
        *) echo "usage: ./demo-b/run-swap.sh [--from SET] [--to SET] [--keep] [--no-rollback]" >&2; exit 2 ;;
    esac
done

PLAN_BIN="$CRATE/target/debug/tiago-plan"
RESIDENT="$CRATE/bin/plan-resident-fork"
PROBE="$CRATE/bin/admin-probe"
PLAN_CHECK="$HERE/../pal-findings/probe-plan-check.py"
for required in "$PLAN_BIN" "$RESIDENT" "$PROBE" "$PLAN_CHECK"; do
    [ -e "$required" ] || { echo "ERROR: $required is missing" >&2; exit 1; }
done

N=1
while [ -e "$HERE/../pal-findings/runs/cake-swap-$N" ]; do N=$((N + 1)); done
RUN="$HERE/../pal-findings/runs/cake-swap-$N"
mkdir -p "$RUN"
CONTAINER="tiago-swap-$N"
CT_ROOT="/opt/demo/swap-$N"
SOCK="$CT_ROOT/admin.sock"
CONF="$CT_ROOT/resident.conf"
LOGS="$CT_ROOT/logs"
RECORD="$RUN/record.jsonl"
: > "$RECORD"

say() { printf '%s\n' "$*"; }

# One line per check, in the record, in the order the checks ran. `detail` is free text and is
# what criterion 3 reads: the record has to name the check that failed, not just fail.
check() {
    local name="$1" ok="$2" detail="${3//\"/\'}"
    printf '{"check":"%s","ok":%s,"detail":"%s"}\n' "$name" "$ok" "$detail" >> "$RECORD"
    if [ "$ok" = true ]; then say "  ok   $name — $detail"; else say "  FAIL $name — $detail"; fi
}
collect_logs() {
    for name in resident.out resident.err; do
        docker exec "$CONTAINER" cat "$LOGS/$name" > "$RUN/$name" 2>/dev/null || true
    done
    docker exec "$CONTAINER" /bin/sh -c \
        "tar -C '$CT_ROOT' -cf - child/verdicts state-root/resources 2>/dev/null" \
        > "$RUN/slot-evidence.tar" 2>/dev/null || true
}
fail() { check verdict false "$*"; say "FAIL $*" >&2; collect_logs; exit 1; }
cleanup() {
    collect_logs
    if [ "$KEEP" -eq 0 ]; then docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
    else say "container kept: $CONTAINER (deployment at $CT_ROOT)"; fi
}
trap cleanup EXIT

field() { sed -nE "s/^$2 (.*)$/\1/p" "$1"; }

# --- 0. the container and one deployment for both Plans --------------------------------
say "=== cake swap $N  ($RUN)"
say "from:  $FROM_SET"
say "to:    $TO_SET"
# Two mounts, and the split matters:
#
#   $CRATE  -> $CRATE   the binaries (read-only)
#   the three helpers and `helpers/` -> /opt/demo/... (read-only)
#
# The second is what the slot table names: a slot's child is `/opt/demo/model_swap.py` and
# friends (`src/pal.rs`), because a deployment has to ship the code its configuration names.
# The *state* root is a different path on purpose (`/opt/demo/swap-N`), because the resident
# refuses a store it does not own and a bind-mounted host directory is owned by the host user.
# A run without these mounts reports `can't open file '/opt/demo/model_swap.py'` in the
# model-swap slot's log and no verdict at all — which is how this was found (run 3).
docker run -d --name "$CONTAINER" \
    -v "$CRATE:$CRATE:ro" \
    -v "$HERE/model_swap.py:/opt/demo/model_swap.py:ro" \
    -v "$HERE/spawner_step.py:/opt/demo/spawner_step.py:ro" \
    -v "$HERE/gated_launch.py:/opt/demo/gated_launch.py:ro" \
    -v "$HERE/helpers:/opt/demo/helpers:ro" \
    -v "$PLAN_CHECK:/opt/demo/probe-plan-check.py:ro" \
    "$IMAGE" tail -f /dev/null > "$RUN/docker-run.txt" \
    || fail "docker could not start $CONTAINER"
sleep 1
docker inspect -f '{{.State.Running}}' "$CONTAINER" | grep -qx true || fail "the container is not running"

say ""
say "--- building both Plans into one container root"
# The redirect below needs the directory to exist *before* the build creates it.
docker exec "$CONTAINER" mkdir -p "$CT_ROOT" || fail "could not create $CT_ROOT in the container"

# The manifest is written INSIDE the deployment and then copied out: `tiago-plan diff` runs in
# the container, so it has to be able to read both manifests, and `$RUN` is not mounted.
for set in "$FROM_SET" "$TO_SET"; do
    docker exec "$CONTAINER" /bin/sh -c \
        "'$PLAN_BIN' build --out-dir '$CT_ROOT' --set '$set' --gate-fixture-key > '$CT_ROOT/manifest-$set.txt'" \
        || fail "tiago-plan could not build $set"
    docker exec "$CONTAINER" cat "$CT_ROOT/manifest-$set.txt" > "$RUN/manifest-$set.txt" \
        || fail "could not read the manifest for $set back out of the container"
done
PLAN_A="$(field "$RUN/manifest-$FROM_SET.txt" plan_artifact)"
PLAN_B="$(field "$RUN/manifest-$TO_SET.txt" plan_artifact)"
STORE_ROOT="$(field "$RUN/manifest-$FROM_SET.txt" store_root)"
PUBLIC_KEY="$(field "$RUN/manifest-$FROM_SET.txt" public_key)"
[ -n "$PLAN_A" ] && [ -n "$PLAN_B" ] || fail "the manifests named no plan artifact"

# The builder's prediction, recorded before the engine is asked: the closure must agree with
# it, and a disagreement is a finding rather than a rounding error.
docker exec "$CONTAINER" "$PLAN_BIN" diff \
    --a "$CT_ROOT/manifest-$FROM_SET.txt" --b "$CT_ROOT/manifest-$TO_SET.txt" > "$RUN/predicted.txt" 2>&1 || true
CHANGED="$(awk '$1 == "changed" {for (i = 2; i <= NF; i++) printf "%s ", $i}' "$RUN/predicted.txt")"
UNCHANGED="$(awk '$1 == "unchanged" {for (i = 2; i <= NF; i++) printf "%s ", $i}' "$RUN/predicted.txt")"
say "predicted: unchanged [$UNCHANGED] changed [$CHANGED]"
[ -n "$UNCHANGED" ] || fail "the prediction names no unchanged slot, so criterion 1 would be vacuous"
check predicted true "unchanged=[$UNCHANGED] changed=[$CHANGED]"

{
    echo "store_root = $STORE_ROOT"
    echo "admin_socket_path = $SOCK"
    echo "admin_socket_group = root"
    echo "admin_socket_mode = 0660"
    echo "admin_max_connections = 4"
    echo "signature_policy = require"
    echo "trusted_keys = $PUBLIC_KEY"
    echo "flight_ring_capacity = 256"
    echo "target_profile = lekiwi-mvp"
    echo "plan_artifact = $PLAN_A"
} > "$RUN/resident.conf"
docker exec -i "$CONTAINER" /bin/sh -c "mkdir -p '$LOGS' && cat > '$CONF'" < "$RUN/resident.conf" \
    || fail "could not write the resident's configuration into the container"

# --- asking the container questions ---------------------------------------------------
UUID_SEQ=0
probe() {
    local op="$1"; shift
    UUID_SEQ=$((UUID_SEQ + 1))
    docker exec "$CONTAINER" "$PROBE" request "$SOCK" "$op" \
        --uuid "$(printf 'f7%030x' "$UUID_SEQ")" "$@" > "$RUN/probe-$op.out" 2>&1 || {
        cat "$RUN/probe-$op.out" >&2
        return 1
    }
    grep -qx 'status ok' "$RUN/probe-$op.out"
}
# `pid: cmdline` per process, so a PID is asserted against a real process rather than prose.
snapshot() {
    docker exec "$CONTAINER" /bin/sh -c \
        'for p in /proc/[0-9]*; do printf "%s: " "${p#/proc/}"; tr "\0" " " < "$p/cmdline" 2>/dev/null; echo; done' \
        > "$1" || true
}
# The first PID whose command line contains `$1`, read from a snapshot file.
pid_of() { grep -F -- "$1" "$2" 2>/dev/null | head -1 | cut -d: -f1; }
count_of() { grep -cF -- "$1" "$2" 2>/dev/null || true; }

# The controllers a value ends with are measured facts, not assumptions
# (../pal-findings/runs/*/after/controllers.txt): 7 with the gripper, 5 without.
# Each list on ONE line: a `\`-continued string keeps the next line's indentation, and an
# expected set with two spaces in it would never equal a sorted `tr`-joined list.
expected_controllers() {
    case "$1" in
        *gripper*) echo "arm_left_controller arm_right_controller gripper_left_controller gripper_right_controller head_controller joint_state_broadcaster torso_controller" ;;
        *) echo "arm_left_controller arm_right_controller head_controller joint_state_broadcaster torso_controller" ;;
    esac
}
active_controllers() {
    docker exec "$CONTAINER" bash -lc \
        'source /opt/ros/humble/setup.bash && timeout 40 ros2 control list_controllers' 2>&1 \
        | sed -e 's/\x1b\[[0-9;]*m//g' | awk '$3 == "active" {print $1}' | sort | tr '\n' ' ' \
        | sed 's/ $//'
}
# The description, asked through the node's parameter: `ros2 topic echo` needs `--no-daemon`
# here and then still receives nothing within 40 s, while `param get` answers immediately. It
# WAITS, because `ros2` needs a moment to find the node's parameter service and a single sample
# reads "no gripper link" for a description that is simply not reachable yet (measured: run 8
# failed its own boot check that way).
wait_description() {
    local marker="$1" expect_present="$2" budget="${3:-120}"
    local at=$((SECONDS + budget)) occurrences answer
    while [ "$SECONDS" -lt "$at" ]; do
        answer="$(docker exec "$CONTAINER" bash -lc \
            'source /opt/ros/humble/setup.bash && timeout 45 ros2 param get --no-daemon /robot_state_publisher robot_description' 2>&1 || true)"
        occurrences="$(printf '%s' "$answer" | grep -c "$marker" || true)"
        if printf '%s' "$answer" | grep -q '<robot'; then
            if [ "$expect_present" = 1 ] && [ "${occurrences:-0}" -ge 1 ]; then
                echo "present:${occurrences}"
                return 0
            fi
            if [ "$expect_present" = 0 ] && [ "${occurrences:-0}" -eq 0 ]; then
                echo "absent:0"
                return 0
            fi
        fi
        sleep 2
    done
    echo "timeout:${occurrences:-0}"
    return 1
}
verdict_of() { docker exec "$CONTAINER" cat "$CT_ROOT/child/verdicts/$1" 2>/dev/null | head -1 || true; }
# A verdict this call can trust: one written since it started. Without this, a rollback reads the
# swap's own verdict and concludes the stack is up when it is not (measured: run 8).
fresh_verdict_of() {
    local name="$1" since="$2"
    docker exec "$CONTAINER" /bin/sh -c \
        "f='$CT_ROOT/child/verdicts/$name'; [ -f \"\$f\" ] && [ \$(stat -c %Y \"\$f\") -ge $since ] && head -1 \"\$f\"" 2>/dev/null || true
}

# Wait for a whole stack: the helpers' verdicts, then the controllers that value needs. Every
# wait has a deadline; a timeout is a named failure, never a hang.
wait_stack() {
    local set="$1" label="$2" budget="${3:-420}"
    local expected controllers at since
    expected="$(expected_controllers "$set")"
    # One second of slack for a verdict written in the same second this call started.
    since=$(( $(date +%s) - 1 ))
    at=$((SECONDS + budget))
    while [ "$SECONDS" -lt "$at" ]; do
        local model spawners
        model="$(fresh_verdict_of model-swap "$since")"
        spawners="$(fresh_verdict_of spawners "$since")"
        # A refused verdict is the *answer* here, not a crash: after a swap it is exactly the
        # failure the rollback path exists for, so the function reports it and the caller
        # decides. At boot there is nothing to roll back to, and the caller fails.
        case "$model" in fail*) echo "$label: model-swap refused — $model"; return 1 ;; esac
        case "$spawners" in fail*) echo "$label: spawners refused — $spawners"; return 1 ;; esac
        if [ "${model%% *}" = ok ] && [ "${spawners%% *}" = ok ]; then
            controllers="$(active_controllers)"
            if [ "$controllers" = "$expected" ]; then
                echo "$label: $(echo "$controllers" | wc -w) controllers active"
                return 0
            fi
        fi
        sleep 2
    done
    echo "$label: not up within ${budget}s — model='$(fresh_verdict_of model-swap "$since")' spawners='$(fresh_verdict_of spawners "$since")' controllers='$(active_controllers)' expected='$expected'"
    return 1
}

# --- 1. the initial stack -------------------------------------------------------------
say ""
say "--- starting the resident on $FROM_SET"
docker exec -d "$CONTAINER" /bin/sh -c "exec '$RESIDENT' --config '$CONF' > '$LOGS/resident.out' 2> '$LOGS/resident.err'"
ready=0
for _ in $(seq 1 900); do
    docker exec "$CONTAINER" cat "$LOGS/resident.out" > "$RUN/resident.out" 2>/dev/null || true
    grep -q ': ready pid=' "$RUN/resident.out" 2>/dev/null && { ready=1; break; }
    docker exec "$CONTAINER" cat "$LOGS/resident.err" > "$RUN/resident.err" 2>/dev/null || true
    grep -qiE 'refused|not owned' "$RUN/resident.err" 2>/dev/null && break
    sleep 0.2
done
[ "$ready" -eq 1 ] || { cat "$RUN/resident.out" "$RUN/resident.err" >&2; fail "the resident did not become ready"; }
check admitted true "$(grep ': plan active ' "$RUN/resident.out" | head -1 | sed 's/^.*bindings=/bindings=/')"

say ""
say "--- the initial stack (the same helpers, the same order, at boot)"
if ! STACK_MSG="$(wait_stack "$FROM_SET" boot)"; then cat "$RUN/probe-list-slots.out" > /dev/null 2>&1 || true; fail "$STACK_MSG"; fi
say "  $STACK_MSG"
DESC_A="$(wait_description gripper_right_grasping_link 1 180 || true)"
check boot-description "$([ "${DESC_A%%:*}" = present ] && echo true || echo false)" \
    "the gripper link is in /robot_description ($DESC_A)"

snapshot "$RUN/processes-A.txt"
GZ_A="$(pid_of gzserver "$RUN/processes-A.txt")"
RSP_A="$(pid_of robot_state_publisher "$RUN/processes-A.txt")"
MG_A="$(count_of move_group.launch.py "$RUN/processes-A.txt")"
GENS_BEFORE="$(probe list-slots > /dev/null && sed -nE 's/^slot .*generation=([0-9]+).* name=([^ ]+) .*/\2:\1/p' "$RUN/probe-list-slots.out" | sort | tr '\n' ' ')"
check snapshot-before true "gzserver=$GZ_A robot_state_publisher=$RSP_A move_group-launches=$MG_A gens=[$GENS_BEFORE]"

# **Establish a durable rollback target.** `RequestRollback` refuses with
# `ROLLBACK_CLASS_BASE + 3` = `TargetNotDurable` after a plain apply, because the Plan the
# commit replaced is the one the resident *adopted at start* — never committed by this
# surface, so never written to the durable Plan store. Applying the active Plan once (a
# no-op transaction that still commits) puts it there, and the swap's own commit then has a
# rollback target that exists. Measured, not assumed: without this line the rollback path
# answers `mutation_refused 113` (run 5).
probe apply-plan --payload "$PLAN_A" > /dev/null || fail "the warm-up apply of the active Plan did not answer ok"
WARM_PHASE="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$RUN/probe-apply-plan.out")"
check rollback-target "$([ "$WARM_PHASE" = COMPLETED ] && echo true || echo false)" \
    "a no-op commit of the active Plan makes it a durable rollback target (phase=${WARM_PHASE:-none})"

# --- 2. the transaction ---------------------------------------------------------------
say ""
say "--- apply-plan $TO_SET"
UUID_SEQ=$((UUID_SEQ + 1))
T0="$(date +%s%N)"
docker exec "$CONTAINER" "$PROBE" request "$SOCK" apply-plan \
    --uuid "$(printf 'f7%030x' "$UUID_SEQ")" --payload "$PLAN_B" > "$RUN/probe-apply.out" 2>&1 || true
T1="$(date +%s%N)"
APPLY_MS=$(((T1 - T0) / 1000000))
PHASE="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$RUN/probe-apply.out")"
say "  apply-plan answered phase=${PHASE:-none} in ${APPLY_MS} ms (this script's clock, docker included)"
[ "${PHASE:-}" = "COMPLETED" ] || fail "the transaction did not commit: phase='${PHASE:-none}' (see probe-apply.out)"
check apply-plan true "COMPLETED in ${APPLY_MS}ms (script clock, docker included)"

say ""
say "--- the target stack: the helpers must produce it before any criterion can hold"
STACK_FAILED=0
if STACK_MSG="$(wait_stack "$TO_SET" swapped)"; then
    say "  $STACK_MSG"
else
    # The transaction committed; the children could not deliver what was asked. Criterion 3's
    # case, reached on purpose with --fault.
    check target-stack false "$STACK_MSG"
    STACK_FAILED=1
fi

# --- 3. the criteria ------------------------------------------------------------------
if [ "$STACK_FAILED" -eq 0 ]; then
snapshot "$RUN/processes-B.txt"
GZ_B="$(pid_of gzserver "$RUN/processes-B.txt")"
GENS_AFTER="$(probe list-slots > /dev/null && sed -nE 's/^slot .*generation=([0-9]+).* name=([^ ]+) .*/\2:\1/p' "$RUN/probe-list-slots.out" | sort | tr '\n' ' ')"
check gz-witness "$([ -n "$GZ_A" ] && [ "$GZ_A" = "$GZ_B" ] && echo true || echo false)" \
    "gzserver pid $GZ_A -> $GZ_B: the one slot the closure left alone"

EXPECTED="$(expected_controllers "$TO_SET")"
ACTIVE="$(active_controllers)"
check controllers "$([ "$ACTIVE" = "$EXPECTED" ] && echo true || echo false)" "active=[$ACTIVE] expected=[$EXPECTED]"

DESC_B="$(wait_description gripper_right_grasping_link 0 180 || true)"
check description "$([ "${DESC_B%%:*}" = absent ] && echo true || echo false)" \
    "the description answers and the gripper link is gone ($DESC_B)"

# MoveIt's own answer, which is the check `rswap-2` needed and a PID count cannot give: a
# reachable target by construction, so a failure is the model and not the geometry.
if docker exec "$CONTAINER" bash -lc \
    "source /opt/ros/humble/setup.bash && timeout 180 python3 /opt/demo/probe-plan-check.py arm_right_7_link arm_right" \
    > "$RUN/plan-check.txt" 2>&1; then
    check plan-check true "$(grep -c . "$RUN/plan-check.txt") lines; ik and plan both answered"
else
    check plan-check false "$(tail -2 "$RUN/plan-check.txt" | tr '\n' ' ')"
fi

fi

FAILED="$(grep -c '"ok":false' "$RECORD" || true)"
if [ "${FAILED:-0}" -eq 0 ]; then
    check verdict true "kept: $FROM_SET -> $TO_SET; gens before=[$GENS_BEFORE] after=[$GENS_AFTER]"
else
    if [ "$ROLLBACK" -eq 0 ]; then
        check verdict false "$FAILED check(s) failed; rollback disabled by the caller"
        say ""; say "==== record ===="; cat "$RECORD"; exit 4
    fi
    say ""
    say "--- $FAILED check(s) failed; restoring $FROM_SET"
    # **A revert is a forward apply.** `RequestRollback` is not one, and using it here would make
    # the revert impossible: measured with `tests/fixture-oneshot.sh`, a rollback restores the
    # Plan the *last commit replaced* and recreates nothing — the generation and the configuration
    # digest of every slot stay exactly where the failed swap left them. So the record would name
    # Plan A while the deployment still ran Plan B's children, and a following `apply-plan A` would
    # then be a no-op (the active plan is already A) and could never recover the chain. That is
    # precisely what the fault run showed before this comment existed.
    #
    # Applying the previous Plan is an ordinary transaction: seven slots change configuration, so
    # seven new generations are created and the whole helper chain re-runs. That is run 9's
    # mechanism, in the other direction, and it is what "make it so again" means.
    say "  reverting by applying $FROM_SET (a forward transaction), not by RequestRollback"
    probe apply-plan --payload "$PLAN_A" > /dev/null || fail "the revert apply did not answer ok"
    REVERT_PHASE="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$RUN/probe-apply-plan.out")"
    [ "$REVERT_PHASE" = COMPLETED ] || fail "the revert did not commit: phase='${REVERT_PHASE:-none}'"
    if STACK_MSG="$(wait_stack "$FROM_SET" revert)"; then
        recovered="apply-previous-plan"
        check revert-apply true "the previous Plan applied as a forward transaction (COMPLETED): $STACK_MSG"
    else
        fail "the revert applied but the stack did not recover: $STACK_MSG"
    fi
    GZ_C="$(snapshot "$RUN/processes-C.txt"; pid_of gzserver "$RUN/processes-C.txt")"
    DESC_C="$(wait_description gripper_right_grasping_link 1 180 || true)"
    check reverted "$([ "${DESC_C%%:*}" = present ] && echo true || echo false)" \
        "$FROM_SET is active again via $recovered: gripper link back ($DESC_C), gzserver pid $GZ_C (was $GZ_A)"
    check verdict false "$FAILED check(s) failed; $FROM_SET restored via $recovered — the record names them above"
fi

# --- 4. shutdown, and what survived ---------------------------------------------------
say ""
say "--- clean shutdown"
probe request-clean-shutdown > /dev/null || fail "clean shutdown did not answer ok"
for _ in $(seq 1 300); do
    docker exec "$CONTAINER" pgrep -f plan-resident-fork > /dev/null 2>&1 || break
    sleep 0.1
done
snapshot "$RUN/processes-after.txt"
ORPHANS=0
for wanted in gzserver robot_state_publisher move_group play_motion2 gated_launch.py; do
    if [ -n "$(pid_of "$wanted" "$RUN/processes-after.txt")" ]; then
        say "  survivor: $(grep -F -- "$wanted" "$RUN/processes-after.txt" | head -1)"
        ORPHANS=$((ORPHANS + 1))
    fi
done
check teardown "$([ "$ORPHANS" -eq 0 ] && echo true || echo false)" "kinds of process outliving the resident=$ORPHANS"

say ""
say "==== record ===="
cat "$RECORD"
say ""
if ! grep -q '"check":"verdict","ok":true' "$RECORD"; then
    # A `--fault` run is a **proving** run: the check it fails is the fault it injected, and the
    # revert that recovers the stack is the thing being demonstrated. Exit 6 says exactly that, so
    # Phase 3's fault matrix never has to read a record to disambiguate an exit code — the mistake
    # `rswap-2` taught us to avoid, in the other direction. The extra rows are what make it a
    # proof and not an excuse: the only `ok:false` rows allowed are the injected `target-stack`, the
    # rollback path's own `verdict`, and `teardown`; the recovery must be measured (`revert-apply`
    # and `reverted` both true). `teardown` is carved out because it is F2's upstream drain bound —
    # reported here and never allowed to decide a swap's verdict, the same separation exit 5 makes on
    # the normal path. Any other `ok:false` row still exits 1.
    OTHER_FAILS="$(grep '"ok":false' "$RECORD" | grep -v '"check":"\(target-stack\|verdict\|teardown\)"' | wc -l || true)"
    if [ "$FAULT" -eq 1 ] && [ "${OTHER_FAILS// /}" -eq 0 ] \
        && grep -q '"check":"target-stack","ok":false' "$RECORD" \
        && grep -q '"check":"revert-apply","ok":true' "$RECORD" \
        && grep -q '"check":"reverted","ok":true' "$RECORD"; then
        say "fault run proved: the injected check was named and the revert recovered $FROM_SET ($RUN)"
        if grep -q '"check":"teardown","ok":false' "$RECORD"; then
            say "  ...and the shutdown left processes behind (F2) — the fault proved regardless ($RUN)"
        fi
        exit 6
    fi
    exit 1
fi
if grep -q '"check":"teardown","ok":false' "$RECORD"; then
    # The swap held; the *shutdown* did not. Kept apart on purpose: criteria 1 and 2 are the
    # demo's claims, and the orphan question is a separate finding with its own cause
    # (`drain ... deadline_exhausted=N` in the resident's shutdown line). Conflating them
    # would let a teardown defect read as a swap failure, or hide one behind the other.
    say "swap held, but the shutdown left processes behind — see the teardown row ($RUN)"
    exit 5
fi
say "swap held, and the shutdown was clean ($RUN)"
exit 0
