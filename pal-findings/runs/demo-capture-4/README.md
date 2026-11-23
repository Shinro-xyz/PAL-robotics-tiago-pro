# demo-capture-4

Recorded 2026-11-23 22:03 UTC · virtual screen 2048x1152 · 10 fps

The run on screen is `pal-findings/runs/cake-swap-30/` — every fact in
the panel comes from that directory, so the video can be checked against the record.
The panes are drawn on a private `Xvfb` display by `demo-b/capture/run-demo.sh`; the
desktop's X root is not capturable on KWin/Wayland (see that script's header).

| file | size | sha256 |
| --- | --- | --- |
| `demo-capture-4.mp4` (share, committed) | 2 MB | `16c9db79b23cb129dd5eea0e084b601b8b6860dd8de1a5f7297e4494a55b7f8d` |
| `master.mkv` of attempt-1 (full quality, NOT committed) | 8.4M | `3deeb985015a5d4d68a6c33c60d7e1433d0c01d9cbd8bb9ab7502a2d6751b2bd` |

| claim on screen | the row it comes from |
| --- | --- |
| the transaction committed | `record.jsonl` → `apply-plan` |
| the affected set was derived | `record.jsonl` → `predicted`, `verdict` |
| the injected check failed, and the record names it | `record.jsonl` → `target-stack` |
| the revert recovered the previous end effector | `record.jsonl` → `revert-apply`, `reverted` |
| nothing outside the affected set was disturbed | `record.jsonl` → `reverted`: gzserver's pid |
| the viewer is not a slot | `record.jsonl` → gzclient pid 1 |
| the stack refused and nothing moved | `record.jsonl` → `target-stack`, `reverted` |

Swap exit code: **6** (0 or 5 = the swap held; 6 = a fault run proving criterion 3).
