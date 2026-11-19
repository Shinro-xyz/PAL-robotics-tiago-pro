# Comparison — three arms, one clock (the apples-to-apples table)

**Date:** 19 Nov 2026 · **Owner:** Adil · **Status:** **measured**, one host, one day
(`runs/cmdclock-noee-{1,2,3}`, `runs/bench-b-{1,2,3}`, `runs/cake-swap-{24,28}`) ·
**Supersedes:** the "swap ÷ relaunch = 8.4×" pairing in `TIMING-swap-vs-relaunch.md`, whose two sides
did not share a start event.

## Why the old pairing was not a comparison

`TIMING-swap-vs-relaunch.md` put **25.3 s** (swap) beside **3.0 s** (relaunch). Both were real numbers,
but they were measured from different events:

| side | start event | what it excludes |
| --- | --- | --- |
| relaunch | the launch's **first log line** | `ros2 launch` starting up, importing ament, building its description — seconds |
| swap | the **stop command** (the operation begins) | nothing |

So the relaunch arm silently began a few seconds *after* the work started, while the swap arm began
*before* it. The 8.4× was mostly that gap plus a different scope (see arm B below).

Fixed in the instruments rather than argued: `test-ee.sh` now writes `cmd_issue.stamp` immediately
before the launch, and `timing-report.py` gained a **command → controllers** column that starts where
the swap's clock starts.

## The three arms

Same image, same host, same day, same end predicate — the ROS stamp of the last `Configured and
activated` — and, now, the same start event: the instant the command leaves the shell.

| arm | what it does | start → end | N | measured |
| --- | --- | --- | --- | --- |
| **A. cold relaunch** | the whole simulation from scratch at the target end effector (`ros2 launch tiago_pro_gazebo … no-end-effector`) | command issue → last activation | 3 | **10.3 s** (17.7 · 15.4 · 10.3) |
| **B. hand restart of the affected set** | what Module Manager does today: stop `rsp`/`move_group`/`play_motion2`/graspers, delete the entity, respawn it, relaunch the five, run the spawners (`test-swap.sh`) | stop command → last activation | 3 | **37.5 s** (37.5 · 42.2 · 41.5) |
| **C. Cake swap** | one `apply-plan` over the admin socket; the helpers do the delete/respawn and the spawners in-process, the engine stops and starts the seven slots | apply request → last activation | 3 | **19.0 s** (19.0 · 19.2 · 20.6) |

## What the table says

1. **Against the like-for-like mechanism, Cake is ~2× faster.** A hand restart of exactly the same set
   does the same robot work and takes 37.5 s where the transaction takes 19.0 s. The difference is not
   Cake's transaction (82–340 ms): it is that the helpers are one rclpy process each, run in parallel
   children, instead of a shell script paying `ros2` CLI startup and fixed sleeps serially.
2. **Against a cold relaunch, the swap is ~1.8× slower — and that comparison, now that both sides share
   a clock, is much less damning than 8.4×.** A relaunch reaches controllers-active in 10.3 s on this
   host today. Its cost is elsewhere: the world restarts, so every unrelated process is a new PID and
   nothing in the scene survives.
3. **The 3.0 s in the October baseline was not a start-to-ready number.** Measured today on the log
   clock, the same relaunch reads 9.4–16.0 s — the October runs were on an unloaded host and excluded
   launch startup. Any claim that quotes 3.0 s must say which start event it means.
4. **Criterion 4's answer, honestly stated:** a swap takes ~19 s where relaunching everything takes
   ~10 s on this host, and where restarting the same set by hand takes ~38 s. The swap's value is not
   speed; it is that the world and the other processes keep their identity, and that the change is a
   checked, recorded, reversible transaction.

## Caveats, stated

- **N=3 for every arm now.** C's third run is `cake-swap-29` (20.6 s). One further attempt
  (`cake-swap-28`) failed at **boot** and is kept: its `gzserver` log shows the controller manager
  loading and configuring 18 controllers in-process while every spawner in the step printed `Could
  not contact service /controller_manager/list_controllers`, i.e. **the state was right and the
  readiness lines were wrong** — `rswap-2`'s lesson in its final form. The fix is designed and not
  yet shipped: make the step's predicate the manager's state (one in-process `ListControllers`
  client) and use PAL's launch only as the means of loading what is genuinely missing. Until that
  lands, a boot can fail on this race, and the record names it rather than hiding it.
- **Arms A and B ran minutes apart, not interleaved**, on a host this session had already loaded with
  containers and builds. Absolute seconds would move on an idle machine; the *ratios* between arms
  measured the same day are the claim.
- **B is the rehearsal script, not a tuned restart.** Its 37.5 s pays `ros2` CLI startup per stage and
  1+1+1+2 s of unconditional sleeps. A person optimising the shell could do better; a Module Manager
  restart does worse (independent `start_modules`/`stop_modules` calls, no parallel wave). The rehearsal
  is the fair "as done today" reference.
- **B's `test-swap.sh` controller polls returned 0 controllers today** (the container's `ros2 control
  list_controllers` answers nothing without `--no-daemon`, C5 in
  `FINDING-first-container-contact.md`), so its `swap_seconds` field (185–196 s) is the legacy
  artifact of a 120 s launch timeout. The B numbers above come from the script's own *stage stamps* via
  `swap-timing.py` (stop → last activation), which do not depend on that poll. That the poll is broken
  is itself worth knowing: the rehearsal's readiness predicate is not reproducible today, and the Cake
  driver reads verdict files instead.

## Reproducing

```bash
# A — cold relaunch, command-issue clock (3 runs)
for i in 1 2 3; do ./pal-findings/test-ee.sh no-end-effector cmdclock-noee-$i 60 $((90+i)); done
python3 pal-findings/timing-report.py pal-findings/runs/cmdclock-noee-*

# B — hand restart of the affected set (3 runs)
for i in 1 2 3; do ./pal-findings/test-swap.sh no-end-effector bench-b-$i $((95+i)); done
python3 pal-findings/swap-timing.py pal-findings/runs/bench-b-1

# C — the Cake swap (each run is a full boot + swap + shutdown, ~4 min)
./demo-b/run-swap.sh          # grep the record for "measure":"criterion-4-clock"
```
