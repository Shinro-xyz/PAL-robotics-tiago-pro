# demo-capture-3

Recorded 2026-11-23 21:59 UTC · virtual screen 2048x1152 · 10 fps

The run on screen is `pal-findings/runs/cake-swap-10/` — every fact in
the panel comes from that directory, so the video can be checked against the record.
The panes are drawn on a private `Xvfb` display by `demo-b/capture/run-demo.sh`; the
desktop's X root is not capturable on KWin/Wayland (see that script's header).

| file | size | sha256 |
| --- | --- | --- |
| `demo-capture-3.mp4` (share, committed) | 1 MB | `e3f112d8bd69193b084003119f59a78f885733adba8dc88b5729d907491e000b` |
| `master.mkv` of attempt-1 (full quality, NOT committed) | 6.5M | `9dcc2ac41fcb3978f083c34fd71deea8790aa0b8627ea5377662fa261cd736ce` |

| claim on screen | the row it comes from |
| --- | --- |
| the transaction committed | `record.jsonl` → `apply-plan` |
| gzserver's pid did not move | `record.jsonl` → `gz-witness`: gzserver pid 173 -> 173 |
| the affected set was derived | `record.jsonl` → `predicted`, `verdict` |
| controllers 5/5 after the swap | `record.jsonl` → `controllers` |
| the gripper link left the description | `record.jsonl` → `description` |
| the swap's own clock | `record.jsonl` → `criterion-4-clock`: 18.2 s |
| the viewer is not a slot | `record.jsonl` → gzclient pid 1 |

Swap exit code: **5** (0 or 5 = the swap held; 6 = a fault run proving criterion 3).
