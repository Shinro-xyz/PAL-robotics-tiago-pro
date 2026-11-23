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
# usage: ./demo-b/run-swap.sh [--from SET] [--to SET] [--keep] [--no-rollback] [--run-dir DIR]
#
#   --from / --to   pal-gripper | pal-noee   (default: pal-gripper -> pal-noee)
#   --keep          leave the container running for inspection
#   --no-rollback   keep a failed swap in place and exit 4, instead of rolling back
#   --fault         apply the criterion-3 injection (`pal-noee-fault`: a Plan whose spawners
#                   expectation names a controller this robot cannot activate), so the swap
#                   commits and the checks fail — the case the revert path exists for
#   --run-dir DIR   write this run's evidence to DIR instead of the next `runs/cake-swap-N`.
#                   `demo-b/capture/run-demo.sh` uses it so the panel watches the very run on
#                   screen; DIR must end in a number (it names the container too).
#
# DEMO_GUI=1 starts gazebo's client on the host's X display (see `demo-b/capture/README.md`).
# It is a **viewer**, execed outside the slot set: the Plan, the digests and every criterion
# are the same headless ones. Off by default, because a measurement does not want a GUI
# stealing CPU from the thing it is timing.
#
# DEMO_GUI_HOLD_S (default 20) is the pause the viewer gets on each side of the swap, so a
# recording shows the robot before and after rather than a screen still loading its meshes.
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
RUN_DIR=""
while [ $# -gt 0 ]; do
    case "$1" in
        --from) FROM_SET="${2-}"; shift 2 ;;
        --to) TO_SET="${2-}"; shift 2 ;;
        --keep) KEEP=1; shift ;;
        --no-rollback) ROLLBACK=0; shift ;;
        --fault) TO_SET="pal-noee-fault"; FAULT=1; shift ;;
        --run-dir) RUN_DIR="${2-}"; shift 2 ;;
        # Up to `set -euo`, which is where the header ends: the old three-sed chain deleted the
        # line its own quit guard looked for, so `--help` printed the whole script.
        -h | --help) sed -n '2,/^set -euo/{/^set -euo/q;p;}' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "usage: ./demo-b/run-swap.sh [--from SET] [--to SET] [--keep] [--no-rollback] [--run-dir DIR]" >&2; exit 2 ;;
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
if [ -n "$RUN_DIR" ]; then
    # The container name has to be unique per run and stable across a rerun, so it comes from
    # the directory's own number (`cake-swap-31`, `demo-capture-1` -> `tiago-swap-31`).
    # An existing record is refused rather than appended to: a run directory is evidence, and
    # two runs' rows in one file is a record that cannot be read back (met on 2026-11-20, when
    # a capture pointed at a directory an earlier attempt had already written).
    if [ -s "$RUN_DIR/record.jsonl" ]; then
        echo "ERROR: $RUN_DIR/record.jsonl already exists — pick a free number for --run-dir" >&2
        exit 2
    fi
    # The number is checked before the directory is made: `mkdir -p` first left a stray empty
    # `runs/foo` behind on a typo, and the next free-number scan then stepped over it.
    case "$(basename "$RUN_DIR")" in
        '' | *[!0-9]) echo "ERROR: --run-dir must end in a number (got $(basename "$RUN_DIR"))" >&2; exit 2 ;;
    esac
    mkdir -p "$RUN_DIR"
    RUN="$(cd "$RUN_DIR" && pwd)"
    N="${RUN##*-}"
else
    while [ -e "$HERE/../pal-findings/runs/cake-swap-$N" ]; do N=$((N + 1)); done
    RUN="$HERE/../pal-findings/runs/cake-swap-$N"
    mkdir -p "$RUN"
fi
CONTAINER="tiago-swap-$N"
VIEWER=""                       # set only by DEMO_GUI=1; cleanup removes it if it exists
CT_ROOT="/opt/demo/swap-$N"
SOCK="$CT_ROOT/admin.sock"
CONF="$CT_ROOT/resident.conf"
LOGS="$CT_ROOT/logs"
RECORD="$RUN/record.jsonl"
: > "$RECORD"

say() { printf '%s\n' "$*"; }

# One line per check, in the record, in the order the checks ran. `detail` is free text and is
# what criterion 3 reads: the record has to name the check that failed, not just fail.
# `at` is the row's own stamp (epoch seconds), so a reader can measure the run instead of
# guessing: `demo-b/capture/panel.py` draws its clock from these, and the first row is t0.
check() {
    local name="$1" ok="$2" detail="${3//\"/\'}"
    # `check` first, `at` last: the rows written before the panel existed lead with the key a
    # reader indexes on, and a grep anchored at `^{"check"` still works on both.
    printf '{"check":"%s","ok":%s,"detail":"%s","at":%s}\n' "$name" "$ok" "$detail" "$(date +%s.%3N)" >> "$RECORD"
    if [ "$ok" = true ]; then say "  ok   $name — $detail"; else say "  FAIL $name — $detail"; fi
}
# A **measurement**, not a check: a time is not pass/fail, and a record whose `ok` column
# carried it would either fail a run for being slow or hide a number behind a green tick.
# Same file, different key, so `grep '"ok":false'` (the verdict rule) can never see one.
measure() {
    local name="$1" detail="${2//\"/\'}"
    printf '{"measure":"%s","detail":"%s","at":%s}\n' "$name" "$detail" "$(date +%s.%3N)" >> "$RECORD"
    say "  ..   $name — $detail"
}
collect_logs() {
    # Staged, not redirected: `> file` truncates *before* `docker exec` runs, so a container that
    # died mid-run replaced a good `resident.out` with a zero-byte file and swallowed the failure
    # behind `|| true`. Copy in, then move over — a failed read leaves the earlier copy alone.
    for name in resident.out resident.err; do
        if docker exec "$CONTAINER" cat "$LOGS/$name" > "$RUN/$name.tmp" 2>/dev/null; then
            mv -f "$RUN/$name.tmp" "$RUN/$name"
        else
            rm -f "$RUN/$name.tmp"
        fi
    done
    export_evidence
}
# The helpers' verdict files and the per-slot supervisor logs, pulled out of the container.
# Called at exit (via `collect_logs`) AND as soon as a stack is up, so the panel can show what
# the children actually said while the run is still going — a live panel reading a tar that
# only appears at the end would show nothing for the interesting minute.
export_evidence() {
    docker exec "$CONTAINER" /bin/sh -c \
        "tar -C '$CT_ROOT' -cf - child/verdicts state-root/resources 2>/dev/null" \
        > "$RUN/slot-evidence.tar" 2>/dev/null || true
}
fail() { check verdict false "$*"; say "FAIL $*" >&2; collect_logs; exit 1; }
cleanup() {
    collect_logs
    # The viewer first: it shares this container's network namespace, so removing the subject
    # under it leaves an unreachable client that outlives the run.
    if [ -n "$VIEWER" ]; then docker rm -f "$VIEWER" >/dev/null 2>&1 || true; fi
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
# The visible layer. `DEMO_GUI=1` gives gazebo's *client* the host's X socket and cookie so it can
# draw on the desktop — the client lives in its own container (created below, once there is a
# world), which shares this container's network namespace and nothing else. So a viewer is not a
# slot and not even a process of the subject: it is never part of a Plan, the digests, the affected
# set and every criterion are exactly the headless ones, and the run container carries no X mount
# at all. Off by default — a capture wants it, a measurement does not.
GUI_ARGS=()
if [ "${DEMO_GUI:-0}" = 1 ]; then
    : "${DISPLAY:?DEMO_GUI=1 needs DISPLAY — run it from the desktop session}"
    GUI_ARGS+=(-v /tmp/.X11-unix:/tmp/.X11-unix --env "DISPLAY=$DISPLAY")
    # KWin on Wayland puts the cookie at $XDG_RUNTIME_DIR/xauth_XXXXXX, which is neither of the
    # paths X clients look at by default (bug-report-pal-tiago-pro-nav.md): mount it at the same
    # path and name it in XAUTHORITY. Without a cookie file the host's `xhost +SI:localuser:
    # $USER` grant is what authorises the container's client.
    if [ -n "${XAUTHORITY:-}" ] && [ -f "${XAUTHORITY:-}" ]; then
        GUI_ARGS+=(--env "XAUTHORITY=$XAUTHORITY" -v "$XAUTHORITY:$XAUTHORITY:ro")
    else
        say "  (no XAUTHORITY in the environment: relying on 'xhost +SI:localuser:\$USER')"
    fi
fi
# `GUI_ARGS` deliberately does *not* go here: the run is the subject, and it must be able to say
# that a headless run and a filmed run were the same deployment. The X socket, the cookie and the
# display belong to the viewer container, which is created later and shares only the network.
docker run -d --name "$CONTAINER" \
    -v "$CRATE:$CRATE:ro" \
    -v "$HERE/model_swap.py:/opt/demo/model_swap.py:ro" \
    -v "$HERE/spawner_step.py:/opt/demo/spawner_step.py:ro" \
    -v "$HERE/gated_launch.py:/opt/demo/gated_launch.py:ro" \
    -v "$HERE/world_probe.py:/opt/demo/world_probe.py:ro" \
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

# Criterion 4's other side, from `../pal-findings/BASELINE-relaunch-2026-10-29.md` (log
# clock, min-of-3, cold start → all controllers active): 4.5 s for the gripper, 3.0 s for
# no end effector. Read by the value the swap lands on, because that is the stack whose
# controllers the swap itself has to bring up, and quoting the other one would compare the
# swap against a cheaper boot than the one it replaces.
baseline_relaunch_seconds() {
    case "$1" in
        *gripper*) echo "4.5" ;;
        *) echo "3.0" ;;
    esac
}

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
# Every slot's generation, one line, comparable between two calls. A refusal is only
# proved to have moved nothing by reading this before and after, not by the absence of
# a complaint.
gens_now() {
    probe list-slots > /dev/null 2>&1 || true
    sed -nE 's/^slot .*generation=([0-9]+).* name=([^ ]+) .*/\2:\1/p' "$RUN/probe-list-slots.out" | sort | tr '\n' ' '
}
# The world witness, run in the container because it needs an rclpy participant and the
# simulation's own services. `$1` is `plant` or `check`; the state file it writes and
# reads lives in the container's deployment root, beside the resident's own state.
world_probe() {
    docker exec "$CONTAINER" bash -lc \
        "source /opt/ros/humble/setup.bash && WORLD_PROBE_STATE='$CT_ROOT/world-probe.state' \
         timeout 180 python3 /opt/demo/world_probe.py $1" 2>&1 || true
}
# The line of a helper's output that answers the question, for a record's `detail`.
probe_line() { printf '%s\n' "$1" | grep -E 'planted|survived|fail|moved' | tail -1; }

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
    local set="$1" label="$2" budget="${3:-420}" requested_at="${4:-}"
    local expected controllers at since
    expected="$(expected_controllers "$set")"
    # The verdict must be newer than the *request* that should have produced it. Defaulting to
    # "one second before this call" reads the previous generation's verdict as the answer: on
    # 2026-11-23 a revert was declared failed with `spawners refused — fail
    # missing=criterion_three_absent_controller`, a verdict only the *forward* (failed) apply can
    # write, because the reverted plan does not contain that controller at all (cake-swap-15).
    since="${requested_at:-$(( $(date +%s) - 1 ))}"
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
# The stack is up, so the helpers have said something: publish it now, not only at exit.
export_evidence

# The viewer, once there is a world to look at. `gzclient` is exec'd by `docker exec`, so it is
# the resident's sibling rather than its child: it holds no slot, no capsule and no grant, and
# stopping it is `docker rm`. Measured before it is relied on (D.1's check): a viewer that
# dies on the X cookie leaves the swap untouched, and the record says so either way.
if [ "${DEMO_GUI:-0}" = 1 ]; then
    say ""
    say "--- the viewer (gzclient in its own container: not a slot, and not in the resident's namespace)"
    # **The viewer is isolated on purpose.** It used to be `docker exec -d gzclient` inside the
    # run's own container, and that was measured to break the recovery: on 2026-11-23 three fault
    # runs in a row applied the revert (the engine answered COMPLETED, every affected slot reached
    # generation 3) and then produced **no helper verdict at all** for the full 420 s budget —
    # while the same fault run headless recovered in ~11 s (`cake-swap-17`). Whatever the
    # mechanism, an observer that changes the thing it observes is not a viewer, it is a
    # participant. So it gets its own container, sharing only the network namespace (which is what
    # the gz transport master needs) and nothing else: no slot, no capsule, no grant, no pid space.
    #
    # The model path is the other half of the fix, and it is why the GUI cannot simply inherit the
    # server's environment: gazebo resolves `model://tiago_pro_description/…` by looking for a
    # child of that name inside a `GAZEBO_MODEL_PATH` entry, and PAL's launch sets the entries to
    # the package share directories themselves (`…/share/tiago_pro_description`). The **parent**,
    # `…/share`, is what the client needs — without it the robot still appears, but as untextured
    # boxes, which is easy to read as "the world is empty". Measured 2026-11-20: same world, same
    # master, one environment variable apart.
    VIEWER="tiago-swap-$N-viewer"
    docker rm -f "$VIEWER" > /dev/null 2>&1 || true
    docker run -d --name "$VIEWER" \
        "${GUI_ARGS[@]}" \
        --network "container:$CONTAINER" \
        --env GAZEBO_MASTER_URI=http://127.0.0.1:11345 \
        --env GAZEBO_MODEL_PATH=/opt/ros/humble/share \
        "$IMAGE" bash -lc 'source /opt/ros/humble/setup.bash >/dev/null 2>&1; exec gzclient' \
        > "$RUN/viewer-run.txt" 2>&1 || true
    GUI_PID=""
    for _ in $(seq 1 150); do
        GUI_PID="$(docker exec "$VIEWER" pgrep -f gzclient 2>/dev/null | head -1 || true)"
        [ -n "$GUI_PID" ] && break
        sleep 0.2
    done
    measure viewer "gzclient pid ${GUI_PID:-none} in $VIEWER — a viewer container sharing the network namespace, never a slot"
    # The viewer is the slowest thing on screen by an order of magnitude: llvmpipe, software GL,
    # and a robot whose links are meshes. Measured 2026-11-20: 40 s after `gzclient` started it
    # was still painting an empty world, so a capture that swaps immediately films a screen with
    # no robot on it in either state. The hold costs nothing that is measured (the swap's clock
    # starts at the apply request) and is skipped entirely when there is no viewer.
    HOLD="${DEMO_GUI_HOLD_S:-20}"
    # Only with a viewer present: the block's own comment promises the hold is skipped without
    # one, and a gzclient that never started would otherwise cost 40 s per side for a picture
    # nobody is watching.
    if [ -n "$GUI_PID" ]; then
        say "    holding ${HOLD}s so the viewer can finish loading the robot (criterion clocks are unaffected)"
        sleep "$HOLD"
    fi
fi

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

# --- 1b. the world witness, planted before anything is swapped -------------------------
# Custody is the claim, so the demo has to show something *in the world* surviving the
# swap: a PID that never changed says the process is the same, and an object still
# standing where it was left says the world is. Static box, so the only thing that can
# move it is a world reset — which is the event this witness exists to catch.
say ""
say "--- the world witness: an object planted before the swap"
WORLD_PLANT="$(world_probe plant)"
check world-object-planted \
    "$(printf '%s\n' "$WORLD_PLANT" | grep -q '^world_probe: planted' && echo true || echo false)" \
    "$(probe_line "$WORLD_PLANT")"

# --- 1c. the engine's own refusal, before anything stops -------------------------------
# Module Manager's only check waits on *pre-existing* diagnostics, before a module starts;
# Cake judges a whole Plan and refuses one it cannot honour without starting anything. The
# candidate here is a Plan of the same slots built into a **different store root**: the fork
# resident stages a candidate's configuration from its own store, so a configuration it was
# never given is refused rather than composed (`FINDING-configuration-not-held.md`, and the
# staging patch in `cake/engine-fork/`). It is not an injected fault — the driver does not
# touch the resident between the two calls.
#
# What it says, measured on the host first and then here, is **`transaction_phase ABORTED`
# and nothing else**: the response names the phase and not the cause, and the flight ring
# carries `EVT_TXN_TRANSITION` (a state) rather than a typed refusal like `RequestRollback`'s
# `refusal_code`. That is a finding, not a defect of this demo (`FINDING-refusal-is-silent.md`),
# and the row says so instead of dressing the silence up as a named refusal.
# What still has to hold for the refusal to be worth showing: nothing moved.
say ""
say "--- the engine's refusal: a Plan whose configuration this resident never admitted"
docker exec "$CONTAINER" mkdir -p "$CT_ROOT/refused" || fail "could not create $CT_ROOT/refused"
docker exec "$CONTAINER" "$PLAN_BIN" build --out-dir "$CT_ROOT/refused" --set "$TO_SET" --gate-fixture-key \
    > "$RUN/refused-manifest.txt" 2>&1 \
    || fail "could not build the refused Plan (see refused-manifest.txt)"
REFUSED_PLAN="$(field "$RUN/refused-manifest.txt" plan_artifact)"
snapshot "$RUN/processes-refusal-before.txt"
GENS_REFUSAL_BEFORE="$(gens_now)"
PLAN_REFUSAL_BEFORE="$(probe get-active-plan > /dev/null 2>&1; field "$RUN/probe-get-active-plan.out" plan_digest)"
UUID_SEQ=$((UUID_SEQ + 1))
docker exec "$CONTAINER" "$PROBE" request "$SOCK" apply-plan \
    --uuid "$(printf 'f7%030x' "$UUID_SEQ")" --payload "$REFUSED_PLAN" \
    > "$RUN/probe-refusal-plan.out" 2>&1 || true
REFUSAL_PHASE="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$RUN/probe-refusal-plan.out")"
# The engine's own account of it, kept as evidence: the flight ring is the only place the
# resident says anything at all, and what it says is a *state*, not a cause (`EVT_TXN_TRANSITION`).
docker exec "$CONTAINER" "$PROBE" request "$SOCK" read-flight \
    --uuid "$(printf 'f7%030x' $((UUID_SEQ + 100)))" > "$RUN/refusal-flight.txt" 2>&1 || true
REFUSAL_EVENTS="$(grep -c 'event=0x0300' "$RUN/refusal-flight.txt" 2>/dev/null || true)"
check engine-refusal "$([ "$REFUSAL_PHASE" = ABORTED ] && echo true || echo false)" \
    "refused with nothing started: transaction_phase=${REFUSAL_PHASE:-none} — the engine reports the phase, not the cause ($REFUSAL_EVENTS plan/transaction events in refusal-flight.txt; see FINDING-refusal-is-silent.md)"
snapshot "$RUN/processes-refusal-after.txt"
GENS_REFUSAL_AFTER="$(gens_now)"
PLAN_REFUSAL_AFTER="$(probe get-active-plan > /dev/null 2>&1; field "$RUN/probe-get-active-plan.out" plan_digest)"
GZ_REFUSAL_AFTER="$(pid_of gzserver "$RUN/processes-refusal-after.txt")"
REFUSAL_MOVED=true
[ "$GENS_REFUSAL_AFTER" = "$GENS_REFUSAL_BEFORE" ] || REFUSAL_MOVED=false
[ "$PLAN_REFUSAL_AFTER" = "$PLAN_REFUSAL_BEFORE" ] || REFUSAL_MOVED=false
[ "$GZ_REFUSAL_AFTER" = "$GZ_A" ] || REFUSAL_MOVED=false
check refusal-nothing-moved "$REFUSAL_MOVED" \
    "generations=[$GENS_REFUSAL_AFTER] active plan unchanged=${PLAN_REFUSAL_AFTER:0:16}… gzserver pid $GZ_A -> $GZ_REFUSAL_AFTER"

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
    export_evidence
    # Criterion 4's end stamp, read **here** and not later: the verdict file is overwritten by
    # every later generation of this slot (the revert's own spawners write to the same path),
    # so a number read after the rollback block would be the revert's clock wearing the swap's
    # name. One read, at the instant the swap's stack came up.
    SWAP_VERDICT="$(verdict_of spawners)"
    SWAP_LAST_ACTIVATION="$(printf '%s' "$SWAP_VERDICT" | sed -nE 's/.*last_activation_at=([0-9]+(\.[0-9]+)?).*/\1/p')"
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
#
# **Retried, because the swap got fast.** A single shot passed while the new stack took ~25 s to
# come up, and failed once it took 19 s (cake-swap-23: `error_code=1`, one failure) — i.e. MoveIt
# was asked before its planning scene had settled, so the check was measuring its own timing
# rather than the model. Each attempt is bounded and the attempts are bounded; the record says
# which attempt answered.
PLAN_ATTEMPTS=3
PLAN_ATTEMPT_TIMEOUT_S=90
plan_ok=false
plan_attempt=0
for plan_attempt in $(seq 1 "$PLAN_ATTEMPTS"); do
    if docker exec "$CONTAINER" bash -lc \
        "source /opt/ros/humble/setup.bash && timeout $PLAN_ATTEMPT_TIMEOUT_S python3 /opt/demo/probe-plan-check.py arm_right_7_link arm_right" \
        > "$RUN/plan-check-$plan_attempt.txt" 2>&1; then
        plan_ok=true
        cp "$RUN/plan-check-$plan_attempt.txt" "$RUN/plan-check.txt"
        say "  attempt $plan_attempt answered: $(grep -c . "$RUN/plan-check.txt") lines, ik and plan both"
        break
    fi
    say "  attempt $plan_attempt failed: $(tail -1 "$RUN/plan-check-$plan_attempt.txt")"
    [ "$plan_attempt" -lt "$PLAN_ATTEMPTS" ] && sleep 10
done
if [ "$plan_ok" = true ]; then
    check plan-check true "$(grep -c . "$RUN/plan-check.txt") lines; ik and plan both answered on attempt $plan_attempt of $PLAN_ATTEMPTS"
else
    check plan-check false "$PLAN_ATTEMPTS attempt(s) failed: $(tail -2 "$RUN/plan-check.txt" | tr '\n' ' ')"
fi

fi

# --- 3b. the world, after the swap -----------------------------------------------------
say ""
say "--- the world after the swap: the object, and the swap's own clock"
if [ "$STACK_FAILED" -eq 0 ]; then
    WORLD_CHECK="$(world_probe check)"
    check world-object-survived \
        "$(printf '%s\n' "$WORLD_CHECK" | grep -q '^world_probe: survived' && echo true || echo false)" \
        "the box is where it was left, and the world process never moved: $(probe_line "$WORLD_CHECK") · gzserver $GZ_A -> $GZ_B"
fi
# **Criterion 4's own number.** One clock, one predicate: the request that started the
# transaction, to the ROS stamp of the last `Configured and activated` line — the same line
# the relaunch baseline reads (`../pal-findings/timing-report.py`). The rehearsal's 25–27 s
# is NOT this number: it is a shell script whose sleeps and CLI calls the composition layer
# does not pay, and quoting it as a Cake transaction is the one thing
# `TIMING-swap-vs-relaunch.md` asked us not to do. Recorded as a `measure`, not a check: a
# time is not pass/fail, and a slow swap is not a failed swap.
LAST_ACTIVATION="${SWAP_LAST_ACTIVATION:-}"
BASELINE_RELAUNCH_S="$(baseline_relaunch_seconds "$TO_SET")"
T0_S="$(awk -v n="$T0" 'BEGIN{printf "%.3f", n/1000000000}')"
SWAP_S="$(awk -v a="$T0_S" -v b="${LAST_ACTIVATION:-0}" 'BEGIN{ if (b>a) printf "%.1f", b-a; else print "" }')"
if [ -n "$SWAP_S" ]; then
    measure criterion-4-clock \
        "apply request -> last 'Configured and activated' = ${SWAP_S} s; the baseline's relaunch on the same line = ${BASELINE_RELAUNCH_S} s (pal-findings/TIMING-swap-vs-relaunch.md) · spawners said: ${SWAP_VERDICT:-none}"
else
    measure criterion-4-clock \
        "unmeasured: the spawners verdict carried no ROS stamp (${SWAP_VERDICT:-none}) — the clock is stated, not invented"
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
    REVERT_AT="$(date +%s)"
    probe apply-plan --payload "$PLAN_A" > /dev/null || fail "the revert apply did not answer ok"
    REVERT_PHASE="$(sed -nE 's/^transaction_phase (.*)$/\1/p' "$RUN/probe-apply-plan.out")"
    [ "$REVERT_PHASE" = COMPLETED ] || fail "the revert did not commit: phase='${REVERT_PHASE:-none}'"
    # What the resident and the step actually hold after the revert, recorded *before* the
    # verdict on it: a revert that did not recreate the slot and a revert whose step ran is a
    # difference the driver has to be able to see (two fault runs could not tell the two apart from
    # their records alone — W6 in `demo-b/FINDING-swap-clock-2026-11-19.md`).
    say "  after the revert: gens=[$(gens_now)] spawners verdict='$(verdict_of spawners)'"
    if STACK_MSG="$(wait_stack "$FROM_SET" revert 420 "$REVERT_AT")"; then
        recovered="apply-previous-plan"
        check revert-apply true "the previous Plan applied as a forward transaction (COMPLETED): $STACK_MSG"
    else
        # The process table at the moment of failure is the only evidence that says *why* a
        # recovery stalled — a verdict file can only report that nothing wrote one.
        snapshot "$RUN/processes-revert-failed.txt"
        fail "the revert applied but the stack did not recover: $STACK_MSG"
    fi
    GZ_C="$(snapshot "$RUN/processes-C.txt"; pid_of gzserver "$RUN/processes-C.txt")"
    DESC_C="$(wait_description gripper_right_grasping_link 1 180 || true)"
    check reverted "$([ "${DESC_C%%:*}" = present ] && echo true || echo false)" \
        "$FROM_SET is active again via $recovered: gripper link back ($DESC_C), gzserver pid $GZ_C (was $GZ_A)"
    check verdict false "$FAILED check(s) failed; $FROM_SET restored via $recovered — the record names them above"
fi

# --- 4. shutdown, and what survived ---------------------------------------------------
# The same hold again, on the other side of the swap: a capture that cuts here shows the world
# with the new end effector, which is the half of the claim a viewer has to see with their own
# eyes. Gated on the viewer, so a headless run stays byte-identical to what it was before D.1.
if [ "${DEMO_GUI:-0}" = 1 ]; then
    HOLD="${DEMO_GUI_HOLD_S:-20}"
    if [ -n "$GUI_PID" ]; then
        say ""
        say "--- holding ${HOLD}s on the swapped world (the viewer has to show it, not just the record)"
        sleep "$HOLD"
    fi
fi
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
