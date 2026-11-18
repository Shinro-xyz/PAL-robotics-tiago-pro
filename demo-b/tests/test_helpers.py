#!/usr/bin/python3
"""Stress the swap helpers where they can be stressed: everything but ROS.

What is under test is not the ROS calls — those need the container and stay unverified
until O.4 — but the four properties the ordering design rests on, each of which has a
way of being wrong that container time would not diagnose in minutes:

| case | the property | how it fails silently |
| --- | --- | --- |
| `ordering` | model → spawners → gated launch, and never earlier | a consumer starts against the world being replaced |
| `stale-verdict` | the previous swap's verdict is refused | `move_group` starts against a world about to change |
| `deadline-names` | a missing controller is named, not counted | `rswap-2`: 6 of 7 active, "spawned" reads as healthy |
| `teardown` | the launch tree dies with the step, and no verdict is left | the next generation fights ghosts of the last one |
| `atomic-write` | a reader never sees half a verdict | a parse failure that looks like a timeout |

Run it: `python3 demo-b/tests/test_helpers.py` — no ROS, no container, no network.
"""

from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
DEMO = HERE.parent
PYTHON = sys.executable
FAKE_LAUNCH = HERE / "fake_launch.py"

#: The link that exists only when the gripper is fitted — the same marker the slot
#: table carries (`src/pal.rs::EE_MARKER`).
MARKER = "gripper_right_grasping_link"

sys.path.insert(0, str(DEMO))
from helpers import contract  # noqa: E402

BASE_ENV = {
    "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
    "HOME": os.environ.get("HOME") or tempfile.gettempdir(),
    "LANG": "C.UTF-8",
}

CASES: list[tuple[str, Callable[[], None]]] = []


def case(function: Callable[[], None]) -> Callable[[], None]:
    """Register one case, in file order."""
    CASES.append((function.__name__.replace("_", "-"), function))
    return function


def env(**extra: str) -> dict[str, str]:
    """The minimal environment plus what this case's slot configuration declares."""
    return {**BASE_ENV, **{key: str(value) for key, value in extra.items()}}


def start(script: Path, args: list[str], environment: dict[str, str]) -> subprocess.Popen:
    """Run one helper as the module would: its own process, its own environment."""
    return subprocess.Popen(  # noqa: S603 - the argv is this test's own
        [PYTHON, str(script), *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env=environment,
    )


def finish(proc: subprocess.Popen, timeout: float = 30.0) -> tuple[int, str]:
    """Wait for a helper, returning its status and everything it printed."""
    out, _ = proc.communicate(timeout=timeout)
    return proc.returncode, out


def publish_late(path: Path, body: str, after: float) -> None:
    """Publish a description late, the way a starting `robot_state_publisher` would."""

    def publish() -> None:
        time.sleep(after)
        path.write_text(body, encoding="utf-8")

    threading.Thread(target=publish, daemon=True).start()


def stub_ros2(directory: Path, services: list[str]) -> str:
    """A fake `ros2` that answers `service list`, and nothing else.

    `spawner_step.py` waits for the controller manager's service to be *discoverable* before
    it starts PAL's launch (measured: without that wait, spawners race the service's discovery
    and some wait forever). On a host there is no ROS, so the tests supply the one answer that
    wait needs — the real code path, no knob in the production script.
    """
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "ros2"
    body = "#!/bin/sh\n" + "".join(f'echo "{service}"\n' for service in services)
    path.write_text(body, encoding="utf-8")
    path.chmod(0o755)
    return str(directory)


def fail_unless(condition: bool, message: str) -> None:
    """A case fails by raising, so the runner can print where it stopped."""
    if not condition:
        raise AssertionError(message)


@case
def ordering() -> None:
    """model-swap → spawners → gated launch, in that order and never before."""
    with tempfile.TemporaryDirectory() as room:
        root = Path(room)
        verdicts = root / "verdicts"
        verdicts.mkdir()
        fake = root / "fake"
        fake.mkdir()
        bin_dir = stub_ros2(root / "bin", ["/controller_manager/list_controllers"])
        (fake / "gazebo.json").write_text(json.dumps({"models": []}), encoding="utf-8")

        # A description exists at once, but *without* the gripper link: the step must
        # not treat "some description" as "the target's description".
        (fake / "description.urdf").write_text("<robot><link name='arm_right_7_link'/></robot>", encoding="utf-8")

        model_env = env(
            VERDICT_DIR=str(verdicts),
            SLOT="model-swap",
            TARGET_EE="gripper",
            EE_MARKER=MARKER,
            EE_MARKER_PRESENT="1",
            ENTITY="tiago-pro",
            WAIT_DEADLINE_S="10",
            MODEL_SWAP_BACKEND="fake",
            MODEL_SWAP_FAKE_DIR=str(fake),
        )
        publish_late(
            fake / "description.urdf",
            f"<robot><link name='{MARKER}'/></robot>",
            after=0.4,
        )
        started = time.time()
        model = start(DEMO / "model_swap.py", [], model_env)

        spawner_env = env(
            VERDICT_DIR=str(verdicts),
            SLOT="spawners",
            TARGET_EE="gripper",
            EXPECTED_CONTROLLERS="arm_left_controller,arm_right_controller,head_controller,"
            "joint_state_broadcaster,torso_controller",
            EXPECTED_ACTIVATIONS="5",
            WAIT_VERDICT="model-swap",
            WAIT_DEADLINE_S="15",
            PER_CONTROLLER_DEADLINE_S="10",
            TOTAL_DEADLINE_S="20",
            PATH=f"{bin_dir}:{BASE_ENV['PATH']}",
            SPAWNERS_LAUNCH_CMD=f"{PYTHON} {FAKE_LAUNCH} --names "
            "arm_left_controller,arm_right_controller,head_controller,"
            "joint_state_broadcaster,torso_controller --hang",
        )
        spawners = start(DEMO / "spawner_step.py", [], spawner_env)

        model_code, model_out = finish(model)
        fail_unless(model_code == 0, f"model-swap exited {model_code}:\n{model_out}")
        model_verdict = contract.read_verdict(verdicts / "model-swap")
        fail_unless(
            model_verdict is not None and model_verdict[0] is True,
            f"model-swap wrote no ok verdict: {model_out}",
        )
        fail_unless(
            time.time() - started > 0.4,
            "model-swap did not wait for the marked description; it acted on the old one",
        )

        spawner_code, spawner_out = finish(spawners, timeout=60)
        fail_unless(spawner_code == 0, f"spawners exited {spawner_code}:\n{spawner_out}")
        fail_unless(
            "waiting up to 15 s for model-swap" in spawner_out,
            "the spawners step did not wait for the model step",
        )
        spawner_verdict = contract.read_verdict(verdicts / "spawners")
        fail_unless(
            spawner_verdict is not None and spawner_verdict[0] is True,
            f"spawners wrote no ok verdict: {spawner_out}",
        )

        gate_env = env(
            VERDICT_DIR=str(verdicts),
            SLOT="mg",
            WAIT_VERDICT="spawners",
            WAIT_DEADLINE_S="5",
        )
        gate = start(DEMO / "gated_launch.py", ["--", "/bin/echo", "LAUNCHED"], gate_env)
        gate_code, gate_out = finish(gate)
        fail_unless(gate_code == 0, f"the gate exited {gate_code}:\n{gate_out}")
        fail_unless("LAUNCHED" in gate_out, f"the gate did not become its command:\n{gate_out}")
        fail_unless(
            not (verdicts / "mg").exists(), "a gate that opened must not publish a verdict"
        )


@case
def stale_verdict() -> None:
    """A verdict from the previous swap must not open the gate."""
    with tempfile.TemporaryDirectory() as room:
        verdicts = Path(room)
        previous = verdicts / "spawners"
        previous.write_text("ok activated 5 controllers\n", encoding="utf-8")
        past = time.time() - 60
        os.utime(previous, (past, past))

        gate = start(
            DEMO / "gated_launch.py",
            ["--", "/bin/echo", "SHOULD-NOT-RUN"],
            env(VERDICT_DIR=str(verdicts), SLOT="mg", WAIT_VERDICT="spawners", WAIT_DEADLINE_S="1"),
        )
        code, out = finish(gate)
        fail_unless(code == 13, f"the gate accepted a stale verdict (exit {code}):\n{out}")
        fail_unless("SHOULD-NOT-RUN" not in out, "the gate launched on a stale verdict")
        refusal = contract.read_verdict(verdicts / "mg")
        assert refusal is not None, "the gate wrote no refusal"
        fail_unless(refusal[0] is False, f"the gate's verdict is not a refusal: {refusal}")
        fail_unless("verdict-timeout" in refusal[1], f"the failure is not named: {refusal[1]}")

        # The control: the same file, written now, does open it.
        previous.write_text("ok activated 5 controllers\n", encoding="utf-8")
        gate = start(
            DEMO / "gated_launch.py",
            ["--", "/bin/echo", "RAN"],
            env(VERDICT_DIR=str(verdicts), SLOT="mg", WAIT_VERDICT="spawners", WAIT_DEADLINE_S="5"),
        )
        code, out = finish(gate)
        fail_unless(code == 0 and "RAN" in out, f"a fresh verdict did not open the gate:\n{out}")


@case
def deadline_names() -> None:
    """A controller that never activates is named, with the deadline spent."""
    with tempfile.TemporaryDirectory() as room:
        verdicts = Path(room)
        contract.write(verdicts, "model-swap", True, "spawned tiago-pro for gripper")
        bin_dir = stub_ros2(Path(room) / "bin", ["/controller_manager/list_controllers"])

        started = time.time()
        proc = start(
            DEMO / "spawner_step.py",
            [],
            env(
                VERDICT_DIR=str(verdicts),
                SLOT="spawners",
                TARGET_EE="gripper",
                EXPECTED_CONTROLLERS="arm_left_controller,arm_right_controller,head_controller",
                EXPECTED_ACTIVATIONS="3",
                WAIT_VERDICT="model-swap",
                WAIT_DEADLINE_S="5",
                PER_CONTROLLER_DEADLINE_S="2",
                TOTAL_DEADLINE_S="10",
                PATH=f"{bin_dir}:{BASE_ENV['PATH']}",
                SPAWNERS_LAUNCH_CMD=f"{PYTHON} {FAKE_LAUNCH} --names "
                "arm_left_controller,head_controller --never arm_right_controller --hang",
            ),
        )
        code, out = finish(proc, timeout=60)
        elapsed = time.time() - started
        fail_unless(code == 15, f"expected exit 15, got {code}:\n{out}")
        fail_unless(1.5 < elapsed < 8.0, f"the deadline did not bound the wait ({elapsed:.1f} s)")
        verdict = contract.read_verdict(verdicts / "spawners")
        assert verdict is not None, "the step wrote no verdict"
        fail_unless(verdict[0] is False, f"the verdict is not a refusal: {verdict}")
        fail_unless(
            "missing=arm_right_controller" in verdict[1],
            f"the missing controller is not named: {verdict[1]}",
        )
        fail_unless("2/3 active" in out, f"the step did not report what it reached:\n{out}")


@case
def teardown() -> None:
    """SIGTERM to the step kills PAL's launch tree, and leaves no verdict behind."""
    with tempfile.TemporaryDirectory() as room:
        verdicts = Path(room)
        contract.write(verdicts, "model-swap", True, "spawned tiago-pro for gripper")
        bin_dir = stub_ros2(Path(room) / "bin", ["/controller_manager/list_controllers"])
        proc = start(
            DEMO / "spawner_step.py",
            [],
            env(
                VERDICT_DIR=str(verdicts),
                SLOT="spawners",
                TARGET_EE="gripper",
                EXPECTED_CONTROLLERS="arm_left_controller",
                EXPECTED_ACTIVATIONS="1",
                WAIT_VERDICT="model-swap",
                WAIT_DEADLINE_S="5",
                PER_CONTROLLER_DEADLINE_S="30",
                TOTAL_DEADLINE_S="60",
                PATH=f"{bin_dir}:{BASE_ENV['PATH']}",
                SPAWNERS_LAUNCH_CMD=f"{PYTHON} {FAKE_LAUNCH} --grandchild --hang",
            ),
        )
        stream = proc.stdout
        assert stream is not None, "the step must be given a pipe to read"
        grandchild = None
        at = time.time() + 10
        while time.time() < at:
            line = stream.readline()
            if not line:
                break
            if "started grandchild" in line:
                grandchild = int(line.strip().rsplit(" ", 1)[1])
                break
        assert grandchild is not None, "the fake launch never started its grandchild"

        proc.send_signal(signal.SIGTERM)
        code, out = finish(proc, timeout=30)
        fail_unless(code == 143, f"expected exit 143, got {code}:\n{out}")
        fail_unless(
            not (verdicts / "spawners").exists(),
            "a step that was told to stop must not publish a verdict",
        )
        time.sleep(0.3)
        fail_unless(
            not Path(f"/proc/{grandchild}").exists() or _is_zombie(grandchild),
            f"the launch's grandchild ({grandchild}) outlived the step",
        )


@case
def atomic_write() -> None:
    """A reader sees the old verdict or the new one, never a fragment."""
    with tempfile.TemporaryDirectory() as room:
        verdicts = Path(room)
        done = threading.Event()

        def produce() -> None:
            for index in range(300):
                contract.write(verdicts, "spawners", index % 2 == 0, f"round {index}")
            done.set()

        writer = threading.Thread(target=produce)
        writer.start()
        reader = contract.VerdictReader(verdicts, "spawners", not_before=time.time() - 1)
        seen = 0
        while not done.is_set():
            found = reader.read()
            if found is None:
                continue
            fail_unless(isinstance(found[0], bool), f"not a decision: {found}")
            fail_unless(found[1].startswith("round"), f"a fragment was read: {found!r}")
            seen += 1
        writer.join()
        fail_unless(seen > 0, "the reader never saw a verdict")
        fail_unless(not list(verdicts.glob("*.tmp.*")), "a temporary file was left behind")


def _is_zombie(pid: int) -> bool:
    """Whether a pid is a reaped-but-not-yet-collected entry the kernel still lists."""
    try:
        stat = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
    except OSError:
        return False
    fields = stat.rsplit(")", 1)[-1].split()
    return bool(fields) and fields[0] == "Z"


def main() -> int:
    failures = 0
    for name, function in CASES:
        started = time.time()
        try:
            function()
        except Exception as error:  # noqa: BLE001 - a case fails by raising; the report is the point
            failures += 1
            print(f"FAIL {name} ({time.time() - started:.1f}s)")
            print(f"     {error}")
            traceback.print_exc(limit=2)
        else:
            print(f"ok   {name} ({time.time() - started:.1f}s)")
    print()
    print(f"{len(CASES) - failures}/{len(CASES)} cases held")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
