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

#: How long the *retry* pass gets, measured from when the launch gave up rather than taken out
#: of the launch's leftovers. A launch that failed because the manager was silent has already
#: spent the whole controller budget by the time it reports, so a retry sharing it has none left
#: (measured, cake-swap-21: `retrying 7 controller(s)` followed immediately by `DEADLINE with
#: 0/7 active`).
RETRY_BUDGET_S = 90.0

#: How long one read waits before the loop re-checks the stop request. A blocking read
#: would only notice SIGTERM when its own timeout expired — up to `PER_CONTROLLER_DEADLINE_S`
#: — and the module SIGKILLs a child that misses its 20 s terminate deadline, which would
#: leave PAL's launch tree running under a slot that no longer exists.
STOP_POLL_S = 0.2

#: The spawner binary PAL's own launch runs, addressed directly for the retry path below.
#: PAL's launch stays the thing that loads the controllers — its parameter files stay
#: authoritative — and the retry only re-runs the one controller the discovery race left
#: behind.
SPAWNER_BIN = "/opt/ros/humble/lib/controller_manager/spawner"

#: How long one *retried* spawner gets to find the controller manager, and to wait for its
#: service call. The launch's seven spawners start together and each does its own discovery;
#: the loser waits forever for `/controller_manager/list_controllers` rather than failing
#: (measured: `missing=joint_state_broadcaster`, and the rehearsal's `rswap-2`; the whole afternoon's
#: runs are summarised in `FINDING-swap-clock-2026-11-19.md`).
#: What such a spawner needs is a fresh process with its own view of discovery and a deadline,
#: not a longer wait inside the process that already lost. Both defaults in the CLI are
#: deliberately larger; these two are the *failure* budget, so a retry cannot swallow the
#: step's remaining time.
RETRY_MANAGER_TIMEOUT_S = 10.0
RETRY_SERVICE_TIMEOUT_S = 20.0

#: How long one `ros2 service list` poll may take before its whole process group is killed.
#: This is the *hard* bound the pre-wait relies on: the CLI builds a node per call and can take
#: seconds, and a call that overruns must cost `CLI_BUDGET_S` and not the step's remaining time.
CLI_BUDGET_S = 8.0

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


def retry_controller(names: list[str], overall: float, say, stop_check) -> dict[str, float]:
    """Run ONE spawner for every controller the launch left behind, bounded by `overall`.

    Returns the ROS stamp of the readiness line for each name that activated. Names absent
    from the mapping did not activate.

    Readiness is the *line*, the same predicate the launch path uses, not the exit code:
    PAL's spawner exits 0 having said nothing about whether it activated.

    **One process for all of them, not one per name.** `spawner` takes a list and resolves the
    controller manager once; a process per name pays the discovery and the two timeouts again
    each time, which turned a five-controller straggle into ~150 s (the run is summarised in
    `FINDING-swap-clock-2026-11-19.md`). The
    timeouts below are the failure budget, so a spawner that cannot find the manager fails
    fast and says so.

    This exists for one measured failure mode: seven spawners start at once against a
    controller manager that is still forming, six activate, and the seventh waits forever on
    `/controller_manager/list_controllers` — no error, no exit, no verdict
    (`missing=joint_state_broadcaster`; the rehearsal saw the same stall in
    `rswap-2`). A retry is a new process with a new discovery attempt, which is what the loser
    needs; the process that lost cannot be talked into retrying.
    """
    cmd = [
        SPAWNER_BIN,
        *names,
        "--controller-manager",
        "controller_manager",
        "--controller-manager-timeout",
        f"{RETRY_MANAGER_TIMEOUT_S:.0f}",
        "--service-call-timeout",
        f"{RETRY_SERVICE_TIMEOUT_S:.0f}",
    ]
    say(f"spawner_step: retrying {len(names)} controller(s): {' '.join(cmd)}")
    # A deployment without the binary is a deployment fault, named like the others: the retry
    # improves a step that already has a verdict path, so it must never be the thing that turns
    # a named deadline into a traceback (the host suite has no ROS).
    if not os.path.exists(SPAWNER_BIN):
        say(f"spawner_step: cannot retry {', '.join(names)}: {SPAWNER_BIN} is not in this deployment")
        return {}
    try:
        proc = subprocess.Popen(  # noqa: S603 - a fixed argv from this file's own constants
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            start_new_session=True,
            bufsize=0,
        )
    except OSError as error:
        say(f"spawner_step: cannot retry {', '.join(names)}: {error}")
        return {}
    output = Output(proc.stdout)
    activated: dict[str, float] = {}
    while not contract.expired(overall):
        # A step that has been asked to stop must not write a verdict: the reader would
        # accept it as this generation's answer (freshness is mtime, and mtime moves),
        # which is exactly how the fault run's revert read the aborted swap's failure as
        # its own — see W6 in `FINDING-swap-clock-2026-11-19.md`. `stop_check` raises
        # SystemExit(143) here.
        stop_check()
        line = output.readline(timeout=min(STOP_POLL_S, contract.remaining(overall)))
        if line is None:
            continue
        if line == "":
            break
        say(line)
        for name in contract.controller_names(line):
            if name in names:
                stamped = contract.log_stamp(line)
                activated[name] = stamped if stamped is not None else time.time()
    terminate_group(proc)
    with_suppressed_wait(proc)
    return activated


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
    # Elapsed, on this step's own clock, for the lines that mark a phase. The slot's log is kept
    # as evidence and it is the only place the *inside* of a step is visible: one run showed a
    # 150 s gap between the model verdict and the launch's first node and the log could not say
    # which line it happened between (W1 in `FINDING-swap-clock-2026-11-19.md`).
    mark = lambda line: print(f"spawner_step: t+{time.time() - started:.1f}s {line}", flush=True)  # noqa: E731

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
    mark(f"the model verdict is in ({wait_verdict})")

    # 2. No gate in front of the spawners, and that is a measurement, not an omission. The
    #    controller manager lives inside `gzserver` (gazebo_ros2_control) and is silent while the
    #    new model loads, so three probes were tried and two were lies: `ros2 service list` lists
    #    the service throughout the silence (cake-swap-21: eight spawners logging `Failed getting a
    #    result ... in 10.0`, all seven missing), and `ros2 control list_controllers` never
    #    answered at all in the window even when the manager was fine — one run waited its
    #    whole 60 s budget and the launch then activated in 4.7 s. What *does* work is the launch's
    #    own retries (`Attempt 1 of 3` in PAL's spawner) plus the bounded retry pass below, which
    #    is a fresh process with a fresh discovery attempt.

    # 3. Run PAL's launch and watch its readiness line.
    cmd = launch_command(value)
    say(f"spawner_step: launching {' '.join(cmd)}")
    mark("launching")
    proc = subprocess.Popen(  # noqa: S603 - the argv is this slot's configuration
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
        bufsize=0,
    )
    output = Output(proc.stdout)

    seen: list[str] = []
    #: The ROS stamp of the last `Configured and activated` line that completed the set —
    #: criterion 4's end predicate. The relaunch baseline reads the same stamp off the same
    #: line (`../pal-findings/timing-report.py`), so both sides are timed on one clock rather
    #: than one being timed against a poller. It travels in the verdict because the driver
    #: never sees this child's output, only the verdict file; it stays `None` when the line
    #: carried no ROS header (the host suite's stub launch) and the driver then records the
    #: wait as unmeasured instead of inventing a number.
    activated_at: float | None = None
    # Both budgets are measured from the launch, not from the start of the step: a pre-wait that
    # consumed them would leave the launch no time at all.
    launch_at = contract.deadline(per_controller)
    # The launch's own budget, measured from the launch; the retry below gets its own
    # (`RETRY_BUDGET_S`) because a launch that failed on a silent manager has already spent
    # this one.
    overall = contract.deadline(total)
    while True:
        if stopped["asked"]:
            say("spawner_step: stop requested; ending the launch tree without a verdict")
            terminate_group(proc)
            return 143
        missing = [name for name in expected if name not in seen]
        if not missing:
            say(f"spawner_step: all {activations} controllers active")
            mark("all active")
            terminate_group(proc)
            return finish_ok(verdict_dir, slot, activations, activated_at, "")
        limit = min(launch_at, overall)
        if contract.expired(limit):
            # A partial set is the discovery race, not a missing controller: retry what the
            # launch left behind, one process at a time, inside the step's overall deadline.
            # The verdict is still read off PAL's own parameter files in the launch's own
            # readiness line, and it is only a failure if the retry cannot activate them either.
            missing, retried_at = retry_stragglers(missing, say, stopped_check)
            terminate_group(proc)
            if missing:
                contract.write(verdict_dir, slot, False, f"missing={','.join(missing)}")
                say(f"spawner_step: DEADLINE with {activations - len(missing)}/{activations} "
                    f"active; missing {', '.join(missing)}")
                return 15
            say(f"spawner_step: all {activations} controllers active after the retry")
            return finish_ok(
                verdict_dir, slot, activations, retried_at or activated_at, " (retried stragglers)"
            )
        line = output.readline(timeout=min(STOP_POLL_S, contract.remaining(limit)))
        if line == "":
            # The launch ended on its own. That is not a deadline; it is a refusal — but the
            # same retry applies, because a spawner that gave up on discovery can take the
            # launch with it while the controller itself is perfectly loadable.
            code = proc.wait()
            missing = [name for name in expected if name not in seen]
            terminate_group(proc)
            missing, retried_at = retry_stragglers(missing, say, stopped_check)
            if not missing:
                say(f"spawner_step: all {activations} controllers active after the retry "
                    f"(the launch had exited rc={code})")
                return finish_ok(
                    verdict_dir,
                    slot,
                    activations,
                    retried_at or activated_at,
                    " (retried after launch exit)",
                )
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
                stamped = contract.log_stamp(line)
                if stamped is not None:
                    activated_at = stamped
                say(f"spawner_step: activated {name} ({len(seen)}/{activations})")


def finish_ok(
    verdict_dir: str,
    slot: str,
    activations: int,
    activated_at: float | None,
    note: str,
) -> int:
    """Write the success verdict, carrying the ROS stamp criterion 4 is measured to.

    One place, because the stamp is the one field a reader must be able to trust across the
    three ways this step can succeed (launch alone, launch then retry, retry after a launch
    exit), and three copies of a format string is three chances to get it wrong.
    """
    stamp = f" last_activation_at={activated_at:.3f}" if activated_at is not None else ""
    contract.write(verdict_dir, slot, True, f"activated {activations} controllers{stamp}{note}")
    return 0


def retry_stragglers(missing: list[str], say, stop_check) -> tuple[list[str], float | None]:
    """Retry every controller the launch left behind, in one spawner, inside `overall`.

    Returns what is still missing and the ROS stamp of the last activation that succeeded, so
    the caller's success verdict carries the *latest* activation rather than whatever the
    launch phase happened to reach.
    """
    # Its own budget, measured from now: see `RETRY_BUDGET_S`.
    overall = contract.deadline(RETRY_BUDGET_S)
    activated = retry_controller(missing, overall, say, stop_check)
    still = [name for name in missing if name not in activated]
    last = max(activated.values()) if activated else None
    return still, last


def detail_text(error: Exception) -> str:
    """One line of detail for a verdict, without newlines a reader would split on."""
    return " ".join(str(error).split())


if __name__ == "__main__":
    sys.exit(main())
