# Criterion 4 — a swap beside a full relaunch, on one clock

**Date:** 16 Nov 2026 · **Owner:** Adil · **Status:** measured, min-of-3 per direction, one instrument
**Question it answers:** *"Time from the swap command to MoveIt ready, beside a full relaunch on the same
machine."* — roadmap, candidate criterion 4.
**Evidence:** `runs/tswap-{b,c,d}/` (gripper → no end effector), `runs/rswap-{1,3,4}/` (no end effector →
gripper), `runs/rswap-2/` (**a failed swap, kept on purpose**), `runs/baseline-{1,2,3}/`,
`runs/baseline-noee-{1,2,3}/`.
**Tools:** `swap-timing.py` (swap side), `timing-report.py` (relaunch side), `test-swap.sh` (the swap).
**Image:** `palrobotics/public-simulation-humble-public` (`aa5929b4…`), `tiago_pro_gazebo` 1.14.1-1jammy.
**Machine:** this laptop, one container at a time, runs sequential.

## The number

> **Superseded 19 Nov 2026 — see `COMPARISON-three-arms.md`.** The two sides below start from
> different events: this table's relaunch column begins at the launch's *first log line* (after
> `ros2 launch` has started up and built its description), while the swap column begins at the stop
> command. Re-measured on one shared start event, the same relaunch is **10.3 s** and the same hand
> restart is **37.5 s**, so the "8.4×" below is mostly the mismatch, not the swap. The numbers here
> stay as measured; the *pairing* is what was wrong.

Both sides end at the same predicate — **every expected controller active** — read off the same line
(`Configured and activated` on the `spawner` line) with its own ROS log stamp. Min-of-3.

| | relaunch, cold | swap, running sim | swap ÷ relaunch |
| --- | --- | --- | --- |
| `pal-pro-gripper` → `no-end-effector` | **3.0 s** (from `no-end-effector` relaunch) | **25.3 s** | 8.4× |
| `no-end-effector` → `pal-pro-gripper` | **4.5 s** (from `pal-pro-gripper` relaunch) | **27.2 s** | 6.0× |

The relaunch is faster, by six to eight times, on this machine and image. That is the honest reading and it
does not change: **a swap is not a speed optimisation.** What it buys is custody — the seven processes
outside the affected set keep their PIDs, in every run:

| witness | relaunch | swap (6 good runs) |
| --- | --- | --- |
| `gzserver`, `twist_mux`, `twist_marker`, `joystick_relay`, `add_analyzer` | all die and are recreated (new PIDs) | **identical PIDs, 6 of 6 runs** |

The swap's seconds are also mostly **this script**, not the swap — see the breakdown below.

## The clock, stated once so the two sides cannot be argued

The relaunch baseline measured two clocks and found the `ros2` CLI polls systematically **3.4–4.0 s late**
(`BASELINE-relaunch-2026-10-29.md`, "The instrument"). Comparing a swap timed with in-process checks against
an 8 s poll-based relaunch would hand the swap free seconds. So both sides here use the **log clock**:

```text
relaunch   first line of launch.log              ->  last "Configured and activated"
swap       the stop command (stamps.txt)         ->  last "Configured and activated"
```

The swap's start is the `stop` line in `logs/stamps.txt`, written at whole seconds with fractions, not the
`[HH:MM:SS]` in the human trace. `swap-timing.py` prefers the former and falls back to the latter for the
29 Oct runs.

## What changed in the rehearsal script, and why the old figure was wrong

The 29 Oct rehearsal reported **144 s / 149 s** from stop to after-state. That was an artefact: the step ran
`timeout 120 ros2 launch tiago_pro_controller_configuration default_controllers.launch.py` in the foreground,
and that launch **never returns** — it also starts a `twist_relay` that dies on `Wrong input topic:
/mobile_base_controller/cmd_vel` and is restarted forever, while the controllers activate normally inside
that window. So 120 s of both numbers was a timeout, and the remaining ~25 s was called "bounded by a
timeout, not by work".

`test-swap.sh` now ends that step on **readiness**, and reads readiness from the spawner lines themselves.
Consequences: `swap_seconds` drops from 144/149 to **27–41 s**, and the numbers are reproducible
(`runs/tswap-*`, `runs/rswap-*`).

The first attempt at readiness was a `ros2 control list_controllers` poll every 2 s. That run (`16 Nov`, run
directory not retained) lost `torso_controller`: its spawner sat on `waiting for service
/controller_manager/list_controllers` for 213 s while six siblings activated. **The poll is not the cause** —
`runs/rswap-2` shows the same stall without any polling (below) — but a poller inside the respawn window is
one more DDS participant, so the log-tail version was kept: it is also the same instrument as the relaunch.

## Where the swap's 25–27 s goes

Per stage, `tswap-c` (min-of-N run), all on the log clock. "Script" marks time this shell script spends that
a composition layer would not.

| stage | since stop | what it is |
| --- | --- | --- |
| stop the affected set | 0 → 5.0 s | four `pkill`s with **1+1+1+2 s of unconditional `sleep`** — *script* |
| `/delete_entity` + world query | 5.0 → 16.7 s | **two `ros2 service call` CLI invocations**, each paying node start + discovery — *script* |
| new `robot_state_publisher` | 16.7 → 21.7 s | includes a **fixed 5 s wait** — *script* |
| spawn from `/robot_description` | 21.7 → 23.2 s | 1.5 s, real work |
| controller spawners | 23.2 → 25.3 s | **2.1 s, real work** (min-of-6: 2.1 s; reverse direction is bimodal, 2.4–12.2 s) |
| move_group + play_motion2 → after-state | 25.3 → 27.3 s | 2.0 s, real work |

Read across: **~5.6 s of the 25.3 s is work** (spawn, spawners, move_group). The rest is CLI startup and
fixed waits this script does not optimise. That is why the number must not be quoted as "what a Cake
transaction would take" — and why it is not quoted that way here. Cake's equivalent steps run in-process
against the same services, so the floor is *below* 25 s, but by how much is **not measured** and is not
claimed.

## One swap failed, and the checker caught it

`runs/rswap-2` (no end effector → gripper) is kept:

| | value |
| --- | --- |
| controllers after | **6**, expected 7 — `arm_right_controller` never activated |
| its spawner | stuck at `waiting for service /controller_manager/list_controllers`, no error, no exit |
| last controller activated | 28.0 s — *inside* the good runs' range, so a timing-only check would have passed it |
| `probe-plan-check.py` | **rc=1** — `compute_ik`/plan on `arm_right` failed, because the controller was not there |
| witnesses | all identical (the world was fine; only the affected set was incomplete) |

Two things follow, and both are Demo B's argument rather than a defect of the demo:

2. **It happens more than once.** We saw it in **2 of the 8 swaps attempted on 16 Nov** (one with the poll
   experiment, whose run directory was not kept, and `rswap-2` without any polling). It is not caused by the
   harness. A supervisor slot that reports "spawned" as healthy would call this run healthy; the
   state-based predicate calls it failed. This is `G0-cake-transaction-gap.md` item 2, measured.
1. **A hang is not a crash.** The stage did not exit non-zero — it simply never finished. Any step
   semantics of the form "exit code = readiness" would wait forever, which is what the 29 Oct script did
   (120 s) and what the current script bounds (120 s readiness ceiling). A transaction needs a deadline per
   step, not just an exit code.

## What this does and does not say

- It says: on this machine, from a running sim, both swaps reach the state predicate in **25–27 s** (min),
  and 6 of the 8 attempted swaps got there at all.
- It says: a cold relaunch reaches the same predicate in **3.0–4.5 s**, so the swap must be judged on
  custody and checks, not on time.
- It does not say a Cake transaction takes 25 s. The measurement is a shell script with ~5 s of sleeps,
  ~11 s of CLI service calls and a 5 s fixed wait inside it.
- It says nothing about the real robot, and nothing about criterion 3 (rollback) — no fault was injected
  here; `rswap-2` is an unplanned fault that the checker detected, which is not a rollback.

## Re-run

```bash
# three swaps per direction, ~2 min each, throwaway container, image never mutated
for i in 1 2 3; do ./pal-findings/test-swap.sh no-end-effector tswap-$i $((80+i)); done
for i in 1 2 3; do FROM_EE=no-end-effector ./pal-findings/test-swap.sh pal-pro-gripper rswap-$i $((85+i)); done

python3 pal-findings/swap-timing.py            # every runs/*swap-* directory
python3 pal-findings/timing-report.py pal-findings/runs/baseline-*/ pal-findings/runs/baseline-noee-*/
```

`swap-timing.py` prints per-run stage tables, the clock for each run, the witness comparison, and min-of-N.
It decides what is a good run from the run itself — expected controller count **and** a passing plan check,
so `runs/rswap-2` (6 of 7 controllers, plan rc=1) and the two 29 Oct runs (whose spawners step waited on a
process that never exits) are listed as excluded instead of quietly averaged in.
