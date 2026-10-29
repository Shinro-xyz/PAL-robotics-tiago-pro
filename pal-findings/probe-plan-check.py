#!/usr/bin/env python3
# pyright: reportMissingImports=false
"""R5 probe: does MoveIt actually work with the end effector that is loaded?

Runs INSIDE the PAL container (rclpy, moveit_msgs and tf2_ros are not on the
host), which is why the import-resolution warning above is silenced.

Two questions, both answered from MoveIt's own services -- no logs, no vibes:

  1. ik    can the planning model place the end-effector link at its own current
           pose? A reachable target by construction, so a failure is the model,
           not the geometry.
  2. plan  does a joint-space plan to a small delta return a trajectory?

Usage:
    python3 probe-plan-check.py <ee_link> <group> [joint]

<ee_link>  e.g. gripper_right_grasping_link, or arm_right_7_link for no-EE
<group>    e.g. arm_right (an SRDF planning group)
[joint]    joint to nudge for the plan; default <group>_1_joint

Prints one line per check; exits 0 only if both pass.
"""

from __future__ import annotations

import sys
import time

import rclpy
import tf2_ros
from geometry_msgs.msg import PoseStamped
from moveit_msgs.msg import (
    Constraints,
    JointConstraint,
    MotionPlanRequest,
    PositionIKRequest,
)
from moveit_msgs.srv import GetMotionPlan, GetPositionIK
from rclpy.duration import Duration
from rclpy.node import Node
from sensor_msgs.msg import JointState

EE_LINK = sys.argv[1] if len(sys.argv) > 1 else "gripper_right_grasping_link"
GROUP = sys.argv[2] if len(sys.argv) > 2 else "arm_right"
JOG_JOINT = sys.argv[3] if len(sys.argv) > 3 else f"{GROUP}_1_joint"

TF_ERRORS = (
    tf2_ros.LookupException,
    tf2_ros.ConnectivityException,
    tf2_ros.ExtrapolationException,
)


def wait_for(node: Node, service_type, name: str, timeout: float = 30.0):
    client = node.create_client(service_type, name)
    if not client.wait_for_service(timeout_sec=timeout):
        raise RuntimeError(f"service {name} not available")
    return client


def current_pose(node: Node, buffer: tf2_ros.Buffer) -> tuple[PoseStamped | None, float]:
    pose = PoseStamped()
    pose.header.frame_id = "base_footprint"
    started = time.time()
    deadline = started + 60
    while time.time() < deadline:
        rclpy.spin_once(node, timeout_sec=0.5)
        try:
            t = buffer.lookup_transform(
                "base_footprint", EE_LINK, rclpy.time.Time(), Duration(seconds=0.5)
            )
        except TF_ERRORS:
            continue
        pose.header.stamp = node.get_clock().now().to_msg()
        pose.pose.position.x = t.transform.translation.x
        pose.pose.position.y = t.transform.translation.y
        pose.pose.position.z = t.transform.translation.z
        pose.pose.orientation = t.transform.rotation
        return pose, time.time() - started
    return None, time.time() - started


def check_ik(node: Node, client, pose: PoseStamped) -> bool:
    request = GetPositionIK.Request()
    request.ik_request = PositionIKRequest()
    request.ik_request.group_name = GROUP
    request.ik_request.ik_link_name = EE_LINK
    request.ik_request.pose_stamped = pose
    request.ik_request.avoid_collisions = False
    request.ik_request.timeout.sec = 2

    future = client.call_async(request)
    rclpy.spin_until_future_complete(node, future, timeout_sec=20)
    response = future.result()
    code = response.error_code.val if response is not None else "no response"
    joints = len(response.solution.joint_state.name) if response is not None else 0
    ok = code == 1 and joints > 0
    print(f"ik   {'PASS' if ok else 'FAIL'}  {EE_LINK} at its own pose -> "
          f"error_code={code} joints={joints}")
    return ok


def joint_state(node: Node) -> dict[str, float]:
    states: list[JointState] = []
    node.create_subscription(JointState, "/joint_states", states.append, 10)
    deadline = time.time() + 20
    while time.time() < deadline:
        rclpy.spin_once(node, timeout_sec=0.2)
        if states:
            return dict(zip(states[-1].name, states[-1].position, strict=False))
    return {}


def check_plan(node: Node, client, positions: dict[str, float]) -> bool:
    if JOG_JOINT not in positions:
        print(f"plan FAIL  {JOG_JOINT} not in /joint_states")
        return False

    goal = JointConstraint()
    goal.joint_name = JOG_JOINT
    goal.position = positions[JOG_JOINT] + 0.05
    goal.tolerance_above = 0.02
    goal.tolerance_below = 0.02
    goal.weight = 1.0

    motion = MotionPlanRequest()
    motion.group_name = GROUP
    motion.num_planning_attempts = 1
    motion.allowed_planning_time = 5.0
    motion.max_velocity_scaling_factor = 0.2
    motion.max_acceleration_scaling_factor = 0.2
    motion.goal_constraints = [Constraints(joint_constraints=[goal])]

    request = GetMotionPlan.Request()
    request.motion_plan_request = motion
    future = client.call_async(request)
    rclpy.spin_until_future_complete(node, future, timeout_sec=30)
    response = future.result()
    result = response.motion_plan_response if response is not None else None
    code = result.error_code.val if result is not None else "no response"
    points = (
        len(result.trajectory.joint_trajectory.points) if result is not None else 0
    )
    ok = code == 1 and points > 0
    print(f"plan {'PASS' if ok else 'FAIL'}  {JOG_JOINT} +0.05 rad -> "
          f"error_code={code} trajectory_points={points}")
    return ok


def main() -> int:
    rclpy.init()
    node = Node("r5_plan_check")
    failures = 0
    try:
        ik_client = wait_for(node, GetPositionIK, "/compute_ik")
        plan_client = wait_for(node, GetMotionPlan, "/plan_kinematic_path")

        buffer = tf2_ros.Buffer()
        tf2_ros.TransformListener(buffer, node)

        pose, waited = current_pose(node, buffer)
        print(f"tf   {'PASS' if pose is not None else 'FAIL'}  base_footprint -> {EE_LINK} "
              f"after {waited:.1f}s")
        if pose is None:
            print(f"ik   FAIL  no TF for {EE_LINK}")
            failures += 1
        else:
            failures += 0 if check_ik(node, ik_client, pose) else 1

        failures += 0 if check_plan(node, plan_client, joint_state(node)) else 1
    except RuntimeError as exc:
        print(f"error {exc}")
        failures += 1
    finally:
        node.destroy_node()
        rclpy.shutdown()

    print(f"--- {'ok' if not failures else f'{failures} failure(s)'}")
    return 0 if not failures else 1


if __name__ == "__main__":
    sys.exit(main())
