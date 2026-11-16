#!/usr/bin/env bash
# Demo B rehearsal: swap the end effector in a running simulation, by hand.
#
# This is the sequence a Cake transaction would perform, with a shell script
# standing in for the composition layer. It exists to find out what breaks and
# to produce the numbers criteria 1-4 need -- not to be the demo.
#
# What is kept, on purpose (criterion 1's witnesses):
#   gzserver (world + physics + controller_manager), twist_mux, twist_marker,
#   joystick_relay, add_analyzer. Their PIDs are recorded before and after.
#
# What is stopped and restarted with the new value:
#   robot_state_publisher, the controller spawners, move_group, play_motion2,
#   gripper_grasper. The Gazebo entity is deleted and respawned in place, so
#   gzserver keeps its PID (measured 28 Oct).
#
# usage: ./test-swap.sh <to_ee> <tag> [domain]
# env:   FROM_EE (default pal-pro-gripper)  IMAGE
# Evidence -> runs/<tag>/: meta.txt, before/, after/, logs/
set +u

TO="${1:?usage: test-swap.sh <to_ee> <tag> [domain]}"
TAG="${2:?usage: test-swap.sh <to_ee> <tag> [domain]}"
DOMAIN="${3:-60}"
FROM="${FROM_EE:-pal-pro-gripper}"

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IMAGE="${IMAGE:-palrobotics/public-simulation-humble-public}"
CTR_PATH=/home/user/exchange/pal-findings
OUT="$CTR_PATH/runs/$TAG"

case "$TO" in
    no-end-effector) EE_LINK=arm_right_7_link; EXPECT=5 ;;
    *)               EE_LINK=gripper_right_grasping_link; EXPECT=7 ;;
esac
case "$FROM" in
    no-end-effector) BEFORE_LINK=arm_right_7_link ;;
    *)               BEFORE_LINK=gripper_right_grasping_link ;;
esac

# ---------------------------------------------------------------- host -> container
if [ ! -f /opt/ros/humble/setup.bash ]; then
    command -v docker >/dev/null 2>&1 || { echo "ERROR: no ROS 2 and no docker" >&2; exit 1; }
    name="pal_swap_$(printf '%s' "$TAG" | tr -c 'A-Za-z0-9_.-' '_')"
    docker rm -f "$name" >/dev/null 2>&1 || true
    echo ">>> swap $FROM -> $TO   ($TAG)"
    exec docker run --rm --name "$name" \
        -v "$HERE:$CTR_PATH" -w "$CTR_PATH" \
        -e FROM_EE="$FROM" \
        "$IMAGE" bash "$CTR_PATH/$(basename "${BASH_SOURCE[0]}")" "$TO" "$TAG" "$DOMAIN"
fi

# ---------------------------------------------------------------- inside container
source /opt/ros/humble/setup.bash
export ROS_DOMAIN_ID="$DOMAIN"
export RCUTILS_LOGGING_BUFFERED_STREAM=1
export RCUTILS_COLORIZED_OUTPUT=0

rm -rf "$OUT"; mkdir -p "$OUT/before" "$OUT/after" "$OUT/logs" || exit 1
# Two clocks on purpose: the trace is for a human (UTC), stamps.txt is for
# `swap-timing.py` (whole seconds with fractions, so a stage boundary is exact
# rather than rounded down to the second).
say () {
    local msg="$*"
    echo "[$(date -u +%H:%M:%S)] $msg" | tee -a "$OUT/logs/trace.txt"
    printf '%s %s\n' "$msg" "$(date -u +%s.%N)" >> "$OUT/logs/stamps.txt"
}
pids () { pgrep -f "$1" | tr '\n' ' '; }

{
    echo "### swap rehearsal $FROM -> $TO tag=$TAG domain=$DOMAIN"
    echo "date=$(date -u +%FT%TZ)"
    echo "image=$(grep -m1 PRETTY_NAME /etc/os-release | cut -d= -f2-)"
    echo "from_ee=$FROM"
    echo "to_ee=$TO"
} > "$OUT/meta.txt"

# ---- stage 1: the robot as it is ----------------------------------------
say "starting the full stack with $FROM"
setsid ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py \
    world_name:=empty is_public_sim:=True navigation:=False rviz:=False gzclient:=False \
    moveit:=True tuck_arm:=False \
    end_effector_right:="$FROM" end_effector_left:="$FROM" \
    > "$OUT/logs/full-launch.log" 2>&1 &
LPID=$!
T0=$(date +%s)
for _ in $(seq 1 30); do
    C=$(timeout 6 ros2 control list_controllers 2>/dev/null | grep -c active)
    [ "${C:-0}" -ge 5 ] && break
    sleep 2
done
BEFORE_SECONDS=$(( $(date +%s) - T0 ))
say "stack up after ${BEFORE_SECONDS}s (${C:-0} controllers active)"

say "before: plan check on the $FROM link"
timeout 90 python3 "$CTR_PATH/probe-plan-check.py" "$BEFORE_LINK" arm_right > "$OUT/before/plan.txt" 2>&1
ros2 control list_controllers > "$OUT/before/controllers.txt" 2>&1
timeout 20 ros2 node list > "$OUT/before/nodes.txt" 2>&1
{
    echo "gzserver=$(pids gzserver)"
    echo "robot_state_publisher=$(pids robot_state_publisher)"
    echo "move_group=$(pids move_group)"
    echo "play_motion2=$(pids play_motion2)"
    echo "twist_mux=$(pids twist_mux)"
    echo "twist_marker=$(pids twist_marker)"
    echo "joystick_relay=$(pids joystick_relay)"
    echo "add_analyzer=$(pids add_analyzer)"
    echo "gripper_grasper=$(pids gripper_grasper)"
} > "$OUT/before/pids.txt"
cat "$OUT/before/pids.txt" | tee -a "$OUT/logs/trace.txt"

# ---- stage 2: quiesce the affected set (gzserver stays) ------------------
SWAP_T0=$(date +%s)
say "stopping the affected set (rsp, move_group, play_motion2, grasper)"
pkill -f "robot_state_publisher" ; sleep 1
pkill -f "move_group" ; sleep 1
pkill -f "play_motion2" ; sleep 1
pkill -f "gripper_grasper" ; sleep 2
say "survivors after stop: gzserver=$(pids gzserver) twist_mux=$(pids twist_mux)"

# The one-shots from the first launch have to be cleared or they will respawn
# the old model: the launch tree holds spawn_entity/add_ground as finished steps.
say "deleting the gazebo entity"
timeout 20 ros2 service call /delete_entity gazebo_msgs/srv/DeleteEntity "{name: 'tiago-pro'}" \
    > "$OUT/logs/delete-entity.txt" 2>&1
timeout 10 ros2 service call /get_world_properties gazebo_msgs/srv/GetWorldProperties "{}" \
    > "$OUT/logs/world-after-delete.txt" 2>&1

# ---- stage 3: bring up the new value ------------------------------------
say "robot_state_publisher with $TO"
setsid ros2 launch tiago_pro_description robot_state_publisher.launch.py \
    end_effector_right:="$TO" end_effector_left:="$TO" use_sim_time:=True \
    > "$OUT/logs/rsp.log" 2>&1 &
RSP_PID=$!
sleep 5

say "spawning the new model from /robot_description"
timeout 90 ros2 launch tiago_pro_gazebo robot_spawn.launch.py > "$OUT/logs/spawn.log" 2>&1
say "spawn rc=$?"

say "controller spawners with $TO"
# Readiness, not exit, and not a CLI poll. Two reasons:
#
# 1. This launch never returns: it also starts a `twist_relay` that dies with
#    "Wrong input topic: /mobile_base_controller/cmd_vel" and is restarted
#    forever, so the process outlives the work (measured 29 Oct: rc=124 after a
#    120 s timeout in both directions, with every controller already active).
#    Waiting on the process cost the rehearsal 240 s of clock it did not spend,
#    and made "the swap took 144 s" a statement about this script.
# 2. Readiness is read from the spawner lines themselves -- the same line and the
#    same stamp `timing-report.py` uses for the relaunch baseline, so the two
#    sides of criterion 4 are measured with one instrument. A `ros2 control
#    list_controllers` poll was tried first and is not what is kept: it adds a
#    DDS participant every 2 s while `controller_manager` is being recreated by
#    the model respawn. The first run with it lost torso_controller to the stall
#    described in TIMING-swap-vs-relaunch.md -- and a later run without any
#    polling (runs/rswap-2) lost arm_right_controller the same way, so the poll
#    is not the cause of the stall, only one more thing inside that window.
setsid ros2 launch tiago_pro_controller_configuration default_controllers.launch.py \
    end_effector_right:="$TO" end_effector_left:="$TO" use_sim_time:=True \
    > "$OUT/logs/spawners.log" 2>&1 &
SP_PID=$!
SPAWN_T0=$(date -u +%s.%N)
GOT=0
for _ in $(seq 1 240); do
    GOT=$(grep -c "Configured and activated" "$OUT/logs/spawners.log" 2>/dev/null || true)
    [ "${GOT:-0}" -ge "$EXPECT" ] && break
    sleep 0.5
done
SPAWNERS_SECONDS=$(awk -v a="$(date -u +%s.%N)" -v b="$SPAWN_T0" 'BEGIN{printf "%.1f", a-b}')
say "spawners: ${GOT:-0}/$EXPECT activated after ${SPAWNERS_SECONDS}s (launch still up: PID $SP_PID)"

say "move_group with $TO"
setsid ros2 launch tiago_pro_moveit_config move_group.launch.py \
    end_effector_right:="$TO" end_effector_left:="$TO" use_sim_time:=True \
    > "$OUT/logs/move_group.log" 2>&1 &
MG_PID=$!

say "play_motion2 with $TO"
setsid ros2 launch tiago_pro_bringup tiago_pro_play_motion2.launch.py \
    end_effector_right:="$TO" end_effector_left:="$TO" use_sim_time:=True \
    > "$OUT/logs/play_motion2.log" 2>&1 &
PM_PID=$!

say "waiting for the after-state"
T1=$(date +%s); AFTER=never
for _ in $(seq 1 30); do
    C=$(timeout 6 ros2 control list_controllers 2>/dev/null | grep -c active)
    N=$(timeout 6 ros2 node list 2>/dev/null | grep -c '^/move_group$')
    if [ "${C:-0}" -ge "$EXPECT" ] && [ "${N:-0}" -ge 1 ]; then AFTER=$(( $(date +%s) - T1 )); break; fi
    sleep 2
done
say "after-state reached: $AFTER s (${C:-0} controllers)"
SWAP_SECONDS=$(( $(date +%s) - SWAP_T0 ))

timeout 90 python3 "$CTR_PATH/probe-plan-check.py" "$EE_LINK" arm_right > "$OUT/after/plan.txt" 2>&1
PLAN_RC=$?
ros2 control list_controllers > "$OUT/after/controllers.txt" 2>&1
timeout 20 ros2 node list > "$OUT/after/nodes.txt" 2>&1
timeout -s INT 8 ros2 run tf2_ros tf2_echo base_footprint "$EE_LINK" > "$OUT/after/tf_ee.txt" 2>&1
{
    echo "gzserver=$(pids gzserver)"
    echo "robot_state_publisher=$(pids robot_state_publisher)"
    echo "move_group=$(pids move_group)"
    echo "play_motion2=$(pids play_motion2)"
    echo "twist_mux=$(pids twist_mux)"
    echo "twist_marker=$(pids twist_marker)"
    echo "joystick_relay=$(pids joystick_relay)"
    echo "add_analyzer=$(pids add_analyzer)"
    echo "gripper_grasper=$(pids gripper_grasper)"
} > "$OUT/after/pids.txt"
cat "$OUT/after/pids.txt" | tee -a "$OUT/logs/trace.txt"

# ---- stage 4: stop everything -------------------------------------------
say "shutting down"
for p in "$MG_PID" "$PM_PID" "$RSP_PID" "$SP_PID"; do kill -INT -"$p" 2>/dev/null; done
kill -INT -"$LPID" 2>/dev/null
sleep 8
pkill -f gzserver 2>/dev/null

{
    echo "before_stack_seconds=$BEFORE_SECONDS"
    echo "spawners_ready_seconds=$SPAWNERS_SECONDS"
    echo "swap_seconds=$SWAP_SECONDS"
    echo "after_ready_seconds=$AFTER"
    echo "expected_controllers_after=$EXPECT"
    echo "plan_check_rc=$PLAN_RC"
    echo "controllers_active_after=$(sed 's/\x1b\[[0-9;]*m//g' "$OUT/after/controllers.txt" | grep -c active)"
    echo "controllers_active_before=$(sed 's/\x1b\[[0-9;]*m//g' "$OUT/before/controllers.txt" | grep -c active)"
} >> "$OUT/meta.txt"

echo
echo "--- $TAG : $FROM -> $TO -------------------------------------------"
echo "before: $(sed 's/\x1b\[[0-9;]*m//g' "$OUT/before/controllers.txt" | grep -c active) controllers"
cat "$OUT/before/plan.txt"
echo "after:  $(sed 's/\x1b\[[0-9;]*m//g' "$OUT/after/controllers.txt" | grep -c active) controllers"
cat "$OUT/after/plan.txt"
echo "--- pids"
diff "$OUT/before/pids.txt" "$OUT/after/pids.txt" && echo "all PIDs identical"
echo "--- meta"; cat "$OUT/meta.txt"
