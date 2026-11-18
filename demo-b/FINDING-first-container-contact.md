# Finding — the first container contact: placement holds, and the slot table was wrong twice

**Date:** 18 Nov 2026 · **Owner:** Adil · **Status:** **measured** — `probe-placement.sh` runs 14 and 15,
`pal-findings/runs/placement-{14,15}/` · **Answers:** ledger O.4
**Subject:** the eight-slot table's first real ROS children, under the resident, inside
`palrobotics/public-simulation-humble-public` (`aa5929b4…`)

## What held

Three slots (`gz` gazebo-only, `rsp` for `pal-pro-gripper`, and a `witness` that is `/bin/sleep`),
started from a Plan built **inside** the container, under `signature_policy = require`:

| property | evidence |
| --- | --- |
| both binaries execute in the image (glibc 2.34 needed, 2.35 present) | `resident-exec.txt`, `plan-exec.txt` |
| a module's child can be a real `ros2 launch` — a direct fork of the resident | processes: `ros2 launch pal_gazebo_worlds …`, `ros2 launch tiago_pro_description …` |
| the launch tree's own children appear | `gzserver`, `robot_state_publisher` |
| the ROS environment wrapper works | wrapper verdict, and `rsp` publishing a 102 332-byte URDF |
| the description is the **target's** | it carries `gripper_right_grasping_link` |
| a clean shutdown leaves nothing behind | `no-orphans stopped-line` |
| the build is deterministic in one container root | identical `plan_digest` in runs 14 and 15 |

That is G0 decision 2 (the resident runs inside the container) and D1/D2/D4 from
`../DESIGN-swap-ordering.md` proven rather than argued, with one exception: D4's wrapper was wrong in
a way only the container could show (below).

## What the container found

Five things. The first two are defects in the slot table and would have cost a confusing demo run each;
the third is a defect the probe caught on its first attempt; the last two are instrument facts worth
writing down once.

**C1 — the end-effector value was not one PAL accepts.** The table passed `end_effector_right:=gripper`,
from the *Plan's* name. PAL declares its choices —
`['pal-pro-gripper', 'custom', 'no-end-effector', 'allegro-hand']` — and the launch refused:

```text
[ERROR] [launch.actions.declare_launch_argument]: Argument "end_effector_right" provided value
"gripper" is not valid. Valid options are: ['pal-pro-gripper', 'custom', 'no-end-effector',
'allegro-hand']
```

The rsp slot then died, was restarted `restart_bound` times (3), reached the terminal give-up state — and
**the slot still read `ACTIVE`** on the admin surface, because a slot's state is not its module's health.
That is the demo's criterion-3 argument arriving from an unexpected direction: the record has to name the
check, because the surface does not. Fixed to `pal-pro-gripper`; pinned by
`the_end_effector_value_is_one_pal_accepts`.

**C2 — SIGTERM to a `ros2 launch` leaves its nodes running.** Run 13 shut down cleanly (`resident exited,
socket removed`) and the container still had:

```text
gzserver -s libgazebo_ros_init.so … pal_gazebo_worlds/worlds/empty.world
/opt/ros/humble/lib/robot_state_publisher/robot_state_publisher --ros-args …
```

The module SIGTERMs its child; the child is `python3 .../ros2 launch`; `launch` runs its teardown on
**SIGINT** — so on SIGTERM python exits and the nodes it started are orphaned, still publishing TF into the
next generation's world. This is exactly the orphan question criteria 1 and 3 rest on, and it is a
*configuration* fix, not an engine one: the slot table already carries per-slot `stop_signal`, so every
slot whose child ends up being a `ros2 launch` now stops with **SIGINT** (`SIGINT_STOP` in `src/pal.rs`),
while our own helpers keep SIGTERM because they trap it. With that, run 14 and 15 report `no-orphans`. Pinned
by `launch_shaped_slots_stop_with_sigint_and_our_helpers_with_sigterm`.

**C3 — the wrapper's `set -u` killed every ROS child.** Runs 5 and 6 had all three slots `ACTIVE` with no
children in the process table. The slot logs said, forty times over:

```text
/opt/ros/humble/setup.bash: line 8: AMENT_TRACE_SETUP_FILES: unbound variable
```

ROS's own setup script reads variables it does not require to be set, so `set -eu` in the wrapper turned
the *source* line into a fatal error. `set -e` alone keeps the fail-fast property. (And the `sleep infinity`
that made run 5 look half-working was the container's own keep-alive; the probe's keep-alive is now
`tail -f /dev/null` so the process table cannot lie about which slot owns what.)

**C4 — the resident refuses a store it does not own.** `store root … is not owned by the running user`
(run 3). A store built on the host belongs to the host user; the container runs as root. The fix is not to
loosen the check: the deployment is now built **inside** the container, which is how the demo will really be
deployed — the host supplies binaries, the container owns its deployment and its evidence comes out through
`docker exec cat`. A slot's configuration carries absolute paths, so its digest is deployment-local, and
this makes that a property of one container root instead of one host directory.

**C5 — two instrument traps, both measured.** `ros2` in this container dies with
`xmlrpc.client.Fault: !rclpy.ok()` unless every verb is called with `--no-daemon` (a stale daemon from an
earlier context). And `ros2 topic echo --once --qos-durability transient_local /robot_description` receives
nothing within 40 s even while `robot_state_publisher` is up and the topic exists — the publisher latches one
message with depth 1 and the late joiner's QoS is the subtlety. `ros2 param get --no-daemon
/robot_state_publisher robot_description` answers immediately and is what the probe asserts against. The
demo's `model_swap.py` does not have this problem because it subscribes with rclpy and an explicit
transient-local profile, but that is now an *assumption to check*, not a fact.

## What it changes

- **The slot table**: the value (C1) and the stop signal (C2). Both are configuration, so both change a
  Plan's digest and are visible in a diff; both are pinned by `tests/pal.rs` (11 tests).
- **The wrapper** (`src/ros.rs`): `set -e` only (C3).
- **Where a deployment is built** (C4): inside the container, from binaries the host supplies.
- **Nothing in Cake.** No engine change, no capsule change, no new admin op.

## What is still open

- `model_swap.py`'s ROS backend has never run. Its QoS choice (C5) and its service calls are the next
  thing the container gets to judge, and the probe deliberately does not use them.
- The `witness` slot is `/bin/sleep`: it proves a non-ROS child survives the wrapper, not that a long-lived
  ROS node does — `rsp` is that, and it held.
- Nothing here says anything about `mg`, `pm2`, `gs1`, `gs2`, the gates, the spawners step or a swap. Those
  are the eight-slot plan and a transaction, i.e. N.4.

## Reproducing

```bash
cd ~/exchange
./demo-b/probe-placement.sh            # ~1 min, exits 0 when every property holds
./demo-b/probe-placement.sh --keep     # leaves the container for inspection
```
