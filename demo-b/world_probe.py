#!/usr/bin/env python3
"""Plant a witness object in the world, then prove it survived the swap.

The swap's headline is *custody*: the world is not restarted, only the end-effector
processes are replaced. A `gzserver` PID that never changed says that; an object that was
sitting in the world before the swap and is still there after it says it in the room.

    plant   ->  planted  swap_probe_box
    check   ->  survived swap_probe_box (the world refuses a second one)

**How presence is proved, and why not by its pose.** This image's Gazebo publishes the
factory services (`/spawn_entity`, `/delete_entity`) and **not** the state plugin's:
`/get_entity_state` and `/get_world_properties` are both absent. Measured twice — the first
`run-swap.sh` to try a pose read got `service /get_entity_state never appeared`, and
`model_swap.py`'s own verdict already records `world query unavailable`. So `check` asks the
world to spawn the same name again and requires it to **refuse**: `Entity [swap_probe_box]
already exists`. That is the world's own map answering. It proves presence, not pose, and the
pose is not claimed.

Why a separate helper rather than a row in `run-swap.sh`: this needs an rclpy participant, and
the driver deliberately speaks to the resident over the admin socket and to ROS through the
container's own CLIs. Two calls of one participant, before and after, is the smallest thing
that can answer the question.

Environment:

    WORLD_PROBE_NAME        the entity name (default `swap_probe_box`)
    WORLD_PROBE_STATE       the marker `plant` leaves so `check` can tell a world it planted
                            in from one it did not (default `world-probe.state`)
    WORLD_PROBE_DEADLINE_S  the whole call's budget (default 60)
"""

from __future__ import annotations

import importlib
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from helpers import contract  # noqa: E402

#: Where the box stands, for the record and for a human looking at the world: beside the
#: robot, clear of both arms. Static, so nothing in the simulation can move it — the only
#: thing that can remove it is a world reset, which is the event this witness exists to catch.
POSITION = (1.0, -0.8, 0.4)

#: What the factory says when the name is taken. Matched loosely: the sentence is Gazebo's,
#: not ours, and a reworded refusal must not read as "the object vanished".
ALREADY_THERE = "already exist"

#: A 10 cm static box. Static because the question is custody, not physics: a dynamic box
#: would fall, and "it moved because it settled" is noise in a criterion.
SDF = """<?xml version="1.0"?>
<sdf version="1.6">
  <model name="{name}">
    <static>true</static>
    <link name="link">
      <collision name="collision">
        <geometry><box><size>0.1 0.1 0.1</size></box></geometry>
      </collision>
      <visual name="visual">
        <geometry><box><size>0.1 0.1 0.1</size></box></geometry>
        <material><ambient>0.2 0.8 0.2 1</ambient><diffuse>0.2 0.8 0.2 1</diffuse></material>
      </visual>
    </link>
  </model>
</sdf>
"""


class Ros:
    """The one Gazebo service this probe needs, through one rclpy node."""

    def __init__(self) -> None:
        # Through `importlib` for the reason `model_swap.py` gives: these packages exist in the
        # container and nowhere else, and a static import would make this file unloadable on
        # the host, where it is read and reviewed.
        try:
            rclpy = importlib.import_module("rclpy")
            gazebo = importlib.import_module("gazebo_msgs.srv")
            geometry = importlib.import_module("geometry_msgs.msg")
        except ImportError as error:
            raise SystemExit(
                "world_probe.py: needs rclpy, gazebo_msgs and geometry_msgs; this process "
                f"cannot import them ({error}). Inside the simulation container they come from "
                "/opt/ros/humble/setup.bash, which the driver sources."
            ) from error
        self.rclpy = rclpy
        self.SpawnEntity = gazebo.SpawnEntity
        self.Pose = geometry.Pose
        rclpy.init(args=None)
        self.node = rclpy.create_node("cake_world_probe")

    def shutdown(self) -> None:
        self.rclpy.shutdown()

    def pump(self, seconds: float) -> None:
        """Spin for a bounded moment so a service callback can progress."""
        until = contract.deadline(seconds)
        while not contract.expired(until):
            self.rclpy.spin_once(self.node, timeout_sec=min(0.05, contract.remaining(until)))

    def client(self, until: float):
        client = self.node.create_client(self.SpawnEntity, "/spawn_entity")
        while not client.service_is_ready():
            if contract.expired(until):
                raise contract.Timeout(
                    "service /spawn_entity never appeared: the world's factory plugin is not up"
                )
            self.pump(min(0.5, contract.remaining(until)))
        return client

    def spawn(self, name: str, until: float) -> tuple[bool, str]:
        """Ask the world to spawn `name`. Returns `(success, status_message)`."""
        client = self.client(until)
        request = self.SpawnEntity.Request()
        request.name = name
        request.xml = SDF.format(name=name)
        request.robot_namespace = ""
        request.reference_frame = "world"
        pose = self.Pose()
        pose.position.x, pose.position.y, pose.position.z = POSITION
        pose.orientation.w = 1.0
        request.initial_pose = pose
        future = client.call_async(request)
        self.rclpy.spin_until_future_complete(
            self.node, future, timeout_sec=contract.remaining(until)
        )
        if not future.done() or future.result() is None:
            raise contract.Timeout("/spawn_entity did not answer within the deadline")
        response = future.result()
        return bool(response.success), response.status_message


def state_path() -> Path:
    return Path(os.environ.get("WORLD_PROBE_STATE", "world-probe.state"))


def say(line: str) -> None:
    print(f"world_probe: {line}", flush=True)


def name() -> str:
    return os.environ.get("WORLD_PROBE_NAME", "swap_probe_box")


def deadline_from_env() -> float:
    return contract.deadline(contract.env_seconds_or("WORLD_PROBE_DEADLINE_S", 120.0))


def spawn_until_answer(ros: Ros, until: float) -> tuple[bool, str]:
    """Ask for the spawn, retrying until the deadline, and return the world's answer.

    Gazebo's factory is busy while a swap is finishing: measured (cake-swap-20), the first check
    after a swap got *no answer at all* within 60 s while the world was settling. A no-answer is
    not an answer about the object, so it is retried inside the budget instead of being read as
    "gone". What ends the loop is the world saying yes or no, or the deadline.
    """
    last = "no answer from /spawn_entity"
    while not contract.expired(until):
        try:
            return ros.spawn(name(), until)
        except contract.Timeout as timeout:
            last = str(timeout)
            if contract.expired(until):
                break
            time.sleep(min(2.0, contract.remaining(until)))
    raise contract.Timeout(last)


def cmd_plant() -> int:
    ros = Ros()
    until = deadline_from_env()
    try:
        success, message = spawn_until_answer(ros, until)
    except contract.Timeout as timeout:
        say(f"fail {timeout}")
        return 1
    finally:
        ros.shutdown()
    if not success:
        # The marker is deliberately not written on a failed plant: `check` must not report a
        # survivor in a world nothing was ever put into.
        say(f"fail the world refused to spawn {name()} ({message.strip()})")
        return 1
    state_path().write_text(f"{name()}\n", encoding="utf-8")
    say(f"planted {name()} at {','.join(f'{value:.1f}' for value in POSITION)}")
    return 0


def cmd_check() -> int:
    if not state_path().exists():
        say(f"fail {state_path()} is absent: this world was never planted in")
        return 1
    ros = Ros()
    until = deadline_from_env()
    try:
        success, message = spawn_until_answer(ros, until)
    except contract.Timeout as timeout:
        say(f"fail {name()} unreadable, so not claimed: {timeout}")
        return 1
    finally:
        ros.shutdown()
    # Presence, by the world's own refusal to hold two objects of one name.
    if success or ALREADY_THERE not in message.lower():
        say(
            f"fail {name()} is gone: the world did not refuse a second one "
            f"(success={success} {message.strip()})"
        )
        return 1
    say(f"survived {name()} (the world refused a second one: {message.strip()})")
    return 0


def main(argv: list[str]) -> int:
    started = time.time()
    if len(argv) != 1 or argv[0] not in {"plant", "check"}:
        print("usage: world_probe.py plant|check", file=sys.stderr)
        return 2
    code = cmd_plant() if argv[0] == "plant" else cmd_check()
    say(f"exit {code} after {time.time() - started:.1f} s")
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
