# Swap rehearsal — Demo B's path, walked by hand before Cake exists

**Date:** 29 Oct 2026 · **Owner:** Adil · **Status:** measured, two swaps in opposite directions
**Evidence:** `runs/swap-1/` (gripper → no end effector), `runs/swap-2/` (no end effector → gripper),
`test-swap.sh`, `probe-plan-check.py`
**Image:** `palrobotics/public-simulation-humble-public` (`aa5929b4…`)

## Why this exists

Demo B's five criteria assume a sequence nobody had executed: stop the affected set, swap the model
in place, bring the new value up, check it. Cake is not written yet, so the sequence was walked with
a shell script standing in for the composition layer. The point is to find out what breaks and to
produce the numbers the criteria need — not to be the demo.

## The sequence

```text
  keep (criterion 1's witnesses)   gzserver, twist_mux, twist_marker, joystick_relay, add_analyzer
  stop                             robot_state_publisher, move_group, play_motion2, gripper_grasper
  world                            /delete_entity 'tiago-pro'  ->  spawn from the new /robot_description
  up                               rsp(new EE) -> spawners(new EE) -> move_group(new EE) -> play_motion2(new EE)
  check                            controllers, TF link, compute_ik, plan_kinematic_path
```

## Result — both directions, both held

| | gripper → no-EE (`swap-1`) | no-EE → gripper (`swap-2`) |
| --- | --- | --- |
| controllers before → after | 7 → **5** | 5 → **7** |
| `compute_ik` on the new link | PASS | PASS |
| `plan_kinematic_path` | PASS, 94 pts | PASS, 133 pts |
| EE link in TF | PASS | PASS |
| **gzserver PID** | **77 → 77** | unchanged |
| **twist_mux / marker / relay / add_analyzer PIDs** | identical | identical |
| gripper_grasper | gone (correct for no-EE) | restored |

Criterion 1 and criterion 2 both hold, in both directions, on the first attempt each. The controller
set changes exactly by the gripper controllers, and nothing outside the affected set moved.

## What it settled about stopping (G0 item 0, partly)

Signalling the long-lived children **individually** (SIGTERM by process) stopped them, and the
original `ros2 launch` — still alive — did **not** resurrect them. So a supervisor that owns one
child per slot has a working stop for these nodes. What is still untested is the other shape: a slot
that *is* `ros2 launch` (the launch PID alone), which Phase 0 already showed leaves children
orphaned. The rehearsal does not settle that half.

## The timing number, and why it is not a floor

**Hand-run swap: 144 s** (`swap-1`) / **149 s** (`swap-2`), from "stop the affected set" to
"after-state reached", against **8–10 s** for a full relaunch. The `swap_seconds=172` in `swap-2/meta.txt`
is wrong — that clock was read after the after-state checks; the table below is the traced breakdown.

| stage | forward (`swap-1`) | reverse (`swap-2`) |
| --- | --- | --- |
| stop rsp / move_group / play_motion2 / grasper | 4 s | 5 s |
| `/delete_entity` + world check | 12 s | 14 s |
| new `robot_state_publisher` (+ fixed 5 s wait) | 5 s | 5 s |
| spawn from the new `/robot_description` | 2 s | 2 s |
| **`default_controllers.launch.py` (never returned)** | **120 s — timeout** | **120 s — timeout** |
| move_group + play_motion2 → after-state | 2 s | 3 s |
| **total, stop → ready** | **144 s** | **149 s** |

**120 of those seconds are not the swap.** `default_controllers.launch.py` does not exit: it also
starts a `twist_relay` that dies with `Wrong input topic: /mobile_base_controller/cmd_vel` and is
restarted forever, so the launch runs until the 120 s timeout (`rc=124`) — while the controllers
themselves activate normally inside that window. Two consequences:

1. **This launch cannot be a supervisor slot step whose "exit code = readiness"** (G0's assumption for
   the one-shots). It never returns 0 in the swap context; readiness has to come from the controller
   set, not from the process.
2. The swap's real critical path is therefore ~**25–30 s** with the spawners' true activation cost
   unmeasured — the only figure we have is bounded by a timeout, not by work.

> **Both of those are now measured, and one of them was wrong (16 Nov 2026).** Point 1 stands. Point 2's
> guess is superseded: with the step ended on readiness instead of on the process, `test-swap.sh`
> reproduces the swap in **27–41 s** end to end and the controllers activate in **2.1 s** (min-of-6).
> The critical path, the per-stage breakdown and the relaunch beside it are in
> `TIMING-swap-vs-relaunch.md`; `swap-timing.py` re-derives the numbers from these runs.

## Module Manager: not involved, and not present

The question "did the Module Manager have to be stopped and restarted?" has no referent in simulation:

- The public image **has no Module Manager** — no `pal` CLI, no `/opt/pal`, no `pal_module_manager` or
  `pal_module_srvs` debs, no module YAML, no systemd unit (measured 29 Oct). PAL OS's supervisor is a
  real-robot component and the simulation launch is plain `ros2 launch`.
- `controller_manager` is **not a process**: it is the `gazebo_ros2_control` plugin inside `gzserver`
  (`libgazebo_ros2_control.so` in `/proc/<gzserver>/maps`; zero processes named `ros2_control`).
  Respawn-ing the model destroyed and recreated it *inside the same gzserver PID* — 77 stayed 77 — and
  it came back with **0 controllers**, which is why the spawner steps have to re-run.

So nothing was stopped or restarted at the "manager" layer; what restarted was the plugin's contents
inside a process that never died, and the controller set was rebuilt by the spawners.

On a **real robot** the question is real and PAL documents the answer: set `end_effector_<side>` in
`robot_info`, restart Module Manager, then fully reboot — for the Allegro, because the EtherCAT bus
topology changes. **[unverified here]** — we cannot read that image, and this rehearsal says nothing
about it.

## What it does not cover

- **Criterion 3 (fault → rollback)** — no fault injection, no rollback: nothing to roll back to yet.
- **Criterion 5 (one record)** — `logs/trace.txt` is ad hoc, not an export.
- The one-shot steps (`add_ground_node`, first `spawn_entity`) were already finished and were not
  re-run; a supervisor would model them as steps with exit codes.
- `play_motion2` motion lists for the new value were not exercised, and `gripper_grasper` (forward
  direction only) was not called.
- **The witness set is configuration-dependent, and "joystick" is two different nodes.**
  `joystick_relay` (`joystick_relay.py`, `config/twist_mux/joystick.yaml`) is base teleop into
  `twist_mux` and has nothing to do with the end effector — it is a witness. `joy_teleop` loads
  `params/joy_teleop/end_effectors/10_joy_teleop_pal_pro_gripper_{left,right}.yaml`, which *is*
  per-value and belongs to the affected set. Every run here used `has_teleop_arms` at its default
  `'False'`, so only the relay ran (measured: zero `joy_teleop` lines in the launch logs). With teleop
  arms enabled the witness list in this file would be wrong, and the `joystick` entry in each block's
  `runtime.modules` is the one that covers it.
- One harness flaw, kept rather than hidden: `swap-2`'s *before* check targeted the after-value's
  link, so it reported a correct-but-irrelevant IK failure (a no-EE robot has no gripper link).
  Fixed in `test-swap.sh` (`BEFORE_LINK`); the after-state results are unaffected.

## What it changes for Demo B
1. **The swap is not speculative.** The two states both exist, both are reachable from the other, and
   the predicates that judge them are already mechanical. What Cake adds is custody, atomicity and
   the record — not a new ability.
2. **Criterion 1 already has its strongest witness** (`gzserver` PID unchanged) and the technique is
   proven, so G0's "either the world is the witness or four aux processes are" is settled in favour
   of the world.
3. **The stop is the soft spot to test next** — per-child SIGTERM works; a `ros2 launch`-shaped slot
   does not, per Phase 0's orphans. That decides G0 item 2's cost.
4. **The rehearsal is the thing to port into Cake**, not the launch file: six slot commands, one
   activation step that performs delete+spawn, and the checker wrapped as `health()`.
