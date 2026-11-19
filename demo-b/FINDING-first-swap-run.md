# Finding — the first real swap: criteria 1 and 2 hold, and two waits were missing

**Date:** 18 Nov 2026, amended 19 Nov · **Owner:** Adil · **Status:** **measured** — `run-swap.sh` run 9
(`pal-findings/runs/cake-swap-9/record.jsonl`) for the swap, run 13 (`runs/cake-swap-13/`) for
criterion 3, with runs 6, 7, 8 and 12 kept for the failures they show · **Answers:** ledger N.4,
and Part 2.5 for the criterion-3 correction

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

## Criterion 3: the fault is named, and the recovery is not there

> **Amended 19 Nov 2026 — the second half of this heading is superseded.** The fault naming
> (§below) stands. The "recovery is not there" conclusion was measured on a *misordered* revert
> path: the rollback had already moved the plan record, so the following re-apply was a no-op.
> A one-shot slot does re-run in every generation, a revert **is** a forward apply, and
> `run-swap.sh --fault` now proves the whole of criterion 3 end to end (exit 6). Details in
> "Amended: what the two probes answered" at the end of this section; the original text is kept
> below unedited so the correction is visible rather than overwritten.

The injection is a Plan whose **expectation** is wrong — `pal-noee-fault` names a controller this
robot cannot activate (`criterion_three_absent_controller`), so nothing about the robot changes and the
transaction commits exactly as it would have. Measured (runs 4, 5, 11 of this driver):

| what criterion 3 asks | measured |
| --- | --- |
| the failed check is **named** | **yes** — `spawners refused — fail missing=criterion_three_absent_controller`, and the record row says the same |
| the transaction is not fooled | **yes** — `apply-plan` `COMPLETED` in 131 ms; the failure is discovered afterwards, which is the whole reason the driver verifies |
| the engine's `RequestRollback` restores the stack | **no** — it answers `COMPLETED`, and then the chain stalls: the `spawners` slot's own log records **one** run, so no new generation of the step slots ever re-ran their children (also measured with `spawners` twice and `model-swap` once in an earlier run) |
| applying the previous Plan restores the stack | **no**, same shape: the revert answers `COMPLETED` and no helper re-runs |

The driver refuses to claim recovery it cannot see: its record has `engine-rollback: false` and
`revert: false`, and it exits 1 ("neither mechanism recovered the stack") rather than reporting a
successful revert. That is the behaviour criterion 3 wants from the *record*; what it exposes is that
the demo has no working revert for a helper chain.

> **Superseded (19 Nov):** that driver shape is gone, and it *was* the bug — the rollback moved the
> plan record before the re-apply could be a real transaction. `engine-rollback` is no longer a row:
> a revert is a forward apply, measured in the amendment below.

**What is established** (measured, not inferred):
- a one-shot step slot does re-run when a transaction *changes its configuration* — run 9 took
  `model-swap` and `spawners` from generation 1 to 2 and both ran again;
- it did **not** re-run after the rollback or after re-applying the previous Plan, in three separate
  runs, and the stale-verdict rule (`fresh_verdict_of`) is what made the driver notice instead of
  trusting an old `ok`.

**What is not established** (as written on 18 Nov): whether the later
generation was created and its child declined to run, or never created at all. This is now closed —
it was **neither** candidate cause below; see the amendment. The evidence is a
missing log line per run, which bounds the question but does not answer it. Two candidate causes are
worth one probe each: the payload's terminal give-up state per instance (`gave_up[i]` is set when a
one-shot child exits and is not cleared by a new generation in the same mapping), and the engine's
re-creation of a slot whose child has already exited.

### Amended: what the two probes answered (measured 19 Nov 2026)

Both candidate causes above were wrong, and the third possibility neither of them covered was the
right one: **the rollback and the re-apply were fighting over the plan record.**

**Probe 1 — a one-shot slot does re-run in every generation.** `demo-b/cake/tests/fixture-oneshot.sh`
is two slots (`step`, one-shot, appends one line per execution; `witness`, long-lived) and three
Plans' worth of applies: A → B → A, each changing only `step`'s `ROUND`, plus a `RequestRollback` at
the end. Verdicts in `evidence/oneshot/verdict.txt`, the log itself in `evidence/oneshot/runs.log`:

| step | runs | generations |
| --- | --- | --- |
| boot, plan A | 1 (`a`) | `step:1` `witness:1` |
| apply B | 2 (`b`) | `step:2` `witness:1` |
| apply A | 3 (`a`) | `step:3` `witness:1` |
| `RequestRollback` | **3, unchanged** | `step:3` `witness:1` — and `step`'s **config digest unchanged** |

Log `a,b,a`, three `child-started` events in the flight ring, so the count does not rest on one file.
The payload's terminal give-up state is therefore **not** what stalled the chain: a new generation
runs its child.

**Probe 2 — `RequestRollback` restores the plan record and recreates nothing.** The last row is the
measurement: after A-on-top-of-B, the rollback put the **record** back to B ("the Plan the last
commit replaced") while `step`'s generation stayed 3 and its configuration digest did not move. A
rollback is a *record* operation; it is not a deployment operation. So in the fault runs the driver's
sequence was self-defeating: `request-rollback` moved the record to Plan A, the following
`apply-plan A` was then a no-op (the active plan was already A) and no slot was recreated — which is
exactly the "no helper re-runs" the original text above reports. The defect was in the driver's
**ordering**, not the engine and not the payload.

**The fix, and criterion 3 end to end.** A revert is a forward apply: `run-swap.sh` no longer calls
`RequestRollback` on the failure path, it applies the previously active Plan as an ordinary
transaction (seven slots change configuration, seven generations are created, the helper chain re-runs
from the top). Observed on `pal-findings/runs/cake-swap-13/record.jsonl`:

| check | row |
| --- | --- |
| the fault is named, and the transaction still commits | `target-stack ok:false — "swapped: spawners refused — fail missing=criterion_three_absent_controller"`, after `apply-plan … COMPLETED in 82ms` |
| the revert is a transaction | `revert-apply ok:true — "the previous Plan applied as a forward transaction (COMPLETED): revert: 7 controllers active"` |
| the stack is back, and the witness never moved | `reverted ok:true — "pal-gripper is active again via apply-previous-plan: gripper link back (present:1), gzserver pid 173 (was 173)"` |

The driver exits **6** for this shape and says so: "fault run proved: the injected check was named and
the revert recovered pal-gripper". 6 exists because a proving run's record contains an `ok:false` row
*on purpose* — without a distinct code, Phase 3's fault matrix would read the demonstration of
criterion 3 as a failed swap. `teardown` is carved out of that decision exactly as exit 5 carves it
out of "the swap held"; any other `ok:false` row still exits 1.

## What it changes

- `spawner_step.py` gains the controller-manager discovery predicate (F1); the host suite covers it
  with a stub `ros2` rather than a production knob, and still holds 5/5.
- `run-swap.sh` gains waiting reads and the freshness rule (F3), the warm-up commit (F4), a
  separate exit code for a shutdown that does not drain (F2), and — 19 Nov — the revert as a forward
  apply with its own exit code (6) for a proving fault run.
- **Nothing in Cake.** F2 is written up here for the upstream conversation
  (`shinro-cake#47` is the existing thread; this is a second, smaller ask about the drain bound).
  Criterion 3's fix turned out to be ours alone: the engine and the payload both behaved correctly.

## Open

- ~~Criterion 3's recovery is blocked on the open question above.~~ **Closed 19 Nov** (measured, see
  the amendment): the failure is named, the transaction is not fooled, and the revert recovers the
  stack by applying the previous Plan forward — `cake-swap-13`, exit 6. What remains open is
  criterion 3's *matrix* (≥3 fault shapes, and the min-of-N), which is Phase 3, not this finding.
- The swap number this driver reports (80–140 ms apply, + ~40 s of children and waits) is not a
  criterion-4 comparison: criterion 4's numbers are the shell rehearsal's, on the log clock.
  Phase 3 does the min-of-3.

## Reproducing

```bash
cd ~/exchange
./demo-b/run-swap.sh                 # exit 5 on this build: the swap holds, the shutdown does not
./demo-b/run-swap.sh --fault         # exit 6: the injected check is named and the revert recovers
./demo-b/run-swap.sh --no-rollback   # exit 4 instead of reverting a failed swap
cd demo-b/cake && bash tests/fixture-oneshot.sh   # a,b,a + the rollback-is-not-a-revert rows
```
