#!/usr/bin/env bash
# Bounded probe: can the robot MODEL be swapped inside a live gzserver?
# Deletes the spawned entity and re-spawns it from the (still running) robot_description
# publisher, then asks whether /controller_manager came back. No long waits.
set +u
source /opt/ros/humble/setup.bash
set -u
export ROS_DOMAIN_ID=45
echo "### start $(date -u +%T)"
setsid ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py \
  world_name:=empty is_public_sim:=True navigation:=False rviz:=False gzclient:=False \
  moveit:=True tuck_arm:=False end_effector_right:=pal-pro-gripper end_effector_left:=pal-pro-gripper \
  > /tmp/v-launch.log 2>&1 &
LPID=$!
sleep 70
echo "### launch alive: $(kill -0 $LPID 2>/dev/null && echo yes || echo no)"
GZ=$(pgrep -x gzserver | head -1); echo "### gzserver pid before: $GZ"
echo "### controllers before: $(timeout 20 ros2 control list_controllers 2>&1 | grep -c active)"
echo "### cm node present:   $(timeout 20 ros2 node list 2>&1 | grep -c '^/controller_manager')"

echo "### delete_entity"
timeout 20 ros2 service call /delete_entity gazebo_msgs/srv/DeleteEntity "{name: 'tiago-pro'}" 2>&1 | tail -3
sleep 5
GZ2=$(pgrep -x gzserver | head -1)
echo "### gzserver pid after delete: $GZ2 (same: $([ "$GZ" = "$GZ2" ] && echo yes || echo no))"
echo "### gzserver alive: $(kill -0 "$GZ2" 2>/dev/null && echo yes || echo no)"
echo "### cm node after delete: $(timeout 20 ros2 node list 2>&1 | grep -c '^/controller_manager')"

echo "### re-spawn entity from live robot_description"
timeout 90 ros2 run gazebo_ros spawn_entity.py -topic robot_description -entity tiago-pro 2>&1 | tail -4
sleep 8
echo "### gzserver pid after respawn: $(pgrep -x gzserver | head -1) (same as before: $([ "$GZ" = "$(pgrep -x gzserver | head -1)" ] && echo yes || echo no))"
echo "### cm node after respawn: $(timeout 20 ros2 node list 2>&1 | grep -c '^/controller_manager')"
echo "### controllers after respawn: $(timeout 20 ros2 control list_controllers 2>&1 | grep -c active)"
echo "### end $(date -u +%T)"
