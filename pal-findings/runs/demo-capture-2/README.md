# demo-capture-2 — the fault run, on video (criterion 3)

Owner: Adil · Recorded 2026-11-23 12:09 UTC · 157 s · 2048×1152 virtual screen, 10 fps

This is the second of the pair. `demo-capture-1` shows the swap working; this one shows **the
swap failing on purpose and Cake putting the robot back**. Left: gazebo. Right: the panel
following `pal-findings/runs/cake-swap-26/` live, which sits beside this file.

## Where to look

Times in this file are the video's. The panel's header and row stamps are the **record's** clock,
which starts about 28 s earlier (the stack booted before the recording did), so a row stamped
`02:02` lands on screen near 1:34.

| video time | what happens |
| --- | --- |
| 0:00–0:39 | the stack boots on `pal-gripper`; the engine refuses a no-op commit before the real one |
| 0:39 | the swap commits in 134 ms, and the model is replaced: the arm loses its two-finger gripper |
| 0:55–1:34 | the injected fault shows up. `spawners refused — fail missing=criterion_three_absent_controller` appears in the panel's EBR strip, and the `target-stack` row is written `ok:false` at 1:34 |
| 1:34–1:35 | the revert's `model_swap.py` re-spawns the entity: the world goes empty for 1.2 s, measured as the second and last empty interval in the take. The model is back before the panel can call the stack healthy — that gap is the swap's own clock, paid again in the other direction |
| 1:56 | `revert-apply`: `the previous Plan applied as a forward transaction (COMPLETED)` — a *forward* apply, not `RequestRollback` (see `demo-b/FINDING-swap-clock-2026-11-19.md` for why) |
| 1:58 | `ok:true reverted — pal-gripper is active again via apply-previous-plan: gripper link back (present:1), gzserver pid 171 (was 171)` |

The fault is not a crash: it is a controller name that no package can load, added to the target
Plan. The swap commits, the stack comes up *without* one of its controllers, the health gate
refuses to call that healthy, and the record names the missing controller. That is the
roadmap's criterion 3, and the exit code says so — **6**, which `run-swap.sh` emits only when the
injected check failed *and* the recovery was measured (`revert-apply`, `reverted` both true) and
no other row is `ok:false` except the rollback's own `verdict` and the teardown leak.

## The honest caveat about the picture

The panel is the proof. The world pane corroborates it, but the model change is **small at this
camera distance** — the robot is further from the camera in this take than in `demo-capture-1`, so
"gripper" and "bare flange" differ by a few pixels rather than by an obvious silhouette. Measured
rather than eyeballed: a 70×60 crop of the arm tip scores SSIM 0.931 between the before (0:20) and
the faulted frames (1:40), and 0.957 between before and after the revert — a real difference, and
not a legible one. If you want the silhouette, watch `demo-capture-1`.

What the panel measures instead, in one line: `reverted … gripper link back (present:1), gzserver
pid 171 (was 171)` — the link is back in the description, and the world process never moved.

| file | size | sha256 |
| --- | --- | --- |
| `demo-capture-2.mp4` (share, committed) | 2.5 MB | `db33faa53c739055a427113c7d2090d74f28e302ad695a3f27823750a3bafbfa` |
| `attempt-1/master.mkv` (full quality, **not** committed) | 8.1 MB | `05434b9e4559f18bdf17e859f25dafc296ca12b47561ae1846961c3e920b6dcf` |

| claim on screen | the row it comes from |
| --- | --- |
| the swap committed before the fault was seen | `record.jsonl` → `apply-plan` (COMPLETED in 134 ms) |
| the injected check failed, and it is named | `record.jsonl` → `target-stack` (`missing=criterion_three_absent_controller`) |
| nothing outside the affected set was disturbed | `record.jsonl` → `reverted`: `gzserver pid 171 (was 171)` |
| the revert was a real transaction, not a rollback call | `record.jsonl` → `revert-apply` (phase COMPLETED) |
| the previous end effector is back | `record.jsonl` → `reverted` (`gripper link back (present:1)`) |
| one check failed and the rest held | `record.jsonl` → `verdict` |
| the shutdown leak (F2) | `record.jsonl` → `teardown` (`ok:false`) — shown, not hidden |
| the viewer is not a slot | `record.jsonl` → `gzclient pid 1 in tiago-swap-26-viewer` |

Reproduce with `./demo-b/capture/run-demo.sh --fault` (see `demo-b/capture/README.md`). Takes are
retried, and this path needs it: of sixteen fault runs recorded so far, five stalled on the revert
with no helper verdict at all, and three more read a stale one from the failed generation
(`demo-b/FINDING-revert-stall-2026-11-23.md`). That is why this capture is take 1 of 1 — luck, not
reliability.
