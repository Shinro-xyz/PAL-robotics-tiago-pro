# 2026-11-23 — the README rewrite finished, and the captures' timeline measured

Owner: Adil · Session: finish the README that explains the system, and check its claims against the takes

## Did

1. Rebuilt the swap animation from the master, not from the share encode:
   `docs/img/swap.gif` — 480×480, 8 fps, 10.5 s, 324 KB, two-pass palette (96→128 colours,
   `stats_mode=diff`, bayer dither). Crop `340:340:520:400` of the world pane, window 0:35.5–0:46 of
   `pal-findings/runs/demo-capture-1/attempt-1/master.mkv`.
2. Measured *when* the world is empty instead of reading it off the timeline by eye: per-frame
   `signalstats` `YAVG` on the same crop, grouped into intervals.
   - `demo-capture-1`: **one** interval, 38.5–39.6 s (12 frames). Mean luma rises to 146.73 — the
     empty world is the brightest thing in the frame.
   - `demo-capture-2`: **two**, 38.6–39.8 s (the swap) and 93.9–95.1 s (the revert).
3. Fixed five claims in `README.md` that did not survive the check (below), and two in the capture
   READMEs.
4. Re-ran what the repo runs offline: `demo-b/tests/test_helpers.py` 5/5, `demo-b/capture/test_panel.py`
   21 tests, both green.

## Found

- **derived — the swap is visible, and it is the only thing visible.** "The world goes briefly empty"
  is now a measurement: one YAVG excursion above 146.1 in 105 s. That is `DeleteEntity` → `spawn_entity`,
  i.e. the model replacement itself, and nothing else in either take produces it.
- **derived — the revert re-spawns the model ~20 s before the rows that can say so.** In
  `demo-capture-2` the second empty interval starts at 93.9 s, immediately after `target-stack` fails
  (`ok:false`, the missing controller named). `revert-apply` and `reverted` land at 1:56 / 1:58 on the
  video's clock. The gap is the stack coming up: the revert pays the same ~19 s swap clock the forward
  direction pays, and the panel can only report health once it has paid.
- **derived — the panel's header clock is the span of the rows on disk, not a wall clock**
  (`demo-b/capture/panel.py:366`), so it is frozen between rows and jumps when the next arrives. The
  record starts 28–30 s before the recording does (the stack booted first), which is why a row stamped
  `02:02` appears on screen near 1:34. Both READMEs now say so once, at the top, rather than leaving a
  reader to conclude the video and the record disagree.
- **correction — `12.4 s` and `cake-swap-10` had nothing behind them.** The clock row cited a run
  directory that exists in neither the tree nor the history (`ls -d pal-findings/runs/cake-swap-10` →
  absent; `git log --all -- pal-findings/runs/cake-swap-10` → empty). Every recorded
  `criterion-4-clock` row says 18.7 / 19.0 / 19.2 / 20.6 s, plus one 157.5 s timeout artifact. The row
  now states **19.0 s min-of-3 (19.0 · 19.2 · 20.6)** and 18.7 s on the filmed run.
- **derived — the 7-controller number is not in `controllers`.** `record.jsonl` `controllers` rows are
  5/5 throughout; the 7 is in `revert-apply` ("revert: 7 controllers active"). The evidence cell named
  the wrong row.
- **derived — Demo A's numbers had drifted.** `demo-a/EXHIBIT.md` now reports **5 blocks / 74
  declaration files / 0 gaps** and **61/61** assertions; the 47 is the two public end effectors'
  file mapping (28 + 19), not the declaration count. The README cell now says both.
- **derived — the 4.1 s stall has recurred.** `FINDING-transaction-ordering.md` records three
  occurrences and rates it `1 in 3–10` runs, `[unverified]` as to cause; the README said "one apply in
  eight", which understated it.

## Changed

- `README.md` — the swap animation inline, the two-clocks note, and the five claims above.
- `pal-findings/runs/demo-capture-1/README.md` — 0:42 → **0:38.5–0:39.6**, with the measurement that
  says so.
- `pal-findings/runs/demo-capture-2/README.md` — the revert's world change added as its own row; the
  two-clocks note; "thirteen fault runs" → **sixteen** (5 stalled with no verdict, 3 more read a
  stale one, per `demo-b/FINDING-revert-stall-2026-11-23.md`).
- `docs/img/swap.gif` — replaced with the moment crop (the previous one was the whole 16 s world view,
  where the wrist is ~20 px and the change is invisible).

## Next

1. The GIF now shows *the world emptying*, which is the swap; it still does not make the wrist change
   legible at README width. If that matters, the honest artifact is a side-by-side inset (before/after
   wrist at 4×), not a bigger animation — the panel row is the proof either way.
2. Unchanged and still open: N.6/N.8's `demo-b/record.py` (criterion 5's one export file), the revert
   stall, F2's teardown leak.
