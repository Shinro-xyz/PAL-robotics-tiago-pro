# demo-capture-1 — the end-effector swap, on video

Owner: Adil · Recorded 2026-11-23 11:48 UTC · 105 s · 2048×1152 virtual screen, 10 fps

Left: gazebo's view of the world. Right: `demo-b/capture/panel.py` following the run as it
happens. **Every fact on screen comes from `pal-findings/runs/cake-swap-18/`**, which sits beside
this file, so the video can be checked against the record row by row — that is why the panel is
recorded rather than narrated.

**Where to look.** At 0:20 the right arm reaches out and ends in a two-finger gripper. From 0:38.5
to 0:39.6 the world goes briefly empty: that is `model_swap.py` deleting and re-spawning the entity,
which is the swap itself, not a glitch — measured as the only empty interval in the take (the world
pane's mean luma rises to a clean 146.7 for 12 consecutive frames, and nothing else in the 105 s
does). By 0:42 the robot is back, and from 1:05 the same arm, same world, ends in a bare flange.
The panel says the same thing in words — `gripper link present:1 at boot → absent:0 after` — and
every verdict row turns `ok:true`, one after another.

Run order: the world loads under the panel's live row stream, the robot resolves and the stack
settles, the engine refuses a no-op commit before the real one (`engine-refusal`,
`refusal-nothing-moved`), the swap (`apply-plan`, `gz-witness`, `controllers`, `description`,
`plan-check`, `world-object-survived`), then the shutdown.

| file | size | sha256 |
| --- | --- | --- |
| `demo-capture-1.mp4` (share, committed) | 1.0 MB | `f8b89fd8c591c23cd62a2e5386e8ee50a5a005b77738b9c0f90fa3fe11017e5e` |
| `attempt-1/master.mkv` (full quality, **not** committed) | 6.3 MB | `ab5ea785d19c811989910c2b9fbf89336bec5761831f402382a17ad6e8cd8460` |

| claim on screen | the row it comes from |
| --- | --- |
| the transaction committed | `record.jsonl` → `apply-plan` (COMPLETED in 90 ms) |
| gzserver's pid did not move | `record.jsonl` → `gz-witness`: gzserver pid 172 -> 172 |
| the affected set was derived, not declared | `record.jsonl` → `predicted` (`unchanged=[gz]`), `verdict` |
| generations: one slot stayed, seven were re-created | `record.jsonl` → `verdict` (`gz:1` vs `gs1:1→2`, …) |
| controllers 5/5 after the swap | `record.jsonl` → `controllers` (active == expected) |
| the gripper link left the description | `record.jsonl` → `description` (absent:0) |
| MoveIt plans with the new model | `record.jsonl` → `plan-check` (ik and plan, attempt 1 of 3) |
| the swap's own clock, 18.7 s | `record.jsonl` → `criterion-4-clock` (apply request → last `Configured and activated`) |
| the world object survived the transaction | `record.jsonl` → `world-object-survived` |
| the viewer is not a slot | `record.jsonl` → `gzclient pid 1 in tiago-swap-18-viewer` |
| the shutdown leak (F2) | `record.jsonl` → `teardown` (`ok:false`) — shown, not hidden |

Swap exit code: **5**. All three criteria held; 5 is the known teardown leak (four kinds of
process outliving the resident), an upstream drain bound tracked as F2. The panel shows that row
`ok:false` rather than colouring the verdict green, and `run-swap.sh` exits 5 so the leak cannot
be mistaken for a clean run.

The companion capture is `demo-capture-2`, the same swap with a fault injected — the one where
the rollback has to work.

Reproduce with `./demo-b/capture/run-demo.sh` (see `demo-b/capture/README.md`). The master's
sha256 is above so the share encode can be traced to the file it came from; the master itself
stays out of git — a 6 MB intermediate nobody re-downloads.
