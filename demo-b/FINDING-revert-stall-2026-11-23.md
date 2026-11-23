# FINDING — the revert sometimes applies and then starts nothing

**Date:** 23 Nov 2026 · **Owner:** Adil · **Status:** **measured** (16 fault runs, one host, log
clock) · **Affects:** criterion 3's repeatability, and any live session where the rollback is the
demonstration.

## The claim

A `--fault` run proves criterion 3 the way `run-swap.sh` defines it: the injected check fails
(`target-stack` `ok:false`), the revert **applies as a forward transaction** and its recovery is
measured (`revert-apply`, `reverted` both `ok:true`), and the process exits **6**. That is what
`cake-swap-12`, `13`, `17`, `20`, `25`, `26` and `27` did.

One time in three it does something else, and it is not a crash. The engine answers `COMPLETED`,
`list-slots` shows **every affected slot at `generation=3`, `state=ACTIVE`**, and then **no helper
writes a verdict at all** for the entire 420 s recovery budget:

```text
verdict  ok:false  the revert applied but the stack did not recover:
                   revert: not up within 420s — model='' spawners=''
                   controllers='arm_left_controller arm_right_controller head_controller
                                joint_state_broadcaster torso_controller'
                   expected='… gripper_left_controller gripper_right_controller …'
```

The empty `model=''`/`spawners=''` is the shape of it: `wait_stack` reads a *fresh* verdict file
per helper, and after the stalled revert there is no fresh file — the four verdicts on disk are
the **failed forward generation's**, and the helper supervisor logs for generation 3 are empty
(0 bytes, created at the revert, never written).

## The count

Sixteen `--fault` runs have a `target-stack` row. Classified from their records, not from memory:

| outcome | runs | count |
| --- | --- | --- |
| recovered, exit 6 | 12, 13, 17, 20, 25, 26, 27 | **7** |
| stalled, no verdict at all | 1, 2, 14, 16, 22 | **5** |
| stalled, stale verdict read as the answer | 11, 15, 21 | **3** |
| failed for another reason (older record format) | 5 | 1 |

Two defects are in that table, and only one of them is still open.

## What is fixed, and what is not

**Fixed — the stale verdict (11, 15, 21).** `wait_stack` defaulted its freshness cut-off to
*one second before it was called*. For the revert that window reaches back into the **forward**
generation, so a revert could be declared failed with

```text
revert: spawners refused — fail missing=criterion_three_absent_controller
```

— a verdict only the forward apply can write, because the plan the revert installs does not
contain that controller at all. The cut-off is now the instant the revert was requested
(`REVERT_AT`), not "a second ago".

**Open — the empty generation (1, 2, 14, 16, 22).** The engine reports generation 3 ACTIVE and no
child produces anything. Three things were tested and are now ruled out:

| suspect | what was done | result |
| --- | --- | --- |
| the viewer sharing the subject's pid space | `gzclient` moved to its own container (`tiago-swap-N-viewer`, network namespace only) | **not the cause.** `cake-swap-22` stalled with the viewer isolated; `cake-swap-20` recovered with it inside. The isolation stays on its own merits — an observer must not share the subject's pid space — but it is not a cure |
| the freshness window | see above | one of two defects, fixed, independent |
| the engine | `probe-list-slots.out` after the stall | the engine committed: `transaction_phase COMPLETED`, all affected slots `generation=3 state=ACTIVE` |

What is left is the supervisor side: generation 3 was created and its children never ran. The
next three things to measure, cheapest first:

1. **Retire blocking on the failed generation.** `mg` and `pm2` end the forward attempt with
   `fail blocked-by spawners`, and `spawners` ends with `fail missing=…`. If the keeper for a
   *failed* slot waits on its previous child rather than replacing it, the new generation never
   starts. `processes-revert-failed.txt` is now snapshotted at the failure for exactly this.
2. **A spawner holding `/controller_manager`.** F1's known flake is a spawner that sits on
   `waiting for service /controller_manager/list_controllers` with no error and no exit. If the
   *forward* attempt leaves one alive, the revert's spawner may queue behind it forever.
3. **A silent fork/exec failure.** The supervisor log for a generation is created before the
   child writes. An empty log plus `state=ACTIVE` is also what a failed `exec` would look like;
   the child's exit status is the discriminator, and it is not in the record yet.

## What it changes for the demo

- **The video is honest either way.** `demo-capture-2` is a run that recovered (`cake-swap-26`);
  the driver refuses to keep a take that stalled, because `usable()` demands the fault run's own
  rows. So a stalled take never becomes the artifact — it becomes another attempt.
- **A live session is one shot.** Criterion 3 by hand at PAL has a ~1-in-3 chance of stalling,
  and the stall costs 420 s before it says so. For a session, run it with `--fault` **once in
  front of them and accept the risk**, or pre-record. Recommendation: pre-record (this pair), and
  demonstrate live only the swap that has no revert in it.
- **N.8's fault matrix would multiply this.** Three modes × 3 must recover means nine fault runs
  at a 1-in-3 stall rate; the stall has to be fixed before the matrix is worth running.
- **The record already distinguishes the two failures** — `reverted ok:true` versus a `verdict`
  that says `not up within 420s` — so no reader has to infer the outcome from an exit code.

## Reproducing

```bash
./demo-b/run-swap.sh --fault              # exit 6 recovered, exit 1 stalled
python3 demo-b/capture/panel.py --run pal-findings/runs/cake-swap-22 --width 82   # a stalled one
python3 demo-b/capture/panel.py --run pal-findings/runs/cake-swap-26 --width 82   # a recovered one
```

`runs/cake-swap-1`, `-2`, `-11`, `-14`, `-15`, `-16`, `-21`, `-22` are kept as the evidence for
this note; they are small (records, logs and slot evidence), and the failed captures' masters are
not.
