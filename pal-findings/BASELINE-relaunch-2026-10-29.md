# Baseline: full relaunch time (Phase 1, action #8b)

**Date:** 29 Oct 2026 · **Owner:** Adil · **Status:** measured, min-of-3 per value, two clocks
**Purpose:** the number criterion 4 compares a swap against — *"time from the swap command to MoveIt
ready, beside a full relaunch on the same machine."*
**Evidence:** `runs/baseline-{1,2,3}/`, `runs/baseline-noee-{1,2,3}/` · report: `timing-report.py`
**Image:** `palrobotics/public-simulation-humble-public` (`aa5929b4…`), `tiago_pro_gazebo` 1.14.1-1jammy
**Machine:** this laptop, one container at a time, runs sequential.

## Method

PAL's launch, unmodified and headless:

```bash
test-ee.sh <value> <tag> 110 <domain>
ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py world_name:=empty is_public_sim:=True \
  navigation:=False rviz:=False gzclient:=False moveit:=True tuck_arm:=False \
  end_effector_right:=<value> end_effector_left:=<value>
```

Three runs per value. "Ready" is read two ways, because they differ:

- **poll** — what the probe reports: `ros2 node list` sees `/move_group`, and
  `ros2 control list_controllers` counts ≥5 active. Each CLI call costs 1–2 s to connect.
- **log** — what actually happened: first line in `launch.log` → last
  `Configured and activated` line. No polling, no discovery cost.

## Numbers

| value | N | `/move_group` visible (poll) | controllers active (poll) | last controller activated (log) | poll − log | controllers |
| --- | --- | --- | --- | --- | --- | --- |
| `pal-pro-gripper` | 3 | 7, 7, 7 → **7 s** | 8, 8, 8 → **8 s** | 4.5, 4.5, 4.6 → **4.5 s** | 3.5 s | 7 |
| `no-end-effector` | 3 | 5, 7, 5 → **5 s** | 7, 8, 7 → **7 s** | 3.0, 4.0, 3.2 → **3.0 s** | 3.4–4.0 s | 5 |

All six runs: `verdict=survived_window`, no `[ERROR]` lines before shutdown, no forced kill.

## The instrument, stated once so it is not argued later

The poll clock is **3.4–4.0 s later than the log** in every run — that is `ros2` CLI discovery cost, not
startup time. So:

```text
  cold start -> all controllers active   4.5 s   (log, exact)
                                         8.0 s   (poll, reproducible)
```

Criterion 4 must use the **same clock on both sides**. Comparing a swap measured with cheap in-process
checks against an 8 s poll-based relaunch would hand the swap ~3.5 s it did not earn; comparing both on the
log clock is the honest pairing.

## What this does and does not say

- It says: on this machine and image, from cold, the stack is usable in **4.5 s (gripper) / 3.0 s
  (no-EE)**, and a CLI-driven observer sees that at **8 s / 7 s**.
- It does **not** say a swap is faster or slower. The hand-run rehearsal (`SWAP-REHEARSAL-2026-10-29.md`)
  took 144–149 s from stop to ready, but 120 s of that was an unrelated launch timing out, and it is one
  run per direction. The swap's clean critical path is still unmeasured.
- It says nothing about the real robot, where PAL documents edit `robot_info` → restart Module Manager →
  reboot.

## Re-run

```bash
for i in 1 2 3; do ./pal-findings/test-ee.sh pal-pro-gripper baseline-$i 110 $((70+i)); done
for i in 1 2 3; do ./pal-findings/test-ee.sh no-end-effector baseline-noee-$i 110 $((74+i)); done
python3 pal-findings/timing-report.py baseline-*/ -h    # tags as arguments; prints both clocks
```
