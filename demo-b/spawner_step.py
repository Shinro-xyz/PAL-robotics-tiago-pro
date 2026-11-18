#!/usr/bin/python3
"""The `spawners` slot: load the controllers for the new end effector, bounded.

This is the step `rswap-2` argued for. That run's spawner sat at
`waiting for service /controller_manager/list_controllers` with no error and no exit
while six siblings activated; the run still finished inside the good timing range with
six of seven controllers, and only the state-based check (`probe-plan-check.py`, rc=1)
caught it. So this driver:

1. **waits** for `model_swap.py`'s verdict, because a spawner started before the model
   exists is the stall, not a slow controller (freshness is enforced by
   `helpers/contract.py`, so the previous swap's `ok` cannot be mistaken for this one's);
2. runs **PAL's own** `default_controllers.launch.py`, so the parameter files stay PAL's
   and the readiness line is the same one the relaunch baseline reads
   (`timing-report.py`, `../pal-findings/TIMING-swap-vs-relaunch.md`);
3. bounds it — `PER_CONTROLLER_DEADLINE_S` from the launch, `TOTAL_DEADLINE_S` overall —
   and **names the controllers that never arrived** rather than reporting a count;
4. ends the launch tree itself, because `default_controllers.launch.py` never exits (its
   `twist_relay` respawns forever — measured: rc=124 after a 120 s timeout with every
   controller already active).

Exit codes, by design (`../DESIGN-swap-ordering.md`):

| code | meaning |
| --- | --- |
| 0 | every expected controller active; verdict `ok` written |
| 11 | the model swap did not succeed, so no controller was attempted; verdict `fail model-*` |
| 15 | the launch ended or the deadline passed with controllers missing; verdict `fail missing=<names>` |
| 143 | the module asked this step to stop (the transaction is abandoning it); **no verdict** |

The last row is deliberate: a step that is being quiesced must not publish a verdict, or
the next generation's gate could read an `ok` from a swap that was abandoned. The next
run's `spawners.py` writes a fresh one, and freshness is what the readers check.

`SPAWNERS_LAUNCH_CMD` overrides the launched command. It exists for the host test
(`tests/test_helpers.py`) and a deployment must never set it: a demo whose slot table
carries it is not running PAL's launch, and nothing in the verdict would say so.
"""

from __future__ import annotations

import contextlib
import os
import select
import shutil
import signal
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from helpers import contract  # noqa: E402

#: How long PAL's launch gets to die after the stop signal before the process group is
#: killed. The module's own terminate deadline is 20 s (`config.rs`
#: `TERMINATE_DEADLINE_NS`), so this leaves it room to reap us cleanly.
TERM_GRACE_S = 10.0

#: The service the controller manager advertises. The spawners below wait for it
#: themselves, but each has its own DDS discovery and the whole launch starts at once: measured
#: (cake-swap-6) with all seven spawners racing a controller manager that was still forming,
#: `joint_state_broadcaster` and `gripper_left_controller` sat at "waiting for service
#: /controller_manager/list_controllers" and never recovered inside the deadline. That is the
#: same stall `rswap-2` recorded, and a longer deadline does not fix a wait with no retry — the
#: fix is to open the gate only once the service is discoverable from this process.
CONTROLLER_MANAGER_SERVICE = "/controller_manager/list_controllers"

#: How long the advisory controller-manager pre-wait may take, in seconds. Bounded because each
#: `ros2 service list` builds a node and can cost seconds; non-fatal because the spawners wait
#: for the service themselves, so the pre-wait can only improve the odds, never gate the step.
PRE_WAIT_S = 20.0

#: How long one read waits before the loop re-checks the stop request. A blocking read
#: would only notice SIGTERM when its own timeout expired — up to `PER_CONTROLLER_DEADLINE_S`
#: — and the module SIGKILLs a child that misses its 20 s terminate deadline, which would
#: leave PAL's launch tree running under a slot that no longer exists.
STOP_POLL_S = 0.2

#: The launch PAL's controller configuration owns, with the value under test.
def pal_launch(value: str) -> list[str]:
    """The command this step runs when the slot's configuration does not override it."""
    return [
        "ros2",
        "launch",
        "tiago_pro_controller_configuration",
        "default_controllers.launch.py",
        f"end_effector_right:={value}",
        f"end_effector_left:={value}",
        "use_sim_time:=True",
    ]


def launch_command(value: str) -> list[str]:
    """The argv to start: PAL's launch, or the test's stand-in."""
    override = os.environ.get("SPAWNERS_LAUNCH_CMD")
    if override:
        return override.split("\x1f") if "\x1f" in override else override.split()
    return pal_launch(value)


def wait_for_service(service: str, until: float, stop_check) -> None:
    """Wait until `service` is in the node's service list, or the deadline passes.

    `ros2 service list` rather than rclpy: this step already spawns the launch, one CLI poll
    every couple of seconds is cheaper than a second participant, and `--no-daemon` is required
    in this container (`ros2` otherwise answers `xmlrpc.client.Fault: !rclpy.ok()`).
    """
    ros2 = shutil.which("ros2") or "/opt/ros/humble/bin/ros2"
    while True:
        stop_check()
        with contextlib.suppress(OSError, subprocess.TimeoutExpired):
            done = subprocess.run(  # noqa: S603 - a fixed argv, no shell
                [ros2, "service", "list", "--no-daemon"],
                capture_output=True,
                text=True,
                timeout=8.0,
                check=False,
            )
            if service in done.stdout:
                return
        if contract.expired(until):
            raise contract.Timeout(f"{service} was not discoverable within the pre-wait budget")
        time.sleep(min(2.0, contract.remaining(until)))


class Output:
    """Line-at-a-time reader over a child's merged stdout/stderr.

    `select` rather than a reader thread: this process is one of eight children of a
    resident that is mid-transaction, and a thread would also have to be joined before
    the process group can be killed with confidence.
    """

    def __init__(self, stream) -> None:
        self._fd = stream.fileno()
        self._buffer = b""
        os.set_blocking(self._fd, False)

    def readline(self, timeout: float) -> str | None:
        """One line, `None` if the timeout passed first, `""` at end of file."""
        while b"\n" not in self._buffer:
            ready, _, _ = select.select([self._fd], [], [], max(0.0, timeout))
            if not ready:
                return None
            chunk = os.read(self._fd, 4096)
            if not chunk:
                return ""
            self._buffer += chunk
        line, _, self._buffer = self._buffer.partition(b"\n")
        return line.decode("utf-8", "replace")


def terminate_group(proc: subprocess.Popen) -> None:
    """Stop the launch tree: SIGTERM to its own session, then SIGKILL at the grace.

    The launch was started with `start_new_session=True`, so its process group is ours
    and `killpg` reaches the nodes it started. Signalling only the launch would leave
    whatever it owns running, and those nodes would then fight the incoming generation.
    """
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    at = contract.deadline(TERM_GRACE_S)
    while proc.poll() is None and not contract.expired(at):
        time.sleep(0.05)
    if proc.poll() is None:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(proc.pid, signal.SIGKILL)
        with_suppressed_wait(proc)


def with_suppressed_wait(proc: subprocess.Popen) -> None:
    """`wait()` that does not raise if the child is already gone."""
    with contextlib.suppress(subprocess.TimeoutExpired):
        # SIGKILL to the group has already been sent; a child that still has not been
        # reaped after it is the kernel's problem, not this step's, and blocking on it
        # would be exactly the unbounded wait this file exists to remove.
        proc.wait(timeout=TERM_GRACE_S)


def main() -> int:
    started = time.time()
    verdict_dir = contract.env("VERDICT_DIR")
    slot = os.environ.get("SLOT", "spawners")
    value = contract.env("TARGET_EE")
    expected = [name for name in contract.env("EXPECTED_CONTROLLERS").split(",") if name]
    activations = contract.env_int("EXPECTED_ACTIVATIONS")
    if activations != len(expected):
        raise SystemExit(
            f"spawner_step.py: EXPECTED_ACTIVATIONS={activations} but "
            f"EXPECTED_CONTROLLERS names {len(expected)} controllers"
        )
    wait_verdict = contract.env("WAIT_VERDICT")
    wait_deadline = contract.env_seconds("WAIT_DEADLINE_S")
    per_controller = contract.env_seconds("PER_CONTROLLER_DEADLINE_S")
    total = contract.env_seconds("TOTAL_DEADLINE_S")

    say = lambda line=None: print(line or "", flush=True)  # noqa: E731

    # The stop request is honoured by every wait in this step, not only by the launch loop: a
    # step that spends its whole budget waiting for a service must still exit when the
    # transaction abandons it.
    stopped = {"asked": False}

    def on_stop(_signal, _frame):
        stopped["asked"] = True

    def stopped_check() -> None:
        if stopped["asked"]:
            say("spawner_step: stop requested before the launch; exiting without a verdict")
            raise SystemExit(143)

    signal.signal(signal.SIGTERM, on_stop)
    signal.signal(signal.SIGINT, on_stop)

    # 1. The model must exist before a controller can be loaded into it.
    reader = contract.VerdictReader(verdict_dir, wait_verdict, not_before=started)
    say(f"spawner_step: waiting up to {wait_deadline:.0f} s for {wait_verdict} to succeed")
    try:
        ok, detail = reader.wait(contract.deadline(wait_deadline))
    except contract.Timeout as timeout:
        say(f"spawner_step: {timeout}")
        contract.write(verdict_dir, slot, False, f"model-not-ready {detail_text(timeout)}")
        return 11
    if not ok:
        say(f"spawner_step: {wait_verdict} failed: {detail}")
        contract.write(verdict_dir, slot, False, f"model-failed {detail}")
        return 11
    say(f"spawner_step: {wait_verdict} succeeded ({detail})")

    # 2. The controller manager should be discoverable *before* the spawners start, or they race
    #    its discovery and some of them wait forever (measured: `missing=joint_state_broadcaster`,
    #    the `rswap-2` stall). This wait is **advisory and bounded**: `ros2 service list` builds a
    #    node per call and each call can cost seconds on a busy host, so an unbounded pre-wait
    #    eats the controller budget it is meant to protect (measured: 145 s of a 45 s budget in
    #    one run). Bounded at PRE_WAIT_S and non-fatal, it can only improve the odds — the
    #    spawners themselves still wait for the service, exactly as they did before this existed.
    # The controller budget starts now and is what the pre-wait is measured against.
    overall_controller = contract.deadline(total)
    pre_wait = min(PRE_WAIT_S, contract.remaining(overall_controller))
    say(f"spawner_step: pre-wait up to {pre_wait:.0f} s for {CONTROLLER_MANAGER_SERVICE}")
    try:
        wait_for_service(CONTROLLER_MANAGER_SERVICE, contract.deadline(pre_wait), stopped_check)
        say("spawner_step: the controller manager is discoverable")
    except contract.Timeout as timeout:
        say(f"spawner_step: {timeout}; starting the launch anyway")

    # 3. Run PAL's launch and watch its readiness line.
    cmd = launch_command(value)
    say(f"spawner_step: launching {' '.join(cmd)}")
    proc = subprocess.Popen(  # noqa: S603 - the argv is this slot's configuration
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
        bufsize=0,
    )
    output = Output(proc.stdout)

    seen: list[str] = []
    # Both budgets are measured from the launch, not from the start of the step: a pre-wait that
    # consumed them would leave the launch no time at all.
    launch_at = contract.deadline(per_controller)
    overall = contract.deadline(total + PRE_WAIT_S)
    while True:
        if stopped["asked"]:
            say("spawner_step: stop requested; ending the launch tree without a verdict")
            terminate_group(proc)
            return 143
        missing = [name for name in expected if name not in seen]
        if not missing:
            say(f"spawner_step: all {activations} controllers active")
            terminate_group(proc)
            contract.write(verdict_dir, slot, True, f"activated {activations} controllers")
            return 0
        limit = min(launch_at, overall)
        if contract.expired(limit):
            terminate_group(proc)
            contract.write(verdict_dir, slot, False, f"missing={','.join(missing)}")
            say(f"spawner_step: DEADLINE with {activations - len(missing)}/{activations} active; "
                f"missing {', '.join(missing)}")
            return 15
        line = output.readline(timeout=min(STOP_POLL_S, contract.remaining(limit)))
        if line == "":
            # The launch ended on its own. That is not a deadline; it is a refusal.
            code = proc.wait()
            missing = [name for name in expected if name not in seen]
            terminate_group(proc)
            contract.write(
                verdict_dir, slot, False, f"launch-exited rc={code} missing={','.join(missing)}"
            )
            say(f"spawner_step: the launch exited rc={code} with {len(seen)}/{activations} active; "
                f"missing {', '.join(missing)}")
            return 15
        if line is None:
            continue
        say(line)
        for name in contract.controller_names(line):
            if name not in seen:
                seen.append(name)
                say(f"spawner_step: activated {name} ({len(seen)}/{activations})")


def detail_text(error: Exception) -> str:
    """One line of detail for a verdict, without newlines a reader would split on."""
    return " ".join(str(error).split())


if __name__ == "__main__":
    sys.exit(main())
