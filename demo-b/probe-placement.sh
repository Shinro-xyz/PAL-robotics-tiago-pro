#!/usr/bin/env bash
# O.4 — can the resident hold real ROS children inside the PAL container?
#
# This is the first contact between the demo and the container, and it is deliberately
# three slots and not eight: `gz` (gzserver only), `rsp` (the first provider) and a
# witness that is not a ROS process at all. If this fails, the failure names one of three
# things instead of one of eight.
#
# What it answers, in the order it has to be answered:
#
#   1. **Do the binaries execute here at all?** They were built on this host (glibc 2.43)
#      and the image is Ubuntu 22.04 (glibc 2.35). `objdump` says neither needs a symbol
#      above GLIBC_2.34, so the answer should be yes — but the ledger's standing note 5
#      says to confirm it rather than read it into other failures, so it is the first
#      assertion and a mismatch exits 3 (blocked), not 1 (failed).
#   2. **Can a module's child be a real `ros2 launch`?** The supervisor's children are
#      direct forks of the resident, so this is where "the resident must run inside the
#      container" stops being an assumption (G0 decision 2).
#   3. **Does the ROS environment wrapper work?** Every slot's child is `child/ros-env.sh`
#      (`src/ros.rs`): the module `execve`s with nothing inherited, so without the wrapper
#      `ros2` starts and dies importing `ament_index_python`. The proof is `rsp` publishing
#      a description, because nothing else can make it do that.
#   4. **Does a clean shutdown leave nothing behind?** The rehearsal's stop timing was
#      measured through `pkill`; here the engine quiesces each slot, the module SIGTERMs and
#      reaps its child, and the container is asked afterwards what survived.
#
# # Where the deployment lives, and why it is built inside the container
#
# The resident refuses a store it does not own ("store root … is not owned by the running
# user" — measured, run 3). A store built on the host belongs to the host user; the
# container runs as root. Rather than loosen the check or `chown` the host tree, the
# deployment is built **inside** the container, which is also how the demo will really be
# deployed: the host supplies the binaries and collects the evidence, nothing else.
#
# A slot's configuration carries absolute paths, so its digest is deployment-local
# (`src/config.rs`); building in-container means the two Plans of a swap must be built into
# one container root, which this probe does and N.4 will.
#
# usage: ./demo-b/probe-placement.sh [--keep] [--image IMAGE]
#
#   --keep    leave the container running for inspection (it is removed otherwise)
#
# Evidence -> ../pal-findings/runs/placement-<N>/: manifests, the resident's own log, probe
# outputs, the process table before and after, and verdict.txt.
#
# Exit codes: 0 every property held · 1 a property failed · 3 blocked by an environment
# fact named in the output.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$HERE/cake"
IMAGE="${PLACEMENT_IMAGE:-palrobotics/public-simulation-humble-public:latest}"
KEEP=0
while [ $# -gt 0 ]; do
    case "$1" in
        --keep) KEEP=1; shift ;;
        --image) IMAGE="${2-}"; shift 2 ;;
        -h | --help) sed -n '2,42p' "${BASH_SOURCE[0]}"; exit 0 ;;
        *) echo "usage: ./demo-b/probe-placement.sh [--keep] [--image IMAGE]" >&2; exit 1 ;;
    esac
done

PLAN_BIN="$CRATE/target/debug/tiago-plan"
RESIDENT="$CRATE/bin/plan-resident-fork"
PROBE="$CRATE/bin/admin-probe"
for required in "$PLAN_BIN" "$RESIDENT" "$PROBE"; do
    [ -x "$required" ] || { echo "ERROR: $required is missing — run ./generate.sh && cargo build --offline" >&2; exit 1; }
done

N=1
while [ -e "$HERE/../pal-findings/runs/placement-$N" ]; do N=$((N + 1)); done
RUN="$HERE/../pal-findings/runs/placement-$N"
mkdir -p "$RUN"
CONTAINER="tiago-placement-$N"
CT_ROOT="/opt/demo/probe-$N"
SOCK="$CT_ROOT/admin.sock"
CONF="$CT_ROOT/resident.conf"
LOGS="$CT_ROOT/logs"

# The link that exists only when the gripper is fitted — the same marker the slot table
# carries (`src/pal.rs::EE_MARKER`), asserted here against a real URDF.
EE_MARKER="gripper_right_grasping_link"

VERDICTS="$RUN/verdict.txt"
: > "$VERDICTS"
say() { printf '%s\n' "$*"; }
verdict() { printf '%s %s\n' "$1" "$2" | tee -a "$VERDICTS"; }
fail() { printf 'FAIL %s\n' "$*" | tee -a "$VERDICTS" >&2; collect_logs; exit 1; }
blocked() { printf 'BLOCKED %s\n' "$*" | tee -a "$VERDICTS" >&2; exit 3; }
field() { sed -nE "s/^$2 (.*)$/\1/p" "$1"; }

# The resident writes its own log inside the container; this brings it out for the record.
collect_logs() {
    for name in resident.out resident.err; do
        docker exec "$CONTAINER" cat "$LOGS/$name" > "$RUN/$name" 2>/dev/null || true
    done
    docker exec "$CONTAINER" cat "$CONF" > "$RUN/resident.conf" 2>/dev/null || true
}
cleanup() {
    collect_logs
    if [ "$KEEP" -eq 0 ]; then
        docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
    else
        say "container kept: $CONTAINER (deployment inside it at $CT_ROOT)"
    fi
}
trap cleanup EXIT

say "=== placement probe $N  ($RUN)"
say "image:  $IMAGE"
say "deploy: $CT_ROOT (inside the container)"

# --- 0. the container, with the crate mounted read-only for the binaries -------
say ""
say "--- starting the container"
# The keep-alive is `tail -f /dev/null` and not `sleep infinity` on purpose: the witness
# slot's own child *is* `sleep infinity`, and the process table is one of this probe's
# instruments, so the container's own process must not be mistakable for a slot's child.
docker run -d --name "$CONTAINER" -v "$CRATE:$CRATE:ro" "$IMAGE" tail -f /dev/null > "$RUN/docker-run.txt" \
    || fail "docker could not start $CONTAINER (see $RUN/docker-run.txt)"
sleep 1
docker inspect -f '{{.State.Running}}' "$CONTAINER" | grep -qx true || fail "the container is not running"

# --- 1. do the binaries execute here? (glibc, first) -------------------------
say ""
say "--- do the demo's binaries execute in this image?"
set +e
EXEC_OUT="$(docker exec "$CONTAINER" "$RESIDENT" 2>&1 | head -5)"
EXEC_RC=$?
set -e
printf '%s\n' "$EXEC_OUT" > "$RUN/resident-exec.txt"
if printf '%s' "$EXEC_OUT" | grep -q "GLIBC_"; then
    blocked "the resident needs a newer glibc than the image has: $(printf '%s' "$EXEC_OUT" | head -1)"
fi
if printf '%s' "$EXEC_OUT" | grep -qiE "not found|cannot execute"; then
    blocked "the resident could not be executed: $(printf '%s' "$EXEC_OUT" | head -1)"
fi
set +e
PLAN_OUT="$(docker exec "$CONTAINER" "$PLAN_BIN" --help 2>&1 | head -3)"
set -e
printf '%s\n' "$PLAN_OUT" > "$RUN/plan-exec.txt"
printf '%s' "$PLAN_OUT" | grep -q "GLIBC_" && blocked "tiago-plan needs a newer glibc than the image has"
verdict exec "resident+tiago-plan-run (resident rc=$EXEC_RC on a no-arguments invocation)"
say "resident answered: $(printf '%s' "$EXEC_OUT" | head -1)"

# --- 2. build the deployment inside the container ---------------------------
say ""
say "--- building pal-probe inside the container"
docker exec "$CONTAINER" "$PLAN_BIN" build --out-dir "$CT_ROOT" --set pal-probe --gate-fixture-key \
    > "$RUN/manifest-pal-probe.txt" || fail "tiago-plan could not build pal-probe inside the container"
PLAN="$(field "$RUN/manifest-pal-probe.txt" plan_artifact)"
STORE_ROOT="$(field "$RUN/manifest-pal-probe.txt" store_root)"
PUBLIC_KEY="$(field "$RUN/manifest-pal-probe.txt" public_key)"
[ -n "$PLAN" ] && [ -n "$STORE_ROOT" ] || fail "the manifest named no plan artifact or store root"
case "$PLAN" in "$CT_ROOT"*) : ;; *) fail "the plan artifact is not inside the container deployment: $PLAN" ;; esac
verdict built "pal-probe $(field "$RUN/manifest-pal-probe.txt" plan_digest | cut -c1-16)… in-container"
[ "$(grep -c '^slot\..*\.uuid ' "$RUN/manifest-pal-probe.txt")" -eq 3 ] || fail "the probe plan is not three slots"

# The configuration names only container paths, and is written through the container's own
# stdin so the file it reads is the file this probe wrote.
{
    echo "store_root = $STORE_ROOT"
    echo "admin_socket_path = $SOCK"
    echo "admin_socket_group = root"
    echo "admin_socket_mode = 0660"
    echo "admin_max_connections = 4"
    echo "signature_policy = require"
    echo "trusted_keys = $PUBLIC_KEY"
    echo "flight_ring_capacity = 64"
    echo "target_profile = lekiwi-mvp"
    echo "plan_artifact = $PLAN"
} > "$RUN/resident.conf"
docker exec -i "$CONTAINER" /bin/sh -c "mkdir -p '$LOGS' && cat > '$CONF'" < "$RUN/resident.conf" \
    || fail "could not write the resident's configuration into the container"

# --- 3. the resident, holding three slots -----------------------------------
say ""
say "--- starting the resident (3 slots: gz, rsp, witness)"
# `exec` so the container's process is the resident itself: a shell in front of it would
# receive the signals instead.
docker exec -d "$CONTAINER" /bin/sh -c \
    "exec '$RESIDENT' --config '$CONF' > '$LOGS/resident.out' 2> '$LOGS/resident.err'"
ready=0
for _ in $(seq 1 900); do
    docker exec "$CONTAINER" cat "$LOGS/resident.out" > "$RUN/resident.out" 2>/dev/null || true
    if grep -q ': ready pid=' "$RUN/resident.out" 2>/dev/null; then ready=1; break; fi
    docker exec "$CONTAINER" cat "$LOGS/resident.err" > "$RUN/resident.err" 2>/dev/null || true
    if grep -qi 'refused\|not owned' "$RUN/resident.err" 2>/dev/null; then break; fi
    sleep 0.2
done
if [ "$ready" -ne 1 ]; then
    cat "$RUN/resident.out" "$RUN/resident.err" >&2
    fail "the resident did not become ready inside the container"
fi
grep -q ': plan active ' "$RUN/resident.out" || fail "the resident printed no plan-active record"
verdict admitted "plan-active-under-require $(grep ': plan active ' "$RUN/resident.out" | head -1 | sed 's/.*slots=/slots=/')"

UUID_SEQ=0
probe() {
    local op="$1"; shift
    UUID_SEQ=$((UUID_SEQ + 1))
    local uuid
    uuid="$(printf 'd7%030x' "$UUID_SEQ")"
    docker exec "$CONTAINER" "$PROBE" request "$SOCK" "$op" --uuid "$uuid" "$@" > "$RUN/probe-$op.out" 2>&1 || {
        cat "$RUN/probe-$op.out" >&2
        fail "the probe could not ask $op inside the container"
    }
    grep -qx 'status ok' "$RUN/probe-$op.out" || { cat "$RUN/probe-$op.out" >&2; fail "$op did not answer status ok"; }
    cat "$RUN/probe-$op.out"
}

# --- 4. the children are real ROS processes, started through the wrapper -----
say ""
say "--- the child process table"
probe list-slots > /dev/null
# A row is `slot capsule=… config=… generation=N instance=N name=<name> state=<STATE> uuid=…`
# with the keys sorted inside the line, so every field is read by name. The state is spelled
# in upper case on this surface, and `name=<x>` is followed by exactly one space — which is
# why the pattern is `.*state=` and not `.* state=`.
sed -nE 's/^slot .*generation=([0-9]+).* name=([^ ]+) .*state=([^ ]+) .*$/slot \2 generation=\1 state=\3/p' \
    "$RUN/probe-list-slots.out" | tee "$RUN/slots.txt"
[ "$(grep -c '^slot ' "$RUN/slots.txt")" -eq 3 ] || fail "list-slots did not name three slots"
grep -q 'state=ACTIVE' "$RUN/slots.txt" || fail "no slot reached ACTIVE"

# A snapshot of every process's argv inside the container. `/proc` rather than `ps` so the
# probe does not depend on procps being installed, and every byte of a cmdline so a launch
# argument is visible.
snapshot_processes() {
    docker exec "$CONTAINER" /bin/sh -c \
        'for p in /proc/[0-9]*; do tr "\0" " " < "$p/cmdline" 2>/dev/null; echo; done' \
        > "$1" || true
}
# Something a launch tree starts appears after the launch does, so every process assertion is
# a wait with a deadline rather than an instant check — gzserver in particular is a child of
# `pal_gazebo.launch.py`, not of the module.
wait_for_process() {
    local pattern="$1"
    local seconds="$2"
    local at=$((SECONDS + seconds))
    while [ "$SECONDS" -lt "$at" ]; do
        if grep -q "$pattern" "$RUN/processes-before.txt"; then return 0; fi
        sleep 0.5
        snapshot_processes "$RUN/processes-before.txt"
    done
    return 1
}

snapshot_processes "$RUN/processes-before.txt"
# The wrapper `exec`s, so it is *not* in the table afterwards — that is the property that keeps
# it from being a third process. What proves it ran is the command it became: `ros2` is a
# Python script that cannot import `ament_index_python` without the environment the wrapper
# sourced.
for wanted in "ros2 launch pal_gazebo_worlds" "ros2 launch tiago_pro_description" "sleep infinity"; do
    wait_for_process "$wanted" 60 \
        || { grep -v '^$' "$RUN/processes-before.txt" | head -20 >&2; fail "no '$wanted' process inside the container"; }
    verdict child "running-$wanted"
done
wait_for_process "gzserver" 120 \
    || { grep -v '^$' "$RUN/processes-before.txt" | head -20 >&2; fail "gzserver never appeared: the gz slot's launch did not get that far"; }
verdict child "running-gzserver"
wait_for_process "robot_state_publisher" 120 \
    || fail "robot_state_publisher never appeared: the rsp slot's launch did not get that far"
verdict child "running-robot_state_publisher"

# The wrapper's own failure mode, pinned: `set -u` here made every ROS child die at line 8 of
# PAL's setup script while the slot still read ACTIVE (measured 18 Nov, run 5/6).
if docker exec "$CONTAINER" /bin/sh -c \
    "grep -l 'unbound variable' /opt/demo/probe-$N/state-root/resources/*/supervisor-log/*.log" > /dev/null 2>&1; then
    fail "a slot's log carries 'unbound variable': the ROS environment wrapper is failing at its source line"
fi
verdict wrapper "ros-environment-sourced-without-error"

# --- 5. the description is the target's, which only a working rsp can make so -----
#
# Asked through the node's **parameter**, not through the topic. Two measured reasons:
# `ros2 topic echo` needs `--no-daemon` here and then still receives nothing within 40 s
# (the publisher latches one message with depth 1; a late joiner's QoS is the subtlety, and
# this probe is not the place to argue with it), while `ros2 param get` answers immediately
# and needs no daemon. The daemon itself is a trap worth naming: without `--no-daemon` every
# `ros2` verb in this container dies with `xmlrpc.client.Fault: !rclpy.ok()`.
say ""
say "--- the description, from the running rsp"
DESC="$RUN/description.txt"
set +e
docker exec "$CONTAINER" bash -lc \
    'source /opt/ros/humble/setup.bash && timeout 60 ros2 param get --no-daemon /robot_state_publisher robot_description' \
    > "$DESC" 2>&1
DESC_RC=$?
set -e
if [ "$DESC_RC" -ne 0 ] || ! grep -q '<robot' "$DESC"; then
    head -20 "$DESC" >&2
    fail "the rsp slot answered no description (rc=$DESC_RC)"
fi
if grep -q "$EE_MARKER" "$DESC"; then
    verdict description "carries-$EE_MARKER (the target end effector's own link)"
else
    fail "the description is published but does not carry $EE_MARKER: the rsp slot is running for a different end effector"
fi
say "description: $(grep -o 'xacro from [^ ]*' "$DESC" | head -1), $(wc -c < "$DESC") bytes"

# --- 6. clean shutdown, and what survived it --------------------------------
say ""
say "--- clean shutdown"
probe request-clean-shutdown > /dev/null
gone=0
for _ in $(seq 1 300); do
    if ! docker exec "$CONTAINER" pgrep -f plan-resident-fork > /dev/null 2>&1; then gone=1; break; fi
    sleep 0.1
done
[ "$gone" -eq 1 ] || fail "the resident did not exit after a clean-shutdown request"
if docker exec "$CONTAINER" test -e "$SOCK"; then fail "the admin socket survived shutdown"; fi
verdict shutdown "resident-exited socket-removed"

collect_logs
docker exec "$CONTAINER" /bin/sh -c 'for p in /proc/[0-9]*; do tr "\0" " " < "$p/cmdline" 2>/dev/null; echo; done' \
    > "$RUN/processes-after.txt" || true
ORPHANS=0
for wanted in gzserver robot_state_publisher ros-env.sh spawn_entity; do
    if grep -q "$wanted" "$RUN/processes-after.txt"; then
        say "  survivor: $(grep "$wanted" "$RUN/processes-after.txt" | head -2)"
        ORPHANS=$((ORPHANS + 1))
    fi
done
[ "$ORPHANS" -eq 0 ] || fail "$ORPHANS kind(s) of process outlived the resident (see processes-after.txt)"
[ "$(grep -c ': stopped$' "$RUN/resident.out")" -ge 1 ] || fail "the resident printed no stopped line"
verdict teardown "no-orphans stopped-line"

say ""
say "==== verdict ===="
cat "$VERDICTS"
say ""
say "placement held ($RUN)"
