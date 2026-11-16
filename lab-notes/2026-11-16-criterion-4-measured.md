# 2026-11-16 — criterion 4 measured: a swap beside a relaunch

Owner: Adil · Session: round the repo up after Demo A, start Demo B

## Did

1. Re-ran Demo A's four checks and the baseline report, to know the repo was still green:
   `verify_blocks.py` 61/61 · `check_coverage.py` 74 files / 0 gaps · `parity.py` 4/4 ·
   `admit.py` 5/5 · `timing-report.py` reproducing 4.5 s / 3.0 s (log clock) and 8 s / 7 s (poll clock).
2. Rewrote the spawners step in `test-swap.sh`: it no longer waits for
   `default_controllers.launch.py` to exit (that launch never returns — a `twist_relay` death loop keeps it
   alive) and no longer polls DDS. It tails `spawners.log` for `Configured and activated` and stops when
   the expected count is reached — the same line and stamp the relaunch baseline is measured on.
3. Added `logs/stamps.txt` (whole seconds with fractions) beside the human `trace.txt`, so a stage boundary
   is exact rather than rounded down, and `from_ee`/`to_ee`/`spawners_ready_seconds` to `meta.txt`.
4. Wrote `swap-timing.py`: derives stop → all-controllers-active from a run's own logs, plus the per-stage
   breakdown and the witness-PID comparison.
5. Ran **3 swaps per direction**, plus one repeat after a failed run: `runs/tswap-{b,c,d}`,
   `runs/rswap-{1,3,4}`. Wrote `TIMING-swap-vs-relaunch.md`.

## Found

- **measured.** Swap, stop → all new controllers active, min-of-3: **25.3 s** (gripper → no end effector)
  and **27.2 s** (no end effector → gripper). Cold relaunch to the same predicate: **3.0 s / 4.5 s**. The
  swap is 6–8× slower. Criterion 4 wants both numbers, not a winner, and the swap must be sold on custody.
- **measured.** Witness PIDs (`gzserver`, `twist_mux`, `twist_marker`, `joystick_relay`, `add_analyzer`)
  identical in **6 of 6 good runs**; all five die and are recreated in a relaunch.
- **measured.** The controllers activate in **2.1 s** (min-of-6) once the model is spawned. Of the swap's
  25.3 s, ~5.6 s is work; the rest is this script (5 s of unconditional sleeps, ~11 s of `ros2 service call`
  CLI startup, a 5 s fixed wait after `robot_state_publisher`).
- **measured, and the interesting one.** `runs/rswap-2` failed: `arm_right_controller`'s spawner sat on
  `waiting for service /controller_manager/list_controllers` and never errored or exited. The run reached
  "last controller activated" at 28.0 s — inside the good range — with 6 of 7 controllers, and
  `probe-plan-check.py` returned **rc=1**. A hang is not a crash, so "exit code = readiness" would wait
  forever; and "spawned" is not "healthy".
- **derived.** The 29 Oct rehearsal's 144 s / 149 s was 240 s of script timeout split across two runs. The
  correction is recorded in that document, next to the claim it replaces.
- **measured, unretained.** A first attempt at readiness polled `ros2 control list_controllers` every 2 s
  and lost `torso_controller` the same way. The run directory was deleted while the script was being fixed,
  so the observation is not backed by an artifact; `rswap-2` shows the same stall with no polling, which is
  why the log-tail version is the one kept.

## Changed

- `test-swap.sh` — spawners step ends on readiness, not on the process; new stamps file; new meta keys.
- `pal-findings/SWAP-REHEARSAL-2026-10-29.md` — the "~25–30 s, bounded by a timeout" paragraph is marked
  superseded, with the measured numbers beside it.
- `pal-findings/TIMING-swap-vs-relaunch.md` — new: criterion 4's artifact.
- `README.md` — map refreshed (the `pal-findings` docs that existed but were unlisted, `ledger.md`,
  `parked/`), and the stale "no remote yet" line replaced with the GitHub remote.
- Root-level `navigation_public_sim.launch.py.fixed` / `.diff` removed: the fixed file was byte-identical to
  `tiago-pro-sim/…fixed`, and the diff now lives beside it.

## Next

- Demo B item 0/1 per `G0-ANSWER-2026-10-28.md`: the placement probe (resident and sim in one container),
  then the teardown test for a `ros2 launch`-shaped slot. Plan and status: `../ledger.md`.
- The rswap-2 stall is the natural first fault for criterion 3 — it reproduces about once in four swaps and
  needs no injection.
