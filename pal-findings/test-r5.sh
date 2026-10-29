#!/usr/bin/env bash
# R5 probe: run PAL's own launch with OUR generated configs in place of theirs.
#
# Two modes, same launch, same machine, same image:
#   control     PAL's installed configs (the baseline we already have)
#   generated   the tree emitted from demo-a/blocks by
#               `roundtrip_generators.py --mode declaration --emit <dir>`
#               bind-mounted read-only over the two config directories
#
# The launch file, the URDF, the SRDF and every package.xml stay PAL's: only the
# two generated families (motion_planner_*.yaml, controllers_*.yaml) are ours.
# That boundary is the claim -- do not describe it as "running on our stack".
#
# usage: ./test-r5.sh <control|generated> <tag> [uptime_s] [domain]
# env:   EMIT=<dir> (default /tmp/r5)  IMAGE=<docker image>
#
# Evidence -> runs/<tag>/: meta.txt, launch.log, controllers.txt, tf_*.txt, plan.txt
set +u

MODE="${1:?usage: test-r5.sh <control|generated> <tag> [uptime] [domain]}"
TAG="${2:?usage: test-r5.sh <control|generated> <tag> [uptime] [domain]}"
UPTIME="${3:-90}"
DOMAIN="${4:-52}"
EE="${EE:-pal-pro-gripper}"
EMIT="${EMIT:-/tmp/r5}"

case "$MODE" in control|generated) ;; *) echo "ERROR: mode must be control|generated" >&2; exit 2 ;; esac

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IMAGE="${IMAGE:-palrobotics/public-simulation-humble-public}"
CTR_PATH=/home/user/exchange/pal-findings
OUT="$CTR_PATH/runs/$TAG"

# end-effector link and planning group per value
case "$EE" in
    pal-pro-gripper)  EE_LINK=gripper_right_grasping_link ;;
    no-end-effector)  EE_LINK=arm_right_7_link ;;
    *)                EE_LINK=arm_right_7_link ;;
esac

MOUNTS=()
if [ "$MODE" = generated ] && [ ! -f /opt/ros/humble/setup.bash ]; then
    for d in "$EMIT/planner" "$EMIT/controllers"; do
        [ -d "$d" ] || { echo "ERROR: $d does not exist -- run roundtrip_generators.py --emit $EMIT" >&2; exit 2; }
    done
    MOUNTS+=(-v "$EMIT/planner:/opt/ros/humble/share/tiago_pro_bringup/config/motion_planner:ro")
    MOUNTS+=(-v "$EMIT/controllers:/opt/ros/humble/share/tiago_pro_moveit_config/config/controllers:ro")
fi

# ---------------------------------------------------------------- host -> container
if [ ! -f /opt/ros/humble/setup.bash ]; then
    command -v docker >/dev/null 2>&1 || { echo "ERROR: no ROS 2 and no docker" >&2; exit 1; }
    name="pal_r5_$(printf '%s' "$TAG" | tr -c 'A-Za-z0-9_.-' '_')"
    docker rm -f "$name" >/dev/null 2>&1 || true
    echo ">>> $MODE  $IMAGE  (container $name)"
    [ ${#MOUNTS[@]} -gt 0 ] && echo ">>> mounting our generated tree over PAL's installed configs (read-only)"
    exec docker run --rm --name "$name" \
        -v "$HERE:$CTR_PATH" \
        "${MOUNTS[@]}" \
        -w "$CTR_PATH" \
        -e MODE="$MODE" -e EE="$EE" -e EE_LINK="$EE_LINK" \
        "$IMAGE" bash "$CTR_PATH/$(basename "${BASH_SOURCE[0]}")" \
            "$MODE" "$TAG" "$UPTIME" "$DOMAIN"
fi

# ---------------------------------------------------------------- inside container
source /opt/ros/humble/setup.bash
export ROS_DOMAIN_ID="$DOMAIN"
export RCUTILS_LOGGING_BUFFERED_STREAM=1

rm -rf "$OUT"; mkdir -p "$OUT" || { echo "ERROR: cannot write $OUT" >&2; exit 1; }

{
    echo "### R5 mode=$MODE end_effector=$EE tag=$TAG uptime=${UPTIME}s domain=$DOMAIN"
    echo "image=$(grep -m1 PRETTY_NAME /etc/os-release | cut -d= -f2-) ROS_DISTRO=${ROS_DISTRO:-?}"
    echo "date=$(date -u +%FT%TZ)"
    echo "ee_link=$EE_LINK"
    if [ "$MODE" = generated ]; then
        echo "planner_configs_ours=$(ls /opt/ros/humble/share/tiago_pro_bringup/config/motion_planner | wc -l) (incl. .em if PAL's remains)"
        echo "controller_configs_ours=$(ls /opt/ros/humble/share/tiago_pro_moveit_config/config/controllers | wc -l)"
        echo "mounted_planner_sha=$(sha256sum /opt/ros/humble/share/tiago_pro_bringup/config/motion_planner/motion_planner_pal-pro-gripper_pal-pro-gripper.yaml | cut -d' ' -f1)"
        echo "mounted_controllers_sha=$(sha256sum /opt/ros/humble/share/tiago_pro_moveit_config/config/controllers/controllers_pal-pro-gripper_pal-pro-gripper.yaml | cut -d' ' -f1)"
    else
        echo "configs=pals_installed"
    fi
} > "$OUT/meta.txt"

setsid ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py \
    world_name:=empty is_public_sim:=True navigation:=False rviz:=False gzclient:=False \
    moveit:=True tuck_arm:=False \
    end_effector_right:="$EE" end_effector_left:="$EE" \
    > "$OUT/launch.log" 2>&1 &
LPID=$!

T0=$(date +%s)
NODE=never; CTRL=never
DEADLINE=$(( T0 + UPTIME - 30 ))
while [ "$(date +%s)" -lt "$DEADLINE" ]; do
    kill -0 "$LPID" 2>/dev/null || break
    [ "$NODE" = never ] && timeout 6 ros2 node list 2>/dev/null | grep -qx '/move_group' \
        && NODE=$(( $(date +%s) - T0 ))
    C=$(timeout 6 ros2 control list_controllers 2>/dev/null | grep -c active)
    [ "$CTRL" = never ] && [ "${C:-0}" -ge 5 ] && CTRL=$(( $(date +%s) - T0 ))
    [ "$NODE" != never ] && [ "$CTRL" != never ] && break
    sleep 2
done

# ---- the predicate R5 exists for: does MoveIt work with what is loaded?
timeout 90 python3 "$CTR_PATH/probe-plan-check.py" "$EE_LINK" arm_right > "$OUT/plan.txt" 2>&1
PLAN_RC=$?

timeout -s INT 8 ros2 run tf2_ros tf2_echo base_footprint "$EE_LINK" > "$OUT/tf_ee.txt" 2>&1
ros2 control list_controllers > "$OUT/controllers.txt" 2>&1
timeout 25 ros2 node list > "$OUT/nodes.txt" 2>&1

MARK=$(wc -l < "$OUT/launch.log")
kill -INT -"$LPID" 2>/dev/null || kill -INT "$LPID" 2>/dev/null
for _ in $(seq 1 30); do kill -0 "$LPID" 2>/dev/null || break; sleep 1; done
KILLED=no
if kill -0 "$LPID" 2>/dev/null; then KILLED=yes; kill -TERM -"$LPID" 2>/dev/null; sleep 3; kill -9 -"$LPID" 2>/dev/null; fi
wait "$LPID" 2>/dev/null; RC=$?
sleep 1; pkill -f gzserver 2>/dev/null
head -n "$MARK" "$OUT/launch.log" > "$OUT/launch.pre-shutdown.log"

{
    echo "exited_rc=$RC"
    echo "moveit_node_seconds=$NODE"
    echo "controllers_seconds=$CTRL"
    echo "controllers_active=$(sed 's/\x1b\[[0-9;]*m//g' "$OUT/controllers.txt" | grep -c active)"
    echo "plan_check_rc=$PLAN_RC"
    echo "tf_ee_lines=$(grep -c . "$OUT/tf_ee.txt" 2>/dev/null || echo 0)"
    echo "errors_pre_shutdown=$(sed 's/\x1b\[[0-9;]*m//g' "$OUT/launch.pre-shutdown.log" | grep -E '\[ERROR\]|Caught exception in launch' | wc -l)"
    echo "forced_kill=$KILLED"
} >> "$OUT/meta.txt"

echo
echo "--- $TAG ($MODE) ---------------------------------------------------------"
cat "$OUT/plan.txt"
echo "--- meta"
cat "$OUT/meta.txt"
