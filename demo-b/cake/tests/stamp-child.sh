#!/bin/bash
# O.1's instrument — a stub child that records when it started and when it ended.
#
# It is the deployed stub's shape on purpose (`stub-child.sh <lines> <exit-status>
# <hold-units> [run-tag]`), so a slot's tag is still its last argument, a process
# table reads the same way, and the fixture's PID assertions keep working. What it
# adds is one line at each end of its life, appended to `$STAMP_FILE`:
#
#   fork <tag> <pid> <seconds.microseconds>
#   exit <tag> <pid> <seconds.microseconds>
#
# Both stamps are on one clock (bash's EPOCHREALTIME, a builtin — no `date`
# subprocess, because a fork per stamp would cost more than the window being
# measured). Two children forked in one loop therefore compare directly, and the
# difference between one child's `fork` and the other's `exit` is the window in
# which one slot held two live generations.
#
# Resolution, stated rather than discovered by a reader:
#
#   * The `fork` line is written after the interpreter has started (~2-4 ms on
#     this host), so a window computed as exit - fork reads ~3 ms LONG. The stamp
#     is a lower bound on how far apart the two generations were created, and the
#     fixture says so next to the number.
#   * Ordering between two slots does not depend on that clock: the creates loop
#     is single-threaded (`composition.rs:1620-1682`), so the PIDs of the incoming
#     children ascend in the order they were forked. The fixture asserts on the
#     PIDs and uses the clock only for the duration.
#
# The wait is one background `sleep` plus `wait`, because a shell blocked in a
# foreground `sleep` runs its trap only when the sleep returns: the stop signal
# the supervisor sends would be recorded up to a full hold unit late, which is
# precisely the number this script exists to report. `wait` is interruptible.
set -u

lines="${1:-0}"
status="${2:-0}"
hold="${3:-0}"
tag="${4:-untagged}"
stamp="${STAMP_FILE:?stamp-child.sh needs STAMP_FILE in its environment}"

i=0
while [ "$i" -lt "$lines" ]; do
    i=$((i + 1))
    echo "supervisor stub line $i"
done

printf 'fork %s %s %s\n' "$tag" "$$" "$EPOCHREALTIME" >> "$stamp"

recorded=0
record_exit() {
    [ "$recorded" = 1 ] && return
    recorded=1
    printf 'exit %s %s %s\n' "$tag" "$$" "$EPOCHREALTIME" >> "$stamp"
}
# The background `sleep` is killed before the exit line is written: a shell that
# exits leaves it running, and a stray `sleep` in the process table is exactly the
# kind of thing a caller counting orphans would be right to complain about.
trap 'kill "${bg:-0}" 2>/dev/null; record_exit; exit 0' TERM INT HUP

if [ "$hold" -gt 0 ]; then
    # Hold units are the stub child's own (`0.1 s` each). GNU sleep reads a
    # fractional argument, so the conversion is one token and no arithmetic.
    sleep "${hold}e-1" &
    bg=$!
    wait "$bg"
fi

record_exit
exit "$status"
