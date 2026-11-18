# Finding — the first real swap: criteria 1 and 2 hold, and two waits were missing

**Date:** 18 Nov 2026 · **Owner:** Adil · **Status:** **measured** — `run-swap.sh` run 9
(`pal-findings/runs/cake-swap-9/record.jsonl`), with runs 6, 7 and 8 kept for the failures they
show · **Answers:** ledger N.4

## What held

Eight slots, real ROS, one apply over the admin socket, `pal-gripper → pal-noee`:

| check | measured |
| --- | --- |
| the closure's prediction | `unchanged [gz]`, `changed [gs1 gs2 mg model-swap pm2 rsp spawners]` |
| the transaction | `COMPLETED` in 130 ms (this script's clock, `docker` included) |
| **criterion 1** | `gzserver` pid **171 → 171**; every other slot went generation 1 → 2, `gz` stayed 1 |
| **criterion 2** | the five no-EE controllers active, *exactly* the expected set — the two gripper controllers are gone |
| the description | answers, and the gripper link is **absent** from it |
| MoveIt's own answer | `probe-plan-check.py arm_right_7_link arm_right` → IK and plan both answered |
| clean boot | the same chain produced the seven gripper controllers before the swap |

That is the demo's headline claim, measured: a live end-effector swap with the world's process
untouched, the affected set derived by the engine, and the target's controllers and planning model
in place afterwards.

## What the run found

**F1 — the `rswap-2` flake reproduced, and a longer deadline is not its fix.** Run 6's boot:
`spawners refused — fail missing=joint_state_broadcaster`. The slot log shows
`spawner_gripper_left_controller: waiting for service /controller_manager/list_controllers` while
its siblings activated. Seven spawners start at once and each runs its own DDS discovery against a
`controller_manager` that is still forming; the ones that lose the race wait forever (no retry), so
this is a **discovery** failure and not a slow controller. The fix is a predicate, not a longer
budget: `spawner_step.py` now waits for `/controller_manager/list_controllers` to be *discoverable*
before it starts PAL's launch. The stall that `TIMING-swap-vs-relaunch.md` recorded as "2 of 8
swaps" is therefore a missing readiness check, reproducible on demand, and it is now named by the
step instead of being absorbed by a timing predicate.

**F2 — the shutdown drain gives up on six of eight launch-backed slots.** After a clean shutdown the
container still had `gzserver`, `robot_state_publisher`, `move_group` and `play_motion2`. The
resident's own shutdown line is the evidence:

```text
plan-resident: shutdown drain barrier_violations=0 deadline_exhausted=6 destroyed_after_drain=0
               destroyed_before_drain=0 drained=2 live=8 members=8 quiesce_calls=8
               quiesced_or_inactive=2 required=8
```

`quiesce_calls=8` and `deadline_exhausted=6`: every slot was asked to quiesce, six did not finish in
time. Each slot's `prepare_quiesce` waits for its module thread to report stopped — and that thread
first terminates and reaps its child, i.e. it waits out a `ros2 launch` tree's teardown. On this
build the wait is bounded per slot by `QUIESCE_DEADLINE_NS` (30 s) but the *loop* that decides is a
fixed iteration count, and the drain as a whole is bounded by `cake_epoch::DRAIN_BUDGET`
(65 536 polls) — so eight launch-backed slots exhaust it where the three-slot placement probe did
not (`pal-findings/runs/placement-14` drained cleanly).

**This is not the swap path.** A transaction's quiesce succeeded in every run that swapped, so
criteria 1–2 do not depend on it. It is a shutdown-path bound, it belongs upstream, and the driver
now reports it as its own verdict rather than folding it into the swap's: `run-swap.sh` exits **5**
("the swap held, but the shutdown left processes behind") instead of failing or hiding it.

**F3 — two of the driver's own reads sampled instead of waiting.** Both were real and both are the
same mistake the helpers' contract exists to prevent:

- the boot description check asked once and read "no gripper link" for a description that was simply
  not reachable yet (run 8) — it now waits for a URDF to answer *and* for the marker to match;
- after a rollback it read the **swap's own** spawners verdict and concluded the old stack was up —
  it now refuses any verdict older than the call that asks for it (`fresh_verdict_of`). That is the
  same freshness rule `helpers/contract.py` applies to the children, applied to the driver.

**F4 — `RequestRollback` needs a durable target the start Plan is not.** Run 5's rollback answered
`mutation_refused`, `refusal_code 113` = `ROLLBACK_CLASS_BASE (110) + 3` = `TargetNotDurable`: "the
Plan the last commit replaced is not in the durable Plan store". The Plan a resident *adopts at
start* is never committed by the surface, so the first apply has nothing durable to return to. The
driver now commits the active Plan once (a no-op transaction that still `COMPLETED`) before the
swap, which makes it a durable rollback target — recorded as the `rollback-target` row. The demo's
rollback path therefore reads: `apply → (fault) → request-rollback → Plan A` and the driver asserts
it; that assertion is what run 10 must show, because run 9 kept its swap and never rolled back.

## What it changes

- `spawner_step.py` gains the controller-manager discovery predicate (F1); the host suite covers it
  with a stub `ros2` rather than a production knob, and still holds 5/5.
- `run-swap.sh` gains waiting reads and the freshness rule (F3), the warm-up commit (F4), and a
  separate exit code for a shutdown that does not drain (F2).
- **Nothing in Cake.** F2 is written up here for the upstream conversation
  (`shinro-cake#47` is the existing thread; this is a second, smaller ask about the drain bound).

## Open

- A rollback has not been *observed* yet (run 9 needed none). The next run injects the F1 fault
  deliberately and rolls back — that is criterion 3.
- The swap number this driver reports (130 ms apply, + ~40 s of children and waits) is not a
  criterion-4 comparison: criterion 4's numbers are the shell rehearsal's, on the log clock.
  Phase 3 does the min-of-3.

## Reproducing

```bash
cd ~/exchange
./demo-b/run-swap.sh                 # exit 5 on this build: the swap holds, the shutdown does not
./demo-b/run-swap.sh --no-rollback   # exit 4 instead of rolling a failed swap back
```
