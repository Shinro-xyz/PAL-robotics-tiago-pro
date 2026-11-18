#!/usr/bin/python3
"""Stand in front of a PAL launch until the swap says the world is ready.

Why this exists: `mg`, `pm2`, `gs1` and `gs2` are configured for the target end
effector, and the transaction gives every changed slot's child to the world in the same
millisecond wave (`../FINDING-transaction-ordering.md`: start wave 0.0–0.1 ms) with
nothing sequencing them. But those four slots' children are **PAL's own launch files**,
which have no idea a swap is happening and cannot wait for a file of ours. So the wait
has to be a process in front of them — this one — and it must not survive as an extra
layer: it `exec`s the command it was given, so the module's child *is* PAL's launch when
the gate opens.

The gate writes a verdict **only when it refuses**, under its own name (`SLOT`), so a
driver can tell "this slot never started" from "this slot started and is running". On
success it writes nothing and becomes the launch: a gate that published `ok` would be
claiming something about a node it no longer supervises.

Exit codes: 13 (the wait failed), 2 (usage), and otherwise the launch's own, because
`exec` makes the process the launch.

Configuration (all of it in the slot's environment, so it shows in a Plan diff):

| key | meaning |
| --- | --- |
| `VERDICT_DIR` | where the step verdicts are written |
| `WAIT_VERDICT` | the step whose `ok` opens this gate (`spawners`) |
| `WAIT_DEADLINE_S` | how long to wait before refusing |
| `SLOT` | this slot's name, used only to name the failure |

`WAIT_VERDICT_ANY=1` waits for *any* of a comma list; it is here because `pm2` may be
gated on either the spawners or (later) on the model step alone, and a table that grows
a third step should not need a second wrapper.
"""

from __future__ import annotations

import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from helpers import contract  # noqa: E402


def become(argv: list[str]) -> None:
    """Replace this process with `argv`: no shell, no lingering layer.

    `execvp` is the point of this file, not an accident: the module supervises one
    child, and the child it should be supervising once the gate opens is PAL's launch.
    The argv reaches the kernel as the configuration's own bytes — there is no shell
    anywhere in this path, which is the opposite of the hazard such a rule names.
    """
    os.execvp(argv[0], argv)  # noqa: S606


def command(argv: list[str]) -> list[str]:
    """The command after `--`, or the whole argv when the separator is absent."""
    if "--" in argv:
        after = argv[argv.index("--") + 1 :]
        if not after:
            raise SystemExit("gated_launch.py: nothing after '--' to launch")
        return after
    if not argv:
        raise SystemExit("gated_launch.py: usage: gated_launch.py [--] COMMAND [ARG ...]")
    return argv


def main(argv: list[str]) -> int:
    slot = os.environ.get("SLOT", "gate")
    verdict_dir = contract.env("VERDICT_DIR")
    waiting_for = [name for name in contract.env("WAIT_VERDICT").split(",") if name]
    deadline_s = contract.env_seconds("WAIT_DEADLINE_S")
    argv = command(argv)

    started = time.time()
    until = contract.deadline(deadline_s)
    refused = None
    while refused is None:
        for name in waiting_for:
            found = contract.VerdictReader(verdict_dir, name, not_before=started).read()
            if found is None:
                continue
            ok, detail = found
            if ok:
                print(f"gated_launch[{slot}]: {name} succeeded ({detail}); launching", flush=True)
                # `exec`, not a subprocess: the module supervises one child, and the child
                # it should be supervising is PAL's launch.
                become(argv)
            refused = f"blocked-by {name}: {detail}"
            break
        if contract.expired(until):
            refused = (
                f"verdict-timeout waiting up to {deadline_s:.0f} s for "
                f"{','.join(waiting_for)} since this gate started"
            )
        elif refused is None:
            time.sleep(min(0.05, contract.remaining(until)))

    print(f"gated_launch[{slot}]: {refused}; not launching", flush=True)
    contract.write(verdict_dir, slot, False, refused)
    return 13


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
