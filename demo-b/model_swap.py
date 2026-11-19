#!/usr/bin/python3
"""The `model-swap` slot: put the target end effector's robot into the running world.

This is the step that makes the swap a swap rather than a restart. `gz` is untouched by
the transaction (its configuration is byte-identical across the two Plans, so the
closure leaves it alone and criterion 1 holds by construction) — which means the *world
inside* gzserver has to change, and no slot but this one can do it.

What it does, in order, each bounded:

1. **wait** for `/robot_description` to carry the target end effector. The retiring
   `robot_state_publisher` is dead before this process is forked
   (`../FINDING-transaction-ordering.md`), so there is nothing to race: this is a wait
   for the *new* one, and the marker test is the whole predicate
   (`EE_MARKER` present for a gripper, absent for `no-end-effector`).
2. wait for gazebo's `/delete_entity`, which is how "the world is up" is asked.
3. `DeleteEntity` the robot. **A robot that is not there is not an error** — the first
   transaction of a session runs this step too, and deleting nothing is how it starts.
4. spawn from `/robot_description` with gazebo's own `spawn_entity.py`, the same tool
   PAL's `robot_spawn.launch.py` uses, so the entity name and the topic are PAL's
   choices and not copies of them here.
5. confirm the entity is in `GetWorldProperties`, because "spawn_entity printed
   something" is not the same claim.

Exit codes: 0 (verdict `ok`), 10 (verdict `fail <reason>`), 143 (the module asked this
step to stop — no verdict, deliberately: a step nobody finished must not leave an `ok`
behind for the next generation's gate to read).

Configuration: `TARGET_EE`, `EE_MARKER`, `EE_MARKER_PRESENT` (0/1), `ENTITY`,
`VERDICT_DIR`, `WAIT_DEADLINE_S`, and optionally `SPAWN_DEADLINE_S` (default 90).

`MODEL_SWAP_BACKEND=fake` with `MODEL_SWAP_FAKE_DIR` swaps the ROS half for a file-driven
stand-in, which is how `tests/test_helpers.py` exercises the ordering, the staleness
rule and the deadlines on a host with no ROS. A deployment must not set it, and if it
does the verdict says `ok` about a file rather than about a robot — which is why the
override is named here rather than discovered later.
"""

from __future__ import annotations

import contextlib
import importlib
import json
import os
import signal
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from helpers import contract  # noqa: E402

#: gazebo_ros's own spawner, the one `robot_spawn.launch.py` runs as a node.
SPAWN_ENTITY = "/opt/ros/humble/lib/gazebo_ros/spawn_entity.py"

#: How long the spawner process gets before it is killed. The rehearsal measured the
#: real work at 1.5 s; this is the deadline for the failure, not for the work.
SPAWN_DEADLINE_S = 90.0

#: How long the delete half of delete-then-spawn gets. Its own bound, because a hung
#: `/delete_entity` must not consume the spawn's budget, and because the two halves are not
#: equally cheap to retry: a delete is idempotent and instant, a spawn is 1.5 s of real work.
DELETE_DEADLINE_S = 20.0

#: Where the description handed to `spawn_entity.py` is written. Inside the container, one file
#: per step, because each slot's child has its own mapping (`MAX_INSTANCES = 2`).
#: Prefix for the description handed to `spawn_entity.py`. The file itself is made with
#: `mkstemp`, so its name is unique per process and created O_EXCL — a fixed path in a shared
#: `/tmp` is a symlink the deployment does not own.
DESCRIPTION_PREFIX = "cake-model-swap-"

#: How long the *corroboration* query may spend waiting for a world query service that this
#: stack does not advertise. Its own, short bound: `corroborate` is a corroboration, not a
#: condition of success, and waiting out the step's whole budget for a service that will never
#: appear is how the swap's clock read ~157 s while the actual work took ~6 s (measured:
#: cake-swap-19, `t+149.8s the model verdict is in`).
CORROBORATE_WAIT_S = 5.0

#: How many delete-then-spawn attempts the step makes before refusing. Gazebo's spawn service
#: answers "pushed to spawn queue" and then times out waiting for the entity, which is a queue
#: that is ahead of the world rather than a refusal; asking again settles it (measured).
SPAWN_ATTEMPTS = 3

#: How often a predicate is re-read. Small enough to be responsive, large enough that
#: the wait does not spin.
POLL_S = 0.1


class Stop:
    """Set by SIGTERM/SIGINT: the module is abandoning this transaction."""

    asked = False

    @classmethod
    def install(cls) -> None:
        def handler(_signal, _frame):
            cls.asked = True

        signal.signal(signal.SIGTERM, handler)
        signal.signal(signal.SIGINT, handler)


class FakeBackend:
    """A file-driven stand-in for gazebo and the description topic.

    `$MODEL_SWAP_FAKE_DIR/description.urdf` is the published description (a test writes
    it, late or early), and `$MODEL_SWAP_FAKE_DIR/gazebo.json` is the world:
    `{"models": ["tiago-pro", ...]}`. Nothing here knows about ROS, which is the point:
    the control flow around it is what the host test is about.
    """

    def __init__(self, root: str) -> None:
        self.root = root
        self.description = os.path.join(root, "description.urdf")
        self.world = os.path.join(root, "gazebo.json")

    def wait_description(self, marker: str, present: bool, until: float) -> None:
        while True:
            text = self._read_description()
            if text and (marker in text) == present:
                return
            if contract.expired(until):
                raise contract.Timeout(
                    f"/robot_description did not come to carry {marker}"
                    f"{'' if present else ' absent'}"
                )
            time.sleep(min(POLL_S, contract.remaining(until)))

    def _read_description(self) -> str:
        """The published description, or the empty string while a test has not written it."""
        try:
            with open(self.description, encoding="utf-8") as handle:
                return handle.read()
        except OSError:
            return ""

    def wait_gazebo(self, until: float) -> None:
        while not os.path.exists(self.world):
            if contract.expired(until):
                raise contract.Timeout("gazebo never appeared")
            time.sleep(min(POLL_S, contract.remaining(until)))

    def _models(self) -> list[str]:
        try:
            with open(self.world, encoding="utf-8") as handle:
                return list(json.load(handle).get("models", []))
        except (OSError, ValueError):
            return []

    def delete(self, name: str, until: float) -> bool:
        models = [model for model in self._models() if model != name]
        self._write_world(models)
        return name not in models

    def spawn(self, name: str, until: float) -> None:
        models = self._models()
        if name not in models:
            models.append(name)
        self._write_world(models)

    def _write_world(self, models: list[str]) -> None:
        """Replace the fake world, naming the path if it cannot be written."""
        try:
            with open(self.world, "w", encoding="utf-8") as handle:
                json.dump({"models": models}, handle)
        except OSError as error:
            raise RuntimeError(f"cannot write the fake world at {self.world}: {error}") from error

    def corroborate(self, name: str, until: float) -> bool | None:
        while True:
            if name in self._models():
                return True
            if contract.expired(until):
                return False
            time.sleep(min(POLL_S, contract.remaining(until)))


class RosBackend:
    """The container's own gazebo and description, through rclpy and gazebo_ros.

    One node for the whole step, never a `ros2` CLI per poll: the rehearsal measured a
    poll every two seconds during the controller respawn window and lost a controller
    (`../pal-findings/TIMING-swap-vs-relaunch.md`), and while that poll was not the
    cause, adding participants to that window is not a habit worth keeping.
    """

    def __init__(self) -> None:
        # Imported through `importlib` rather than by name: these four packages exist in
        # the container and nowhere else, and a static import would make this module
        # unloadable on the host — which is exactly where the ordering and deadline logic
        # is tested. The refusal below names what a deployment is missing instead of
        # raising an ImportError out of a slot child.
        try:
            rclpy = importlib.import_module("rclpy")
            qos = importlib.import_module("rclpy.qos")
            gazebo = importlib.import_module("gazebo_msgs.srv")
            std_msgs = importlib.import_module("std_msgs.msg")
        except ImportError as error:
            raise SystemExit(
                "model_swap.py: the ROS backend needs rclpy, gazebo_msgs and std_msgs; "
                f"this process cannot import them ({error}). Inside the simulation "
                "container they come from /opt/ros/humble/setup.bash, which the slot's "
                "ros-env.sh wrapper sources; on a host, MODEL_SWAP_BACKEND=fake is the test path."
            ) from error

        self.rclpy = rclpy
        self.DeleteEntity = gazebo.DeleteEntity
        self.GetWorldProperties = gazebo.GetWorldProperties
        self.description_text = ""
        rclpy.init(args=None)
        self.node = rclpy.create_node("cake_model_swap")
        profile = qos.QoSProfile(
            depth=1,
            durability=qos.DurabilityPolicy.TRANSIENT_LOCAL,
            reliability=qos.ReliabilityPolicy.RELIABLE,
        )
        self.node.create_subscription(
            std_msgs.String, "/robot_description", self._on_description, profile
        )

    def _on_description(self, message) -> None:
        self.description_text = message.data

    def _pump(self, seconds: float) -> None:
        """Spin the node for a bounded moment so callbacks and services progress."""
        until = contract.deadline(seconds)
        while not contract.expired(until):
            self.rclpy.spin_once(self.node, timeout_sec=min(0.05, contract.remaining(until)))

    def wait_description(self, marker: str, present: bool, until: float) -> None:
        while True:
            if self.description_text and (marker in self.description_text) == present:
                return
            if contract.expired(until):
                raise contract.Timeout(
                    f"/robot_description did not come to carry {marker}"
                    f"{'' if present else ' absent'}"
                )
            self._pump(min(POLL_S, contract.remaining(until)))

    def _client(self, kind, name: str, until: float):
        client = self.node.create_client(kind, name)
        while not client.service_is_ready():
            if contract.expired(until):
                raise contract.Timeout(f"service {name} never appeared")
            self._pump(min(POLL_S, contract.remaining(until)))
        return client

    def wait_gazebo(self, until: float) -> None:
        self._client(self.DeleteEntity, "/delete_entity", until)

    def delete(self, name: str, until: float) -> bool:
        client = self._client(self.DeleteEntity, "/delete_entity", until)
        request = self.DeleteEntity.Request()
        request.name = name
        future = client.call_async(request)
        self.rclpy.spin_until_future_complete(self.node, future, timeout_sec=contract.remaining(until))
        if not future.done() or future.result() is None:
            raise contract.Timeout("/delete_entity did not answer within the deadline")
        response = future.result()
        # A robot that is not in the world is not a failure: the first transaction of a
        # session reaches this line with nothing to delete.
        print(f"model_swap: delete {name}: success={response.success} {response.status_message}", flush=True)
        return bool(response.success)

    def spawn(self, name: str, until: float) -> None:
        # **From a file, not from the topic.** `spawn_entity.py -topic robot_description` makes
        # the spawner its own late subscriber, and the publisher latches once: when that
        # subscription joins after `rsp`'s single publish it prints "Waiting for entity xml on
        # robot_description" and never returns, so the step burns its whole attempt budget
        # (measured: 90 s on attempt 1 while attempt 2 succeeded, which is why one swap's clock
        # read 159 s — W2 in `FINDING-swap-clock-2026-11-19.md`). This process already holds it in its own
        # TRANSIENT_LOCAL subscription *and* has waited for it to carry the target end effector,
        # so handing the spawner the same bytes removes the race instead of widening a timeout
        # around it.
        handle = tempfile.NamedTemporaryFile(  # noqa: SIM115 - the spawner reads it by path
            mode="w",
            suffix=".urdf",
            prefix=DESCRIPTION_PREFIX,
            delete=False,
            encoding="utf-8",
        )
        try:
            with handle:
                handle.write(self.description_text)
            argv = [sys.executable, SPAWN_ENTITY, "-file", handle.name, "-entity", name]
            print(f"model_swap: spawning {' '.join(argv)}", flush=True)
            try:
                done = subprocess.run(  # noqa: S603 - the argv is built here from the configuration
                    argv,
                    capture_output=True,
                    text=True,
                    timeout=contract.remaining(until),
                    check=False,
                )
            except subprocess.TimeoutExpired as error:
                raise contract.Timeout(
                    "spawn_entity.py did not finish within the deadline"
                ) from error
        finally:
            with contextlib.suppress(OSError):
                os.unlink(handle.name)
        for line in (done.stdout + done.stderr).splitlines():
            print(f"model_swap:   {line}", flush=True)
        if done.returncode != 0:
            raise RuntimeError(f"spawn_entity.py exited {done.returncode}")
        # gazebo's own answer, from the service call the spawner made: this is a confirmation
        # and not a hope. `spawn_entity.py` prints it only after `/spawn_entity` returned
        # success=true, so an exit 0 without it is the failure this line catches.
        if "successfully spawned" not in (done.stdout + done.stderr).lower():
            raise RuntimeError(f"spawn_entity.py did not confirm the spawn for {name}")

    def corroborate(self, name: str, until: float) -> bool | None:
        """Ask the world for the entity, when the world offers a way to ask.

        `None` means the question cannot be put: gazebo's `/get_world_properties` is not
        advertised by this stack (measured: the gazebo-only `gz` slot runs
        `libgazebo_ros_init.so` and `libgazebo_ros_factory.so`, and while `/delete_entity`
        and `/spawn_entity` answer, the world query never appears). The spawn is still
        confirmed — by `spawn_entity.py`'s own success line, which it prints only after the
        service said yes — so a missing query is a fact about the stack to record, not a
        reason to fail a swap that worked.
        """
        try:
            client = self._client(
                self.GetWorldProperties,
                "/get_world_properties",
                min(until, contract.deadline(CORROBORATE_WAIT_S)),
            )
        except contract.Timeout:
            return None
        while True:
            future = client.call_async(self.GetWorldProperties.Request())
            self.rclpy.spin_until_future_complete(
                self.node, future, timeout_sec=min(5.0, contract.remaining(until))
            )
            answered = future.done() and future.result() is not None
            if answered and name in list(future.result().model_names):
                return True
            if contract.expired(until):
                return False
            self._pump(min(POLL_S, contract.remaining(until)))

    def shutdown(self) -> None:
        with contextlib.suppress(Exception):
            self.node.destroy_node()
            self.rclpy.shutdown()


def backend():
    """The ROS backend, or the file-driven one when a test asked for it."""
    if os.environ.get("MODEL_SWAP_BACKEND", "ros") == "fake":
        return FakeBackend(contract.env("MODEL_SWAP_FAKE_DIR"))
    return RosBackend()


def main() -> int:
    Stop.install()
    verdict_dir = contract.env("VERDICT_DIR")
    slot = os.environ.get("SLOT", "model-swap")
    value = contract.env("TARGET_EE")
    marker = contract.env("EE_MARKER")
    present = contract.env("EE_MARKER_PRESENT") == "1"
    entity = contract.env("ENTITY")
    wait_deadline = contract.env_seconds("WAIT_DEADLINE_S")
    spawn_deadline = (
        contract.env_seconds("SPAWN_DEADLINE_S")
        if os.environ.get("SPAWN_DEADLINE_S")
        else SPAWN_DEADLINE_S
    )
    # **One overall deadline for the whole step**, and every stage inside it is bounded
    # by `min(this stage's cap, what is left)`. Separate budgets per stage would make this
    # step's worst case their sum, and a consumer that waits for this step's verdict has to
    # know that number: the slot table's chain is
    # `model-swap 150 <= spawners 180 (+90 for the controllers) <= gate 300`, and a step
    # whose worst case is three hidden sums cannot take part in that arithmetic.
    overall = contract.deadline(wait_deadline)

    say = lambda line=None: print(line or "", flush=True)  # noqa: E731
    say(
        f"model_swap: target={value} entity={entity} "
        f"marker={marker} {'present' if present else 'absent'}"
    )

    world = backend()

    def fail(reason: str, code: int = 10) -> int:
        contract.write(verdict_dir, slot, False, reason)
        say(f"model_swap: FAIL {reason}")
        return code

    try:
        # 1. The description must be the target's. The old publisher is already dead, so
        #    this is a wait and not a race.
        say(f"model_swap: waiting up to {wait_deadline:.0f} s for /robot_description")
        try:
            world.wait_description(marker, present, overall)
        except contract.Timeout as timeout:
            return fail(f"description-not-ready {one_line(timeout)}")
        if Stop.asked:
            return 143
        say("model_swap: /robot_description carries the target end effector")

        # 2. Gazebo, because a spawn into nothing is the failure the deadline would
        #    otherwise report as a model problem.
        try:
            world.wait_gazebo(overall)
        except contract.Timeout as timeout:
            return fail(f"gazebo-not-ready {one_line(timeout)}")
        if Stop.asked:
            return 143
        say("model_swap: gazebo is up")

        # 3 and 4. Remove the old robot and put the new one in — as one **retried** operation,
        #    because gazebo answers "entity pushed to spawn queue, but spawn service timed out
        #    waiting for entity to appear" without the spawn having failed (measured, run 3 of
        #    this driver): the queue is ahead of the world, and asking again after a delete is
        #    what settles it. Delete-then-spawn is idempotent, so a retry cannot duplicate a
        #    robot; the attempts are bounded by the step's own deadline and by `SPAWN_ATTEMPTS`,
        #    and the count is in the verdict so a flaky run is visible rather than absorbed.
        attempts = 0
        spawn_error = ""
        while attempts < SPAWN_ATTEMPTS:
            attempts += 1
            if Stop.asked:
                return 143
            try:
                world.delete(entity, min(overall, contract.deadline(DELETE_DEADLINE_S)))
                if Stop.asked:
                    return 143
                world.spawn(entity, min(overall, contract.deadline(spawn_deadline)))
                spawn_error = ""
                break
            except contract.Timeout as timeout:
                spawn_error = f"delete-timeout {one_line(timeout)}"
            except RuntimeError as error:
                spawn_error = f"spawn-failed {one_line(error)}"
            say(f"model_swap: attempt {attempts} did not land ({spawn_error}); retrying")
            if attempts < SPAWN_ATTEMPTS and not contract.expired(overall):
                time.sleep(min(2.0, contract.remaining(overall)))
            if contract.expired(overall):
                break
        if spawn_error:
            return fail(spawn_error)

        # 5. Corroborate if the world will answer. A `False` here is a real failure — the
        #    spawner said yes and the world disagrees — while `None` is "this stack advertises
        #    no world query", which is recorded rather than treated as one.
        try:
            corroborated = world.corroborate(entity, overall)
        except contract.Timeout:
            corroborated = None
        if corroborated is False:
            return fail(f"entity-not-present {entity}")
        detail = (
            f"spawned {entity} for {value}"
            if corroborated
            else f"spawned {entity} for {value} (world query unavailable)"
        )
        contract.write(verdict_dir, slot, True, f"{detail} attempts={attempts}")
        say(f"model_swap: {entity} is in the world for {value}")
        return 0
    finally:
        with contextlib.suppress(Exception):
            world.shutdown()  # type: ignore[attr-defined]


def one_line(error: Exception) -> str:
    """Detail for a verdict: one line, because a reader splits on whitespace."""
    return " ".join(str(error).split())


if __name__ == "__main__":
    sys.exit(main())
