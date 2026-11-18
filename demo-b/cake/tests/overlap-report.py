#!/usr/bin/env python3
"""O.1's arithmetic: what the transaction actually does to one slot's children.

The question this answers changed when it was measured. The prediction (from
reading the creates loop alone, `composition.rs:1620-1682`) was that the incoming
generation is forked while the retiring one is still running, so one slot would
hold two live children for the length of the swap. The stamps say the opposite,
and the code says why: the transaction's phases are ordered

    QUIESCING   `prepare_quiesce` on every affected slot, which waits until that
                slot's module thread has stopped — and that thread terminates,
                kills at the deadline and *reaps* its child before it can report
                stopped (`payload/src/supervisor.rs`: `pump_output` →
                `terminate_child` → `reap_child` → `record_exit` → `finish`).
    ACTIVATING  `bring_up_incoming` forks the incoming children.

so **no slot ever holds two live children.** What the slot holds twice, for the
duration of the transaction, is the module *instance* — which is exactly the
bound the multi-instance payload fork opened, and exactly why it was needed.

Two numbers come out of this, and they are the two the swap's ordering design
(ledger O.2) needs:

1. `stop-before-start` — per recreated slot, incoming fork minus retiring exit.
   Positive means the old child was gone first: no two `robot_state_publisher`s,
   no two TF broadcasters, no two `move_group`s, ever. Negative means they
   overlapped, and for a real swap that is the double-publisher hazard.
2. `start wave` — how far apart the *first* and *last* incoming child started.
   Every incoming child is created in one loop at one phase, so the incoming
   generation of all six PAL slots starts as a wave within this width. That is
   the number the per-child readiness predicates have to tolerate, because the
   engine orders nothing inside it.

And the order, from the incoming PIDs rather than the clock: the creates loop is
single-threaded, so PIDs ascend in fork order, and the loop walks the Plan's own
slot order.

Exit codes: 0 every property held, 1 a property failed.
"""

from __future__ import annotations

import argparse
import re
import sys

STAMP = re.compile(r"^(fork|exit) (\S+) (\d+) (\d+)\.(\d+)$")


def read_stamps(path: str) -> dict[str, list[tuple[str, int, float]]]:
    """tag -> [(kind, pid, seconds)] in file order."""
    out: dict[str, list[tuple[str, int, float]]] = {}
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            match = STAMP.match(line.strip())
            if not match:
                continue
            kind, tag, pid, whole, frac = match.groups()
            seconds = int(whole) + int(frac.ljust(6, "0")[:6]) / 1_000_000
            out.setdefault(tag, []).append((kind, int(pid), seconds))
    return out


def one(
    stamps: dict[str, list[tuple[str, int, float]]], tag: str, kind: str
) -> tuple[int, float] | None:
    for found_kind, pid, seconds in stamps.get(tag, []):
        if found_kind == kind:
            return pid, seconds
    return None


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--stamps", required=True)
    parser.add_argument(
        "--tag",
        action="append",
        default=[],
        metavar="SLOT=RETIRING:INCOMING",
        help="a recreated slot and the two run-tags its generations carry",
    )
    parser.add_argument(
        "--plan-order",
        required=True,
        help="the candidate Plan's slot names, in Plan order, space separated",
    )
    parser.add_argument(
        "--unchanged",
        default="",
        help="slots the transaction must leave alone, space separated",
    )
    parser.add_argument(
        "--wave-bound-ms",
        type=float,
        default=2000.0,
        help="how wide the start wave may be before it is called a failure",
    )
    args = parser.parse_args()

    stamps = read_stamps(args.stamps)
    plan_order = args.plan_order.split()
    unchanged = args.unchanged.split()

    pairs: list[tuple[str, str, str]] = []
    for spec in args.tag:
        slot, _, tags = spec.partition("=")
        retiring, _, incoming = tags.partition(":")
        if not slot or not retiring or not incoming:
            print(f"FAIL --tag '{spec}' is not SLOT=RETIRING:INCOMING", file=sys.stderr)
            return 1
        pairs.append((slot, retiring, incoming))

    failures: list[str] = []
    gaps: dict[str, float] = {}

    for slot, retiring, incoming in pairs:
        old = one(stamps, retiring, "exit")
        new = one(stamps, incoming, "fork")
        if old is None:
            failures.append(
                f"{slot}: the retiring child (tag {retiring}) recorded no exit — the "
                "transaction did not stop it, which for a swap is the dangerous half"
            )
            continue
        if new is None:
            failures.append(f"{slot}: the incoming child (tag {incoming}) recorded no fork")
            continue
        gap_ms = (new[1] - old[1]) * 1000.0
        gaps[slot] = gap_ms
        print(f"stop-before-start {slot} {gap_ms:+.1f} ms  (retiring {old[0]} exited, incoming {new[0]} forked)")
        if gap_ms <= 0:
            failures.append(
                f"{slot}: the retiring child was still alive when the incoming one forked "
                f"({abs(gap_ms):.1f} ms of overlap). For a supervisor-backed slot that means the "
                "module left its child running through quiesce (the "
                "FLAG_THREAD_STOP_WITHOUT_KILL control), and for a real swap it means two "
                "publishers of the same ROS topics"
            )

    for slot in unchanged:
        forks = [entry for entry in stamps.get(slot, []) if entry[0] == "fork"]
        if len(forks) > 1:
            failures.append(f"{slot}: {len(forks)} forks under an unchanged tag — it was touched")
        elif not forks:
            print(f"note {slot} has no stamp: a child that predates the stamp file is what an")
            print("     untouched slot is supposed to look like")

    # The start wave: every incoming child forks in one loop at one phase.
    incoming_forks: list[tuple[str, int, float]] = []
    for slot, _, incoming in pairs:
        found = one(stamps, incoming, "fork")
        if found is not None:
            incoming_forks.append((slot, found[0], found[1]))
    if incoming_forks:
        ordered = sorted(incoming_forks, key=lambda item: item[1])
        width_ms = (ordered[-1][2] - ordered[0][2]) * 1000.0
        print(f"start wave {width_ms:.1f} ms  ({' -> '.join(slot for slot, _, _ in ordered)})")
        if width_ms > args.wave_bound_ms:
            failures.append(
                f"the start wave is {width_ms:.1f} ms wide, over the {args.wave_bound_ms:.0f} ms "
                "bound: for real children the fork+exec cost is what a readiness predicate "
                "must tolerate, and this one has grown past what the fixture can excuse"
            )
        measured = [slot for slot, _, _ in ordered]
        expected = [slot for slot in plan_order if slot in {slot for slot, _, _ in pairs}]
        print(f"order plan     {' '.join(expected)}")
        print(f"order measured {' '.join(measured)}  (pids {' '.join(str(pid) for _, pid, _ in ordered)})")
        if measured != expected:
            failures.append(
                "fork order does not follow the Plan's slot order (plan "
                f"{' '.join(expected)}, measured {' '.join(measured)})"
            )

    if not pairs:
        failures.append("no --tag was given, so nothing was measured")

    if gaps:
        print(f"gap min {min(gaps.values()):+.1f} ms  max {max(gaps.values()):+.1f} ms  over {len(gaps)} recreated slot(s)")
    print("")
    if failures:
        for failure in failures:
            print(f"FAIL {failure}")
        return 1
    print(f"all properties held ({len(pairs)} recreated slot(s), no two live children at any point)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
