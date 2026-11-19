# Finding — the swap has its own number now, and it is 19 s

**Date:** 19 Nov 2026 · **Owner:** Adil · **Status:** **measured** — `run-swap.sh` runs 19–24 and the
fault run 27 (`pal-findings/runs/cake-swap-{19,21,23,24,27}`) · **Answers:** criterion 4, from the
Cake path instead of borrowed from the rehearsal

## The claim

On the same instrument — the ROS stamp of the last `Configured and activated` line, which is the
line `../pal-findings/timing-report.py` reads for the relaunch baseline — a Cake swap takes **19.0 s**
(run 24) to **23.8 s** (run 20), against the baseline's relaunch of **3.0 s** (no end effector) /
**4.5 s** (gripper).

**The swap is still 4–6× slower than relaunching everything**, and it was 8.4× on the shell
rehearsal's number (25.3 s). The value is unchanged: custody and a record, not speed. What changed is
that the number is now *ours* — measured by the code we ship, on the clock the baseline uses — and
that the 150 s of dead time it first reported was four defects in the helpers, none of them Cake's.

## What the first measurement exposed

Run 14/16 reported **158 s**. Every second of it was ours:

| # | defect | why it took seconds | fix |
| --- | --- | --- | --- |
| W1 | `model_swap.py`'s **corroboration** query waited for `/get_world_properties`, which this image never advertises (gazebo runs `ros2_init` + `ros2_factory`, not the state plugin) | it waited out the **whole step budget**: `t+149.8s the model verdict is in` (run 19) | `CORROBORATE_WAIT_S = 5 s`, then `None` — "the query cannot be put" is a fact, not a wait |
| W2 | `spawn_entity.py -topic robot_description` makes the spawner its **own late subscriber**, and the publisher latches once | an attempt that joined late waited its 90 s deadline and then the retry worked (run 18, `attempts=2`) | spawn from a **file** written from the description this step already holds (`mkstemp`, unlinked after) |
| W3 | one `ros2 service list` poll inside the pre-wait **drained forever** — a grandchild held the pipe after the CLI's own timeout | 147 s of a nominally 20 s wait (run 16) | the poll is a process group, killed with `killpg`; its budget is wall clock |
| W4 | the *readiness* gate for the controller manager was `ros2 service list` (discovery), while the manager is hosted **inside `gzserver`** by `gazebo_ros2_control` and is silent while a new model loads | 8 spawners logging `Failed getting a result ... in 10.0`, all 7 missing (run 21); the retry then found nothing reachable and the revert failed | the gate is gone; the launch's own `Attempt 1 of 3` plus a bounded retry pass (`RETRY_BUDGET_S = 90 s`, one spawner for all stragglers) are what work — and the `ros2 control list_controllers` probe that replaced it was *worse* (never answered in 60 s while the launch activated in 4.7 s, run 22) |

Two more came from the swap getting **faster**, which is the interesting part:

| # | defect | fix |
| --- | --- | --- |
| W5 | `plan-check` was a single shot. It passed while the stack took 25 s to come up and failed once it took 19 s (`error_code=1`, run 23): MoveIt was asked before its planning scene settled | three bounded attempts, 10 s apart; the row names the attempt that answered |
| W6 | the retry pass ignored the stop request, so a step that had been SIGTERMed could still write its verdict **after** the revert began — and the driver's freshness rule (mtime) accepted it as the revert's own answer (runs 25, 26: the revert "failed" with the *fault* plan's expectation) | `stop_check` in the retry loop: a step asked to stop exits without a verdict |

## What the numbers say about the demo

- **19–21 s, of which the work is ~6 s**: spawn 1.5 s + spawners 2.1 s + move_group/play_motion2 2.0 s
  (the rehearsal's own breakdown still holds), plus the controller manager being silent for a few
  seconds while the model loads. Three good runs: 19.0 · 19.2 · 20.6 s.
- **The baseline is 3.0 s.** A PAL engineer will say "so relaunch". The answer is not speed:
  `gzserver` keeps its PID (177 → 177), the world's contents survive (run 24's witness box), 7 of 8
  slots are the only things replaced, and the change has a record.
- **Variance is the remaining risk** (19–24 s across runs, driven by how long `gazebo_ros2_control`
  keeps the manager busy). Any readiness deadline in a session script must stay in tens of seconds.

## The next defect, and it is the last one this number will show

`cake-swap-28` failed at **boot**, not at the swap, and its evidence names the cause: `gzserver`
logged 18 `Loading/Configuring controller` lines from the controller manager *inside* it while every
spawner in the step printed `Could not contact service /controller_manager/list_controllers`. **The
state was right and the readiness lines were wrong.** So the step's verdict must become the manager's
state (one in-process `ListControllers` client, PAL's launch only as the means of loading what is
missing), which is `rswap-2`'s lesson in its final form. That change is designed and not shipped — a
first attempt broke `spawner_step.py` and was reverted — so today a boot can still fail on this race,
with the record naming it.

## Reproducing

```bash
./demo-b/run-swap.sh          # exit 5 on this build: the swap holds, the shutdown does not (F2)
./demo-b/run-swap.sh --fault  # exit 6: the injected check is named and the forward-apply reverts
```

The clock is the `measure criterion-4-clock` row in `record.jsonl`; the phase marks that localise a
slow run are `spawner_step: t+Xs ...` lines in the slot's log (`slot-evidence.tar`).
