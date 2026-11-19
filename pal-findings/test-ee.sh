#!/usr/bin/env bash
# Probe one end-effector value against the PAL public image, headless.
#
# Run it FROM THE HOST -- it re-execs itself inside a throwaway container with
# this directory mounted at /home/user/exchange/pal-findings. It also still works
# if you are already inside the PAL container.
#
# usage: ./test-ee.sh <ee_value> <tag> [uptime_seconds] [ros_domain_id]
#   ee_value   pal-pro-gripper | no-end-effector | custom | allegro-hand
#   tag        name of runs/<tag>/
#   uptime     seconds the sim is held up before sampling + shutdown (default 110)
#   domain     ROS_DOMAIN_ID; use distinct values if you run several at once (default 42)
#
# env: IMAGE=<docker image> (default palrobotics/public-simulation-humble-public)
#
# Evidence lands in runs/<tag>/: launch.log, meta.txt, graph.txt, controllers.txt,
# hw_interfaces.txt, urdf.txt, tf_arm7.txt, tf_gripper.txt
#
# Health accounting: the log is split at the moment WE send SIGINT. Everything
# before that boundary is the run; everything after is our own teardown and is
# counted separately. A supervisor must judge health from state (controllers, TF,
# MoveIt), never from log noise -- PAL's launches print benign ERROR lines at
# startup and at shutdown.
set +u

EE="${1:?usage: test-ee.sh <ee_value> <tag> [uptime_seconds] [ros_domain_id]}"
TAG="${2:?usage: test-ee.sh <ee_value> <tag> [uptime_seconds] [ros_domain_id]}"
UPTIME="${3:-110}"
DOMAIN="${4:-42}"

case "$UPTIME" in ''|*[!0-9]*) echo "ERROR: uptime must be an integer, got '$UPTIME'" >&2; exit 2 ;; esac

VALID_EE="pal-pro-gripper no-end-effector custom allegro-hand"
case " $VALID_EE " in
    *" $EE "*) ;;
    *)  if [ "${ALLOW_UNKNOWN_EE:-0}" = "1" ]; then
            echo "WARNING: '$EE' is not a value PAL\'s menu offers; running it anyway" >&2
        else
            echo "ERROR: '$EE' is not an end-effector value." >&2
        echo "       valid: $VALID_EE" >&2
            echo "       usage: ./test-ee.sh <ee_value> <tag> [uptime_seconds] [ros_domain_id]" >&2
            echo "       (ALLOW_UNKNOWN_EE=1 overrides this guard)" >&2
            case " $VALID_EE " in *" $TAG "*) echo "       note: arguments look SWAPPED -- '$TAG' is a value, '$EE' looks like a tag." >&2 ;; esac
            exit 2
        fi ;;
esac

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IMAGE="${IMAGE:-palrobotics/public-simulation-humble-public}"
CTR_PATH=/home/user/exchange/pal-findings
OUT="$CTR_PATH/runs/$TAG"

# ---------------------------------------------------------------- host -> container
if [ ! -f /opt/ros/humble/setup.bash ]; then
    command -v docker >/dev/null 2>&1 || {
        echo "ERROR: no ROS 2 here and no docker on PATH." >&2
        echo "       run this on the host (with docker) or inside the PAL container." >&2
        exit 1; }
    PATCH_ARGS=()
    if [ -n "${PATCH_CHOICES:-}" ]; then
        mkdir -p "$HERE/.patch"
        python3 - "$HERE/tiago_pro_configuration.yaml" \
                   "$HERE/.patch/tiago_pro_configuration.yaml" "$PATCH_CHOICES" <<'PYHOST'
import sys
src, dst, value = sys.argv[1], sys.argv[2], sys.argv[3]
text = open(src).read()
needle = "choices: ['pal-pro-gripper', 'custom', 'no-end-effector', 'allegro-hand']"
if needle not in text:
    sys.exit("choices line not found in the host copy")
open(dst, "w").write(text.replace(needle, needle.replace("]", f", '{value}']")))
print(f"patched {text.count(needle)} choice list(s) -> added '{value}'")
PYHOST
        PATCH_ARGS+=(-v "$HERE/.patch/tiago_pro_configuration.yaml:/opt/ros/humble/share/tiago_pro_description/config/tiago_pro_configuration.yaml:ro")
        echo ">>> overriding the installed launch menu read-only (value: $PATCH_CHOICES)"
    fi

    name="pal_ee_$(printf '%s' "$TAG" | tr -c 'A-Za-z0-9_.-' '_')"
    docker rm -f "$name" >/dev/null 2>&1 || true
    echo ">>> $IMAGE  (container $name)"
    echo ">>> mount $HERE -> $CTR_PATH"
    exec docker run --rm --name "$name" \
        -v "$HERE:$CTR_PATH" \
        -w "$CTR_PATH" \
        -e BLOCK_VERDICT="${BLOCK_VERDICT:-}" \
        -e ALLOW_UNKNOWN_EE="${ALLOW_UNKNOWN_EE:-0}" \
        -e PATCH_CHOICES="${PATCH_CHOICES:-}" \
        "${PATCH_ARGS[@]}" \
        "$IMAGE" bash "$CTR_PATH/$(basename "${BASH_SOURCE[0]}")" \
            "$EE" "$TAG" "$UPTIME" "$DOMAIN"
fi

# ---------------------------------------------------------------- inside container
source /opt/ros/humble/setup.bash
export ROS_DOMAIN_ID="$DOMAIN"
export RCUTILS_LOGGING_BUFFERED_STREAM=1

rm -rf "$OUT"
mkdir -p "$OUT" || { echo "ERROR: cannot write $OUT" >&2; exit 1; }

{
    echo "### probe end_effector=$EE tag=$TAG uptime=${UPTIME}s domain=$DOMAIN"
    echo "image=$(grep -m1 PRETTY_NAME /etc/os-release | cut -d= -f2-) ROS_DISTRO=${ROS_DISTRO:-?}"
    echo "tiago_pro_gazebo=$(dpkg-query -W -f='${Version}' ros-humble-tiago-pro-gazebo 2>/dev/null || echo '?')"
    echo "date=$(date -u +%FT%TZ)"
    echo "menu_offers_value=$(case " $VALID_EE " in *" $EE "*) echo yes;; *) echo no;; esac)"
    echo "cmd=ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py world_name:=empty is_public_sim:=True navigation:=False rviz:=False gzclient:=False moveit:=True tuck_arm:=False end_effector_right:=$EE end_effector_left:=$EE"
} > "$OUT/meta.txt"

run () { timeout 25 "$@" 2>&1; }
clean () { sed 's/\x1b\[[0-9;]*m//g' "$1" 2>/dev/null; }

# setsid gives the launch its own process group, so one negative-PID signal
# reaches the whole tree (ros2 launch, gazebo, controllers, move_group...).
# Signalling only the ros2 launch PID leaves the tree running -- that is what
# `timeout` was quietly doing for us before.
# ---- optional: the value was mounted into the host's launch menu, read-only.
# The container user cannot write /opt/ros/humble (PermissionError, measured), so
# the patch is a bind mount built on the host; this block only verifies it landed
# and keeps the patched file with the evidence. Image and container untouched.
CONF=/opt/ros/humble/share/tiago_pro_description/config/tiago_pro_configuration.yaml
PATCHED=not_requested
if [ -n "${PATCH_CHOICES:-}" ]; then
    if grep -q "'$PATCH_CHOICES'" "$CONF" 2>/dev/null; then
        PATCHED=mounted
        cp "$CONF" "$OUT/tiago_pro_configuration.patched.yaml" 2>/dev/null || true
    else
        PATCHED=FAILED_NOT_MOUNTED
    fi
    echo "patch_target=$CONF"
fi

# **The same start instant the swap arms use.** `timing-report.py`'s log clock starts at the
# launch's *first log line*, which is after `ros2 launch` has started, imported ament and built its
# description — seconds of work that the swap's clock (command issue) includes. Measuring the two
# arms from different start events is how "3.0 s vs 25.3 s" became a comparison of nothing. This
# stamp is the command-issue instant: taken immediately before the launch, in the same shell and
# the same container as everything else, so the two arms share a start event and an end event.
date +%s.%N > "$OUT/cmd_issue.stamp"

setsid ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py \
    world_name:=empty is_public_sim:=True navigation:=False rviz:=False gzclient:=False \
    moveit:=True tuck_arm:=False \
    end_effector_right:="$EE" end_effector_left:="$EE" \
    > "$OUT/launch.log" 2>&1 &
LPID=$!

# Leave room inside the uptime budget for the sampling below (~20 s worst case).
if [ "$UPTIME" -gt 60 ]; then SETTLE=$(( UPTIME - 25 )); else SETTLE=$(( UPTIME / 2 )); fi
[ "$SETTLE" -lt 20 ] && SETTLE=20

# ---- readiness: when is the robot actually usable?
# Two conditions, both observable: MoveIt's node exists, and the controller set
# is active. `ros2 lifecycle get /move_group` is NOT usable here -- move_group in
# this image is a plain node, so it answers "Node not found" while 7 controllers
# are already active (measured 29 Oct). Planning is checked separately; this
# number is "the stack is up", and is labelled that way in the evidence.
T0=$(date +%s)
NODE=never
CTRL=never
DEADLINE=$(( T0 + SETTLE ))
while [ "$(date +%s)" -lt "$DEADLINE" ]; do
    kill -0 "$LPID" 2>/dev/null || break
    if [ "$NODE" = never ]; then
        timeout 6 ros2 node list 2>/dev/null | grep -qx '/move_group' \
            && NODE=$(( $(date +%s) - T0 ))
    fi
    C=$(timeout 6 ros2 control list_controllers 2>/dev/null | grep -c active)
    if [ "$CTRL" = never ] && [ "${C:-0}" -ge 5 ]; then
        CTRL=$(( $(date +%s) - T0 ))
    fi
    if [ "$NODE" != never ] && [ "$CTRL" != never ]; then break; fi
    sleep 2
done
[ "$NODE" = never ] && sleep "$SETTLE"

ALIVE_DURING_SAMPLE=no
kill -0 "$LPID" 2>/dev/null && ALIVE_DURING_SAMPLE=yes

# A failed launch does NOT clean up: IncludeLaunchDescription is expanded during
# execution, so an unsupported end-effector value aborts ros2 launch AFTER Gazebo
# and the spawners have started, leaving them orphaned (ppid 1). The launch log is
# truncated at that point too, so `ps` -- not the log -- is the truth.
# Exclude our own tooling: the ros2 CLI daemon detaches to ppid 1 and is not debris.
ORPHANS=$(ps -eo ppid=,comm= 2>/dev/null \
    | awk '$1==1 && $2!="bash" && $2!="sed" && $2!="ps" && $2!="timeout" && $2!="ros2" && $2!="_ros2_daemon" {print $2}' \
    | sort | uniq -c | awk '{printf "%s x%s ", $2, $1}')

if [ "$ALIVE_DURING_SAMPLE" = yes ]; then
    {
        echo "=== nodes ===";    run ros2 node list
        echo "=== topics ===";   run ros2 topic list
        echo "=== services ==="; run ros2 service list | grep controller_manager
    } > "$OUT/graph.txt" 2>&1

    run ros2 control list_controllers         > "$OUT/controllers.txt"
    run ros2 control list_hardware_interfaces > "$OUT/hw_interfaces.txt"
    run ros2 param get /robot_state_publisher robot_description > "$OUT/urdf.txt"
    timeout -s INT 8 ros2 run tf2_ros tf2_echo base_footprint arm_right_7_link           > "$OUT/tf_arm7.txt"    2>&1
    timeout -s INT 8 ros2 run tf2_ros tf2_echo base_footprint gripper_right_grasping_link > "$OUT/tf_gripper.txt" 2>&1
    SAMPLING=done
else
    # Nothing to interrogate. Orphaned debris may still be visible, which is
    # itself the finding -- record what is left rather than waiting on services
    # that will never appear.
    printf 'launch died before sampling; nothing to query\n' > "$OUT/graph.txt"
    for f in controllers.txt hw_interfaces.txt urdf.txt tf_arm7.txt tf_gripper.txt; do
        printf 'not sampled: launch died before sampling\n' > "$OUT/$f"
    done
    SAMPLING=skipped_launch_dead
fi

# ---- shutdown boundary: everything past this line is our teardown, not the run
MARK=$(wc -l < "$OUT/launch.log")
kill -INT -"$LPID" 2>/dev/null || kill -INT "$LPID" 2>/dev/null
for _ in $(seq 1 30); do kill -0 "$LPID" 2>/dev/null || break; sleep 1; done
KILLED=no
if kill -0 "$LPID" 2>/dev/null; then
    KILLED=yes
    kill -TERM -"$LPID" 2>/dev/null; sleep 3
    kill -9 -"$LPID" 2>/dev/null
fi
wait "$LPID" 2>/dev/null; RC=$?
sleep 1
pkill -f gzserver 2>/dev/null

head -n "$MARK" "$OUT/launch.log" > "$OUT/launch.pre-shutdown.log"

case "$RC" in
    130|124|0) verdict=survived_window ;;
    137|143)   verdict=survived_but_needed_sigkill ;;
    *)         verdict="exited_rc_$RC" ;;
esac
[ "$ALIVE_DURING_SAMPLE" = no ] && verdict=died_before_sample

{
    echo "exited_rc=$RC"
    echo "alive_at_sample=$ALIVE_DURING_SAMPLE"
    echo "sampling=$SAMPLING"
    echo "verdict=$verdict"
    echo "moveit_node_seconds=$NODE"
    echo "controllers_seconds=$CTRL"
    echo "block_verdict=${BLOCK_VERDICT:-not_recorded}"
    echo "choices_patched=${PATCHED}"
    echo "controllers_active=$(clean "$OUT/controllers.txt" | grep -c active)"
    echo "errors_pre_shutdown=$(clean "$OUT/launch.pre-shutdown.log" | grep -E '\[ERROR\]|Caught exception in launch' | wc -l)"
    echo "deaths_pre_shutdown=$(clean "$OUT/launch.pre-shutdown.log" | grep -c 'process has died')"
    echo "orphans_at_sample=${ORPHANS:-none}"
    echo "forced_kill=$KILLED"
    echo "shutdown_lines=$(( $(wc -l < "$OUT/launch.log") - MARK ))"
} >> "$OUT/meta.txt"

echo
echo "--- $TAG ----------------------------------------------------------------"
cat "$OUT/meta.txt"
echo "--------------------------------------------------------------------------"
clean "$OUT/launch.pre-shutdown.log" | grep -E '\[ERROR\]|Caught exception in launch' | head -5
