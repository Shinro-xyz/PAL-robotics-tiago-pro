# Ledger — exchange

Owner: Adil · Last updated: (session that wrote this plan) · Format: numbered steps, one line each,
each with **what changes / why / how it is checked / what it may touch**. Completed steps get a
verdict line appended; nothing is deleted. Commit protocol per `AGENTS.md`: present, wait for "go",
then commit + push that boundary.

---

## Status at plan time

- **Demo A:** complete. 5 blocks, 74 declaration files answered / 0 gaps, 61/61 assertions, 4/4 parity,
  5/5 admission, 4/5/12/25/50/122 round-trip families with 0 added lines (decl. mode). Deliverable:
  `demo-a/EXHIBIT.md`. The `ALLEGRO-provenance.md` correction (3 allegro commits in `pal_sea_arm`,
  zero in `pal_sea_arm_simulation`) is already in the file (line 94).
- **Phase 1 baseline:** measured (min-of-3 × 2 values) but **untracked**: `pal-findings/BASELINE-relaunch-2026-10-29.md`,
  `pal-findings/runs/baseline-{1,2,3}/`, `runs/baseline-noee-{1,2,3}/`, `timing-report.py`.
- **Swap rehearsal:** done, both directions (gripper↔no-EE), criteria 1+2 hold; 144–149 s raw with a
  known 2×120 s `default_controllers.launch.py` timeout; clean critical path ~25–30 s, unmeasured.
- **G0:** route B signed in `G0-ANSWER-2026-10-28.md`: one supervisor slot per ROS node, no engine crate
  change, items 0–5, 7–13 days.
- **Repo:** remote `git@github.com:Shinro-xyz/PAL-robotics-tiago-pro.git`, main in sync; untracked
  leftovers as above plus `parked/cake-pi-extension/` (two files, parked side work).

---

## Part 0 — round the repo up

**0.1 — Track the Phase 1 baseline evidence.**
What changes: `git add pal-findings/BASELINE-relaunch-2026-10-29.md pal-findings/timing-report.py pal-findings/runs/baseline-*/` → one commit `(feat): record the relaunch baseline — min-of-3, two clocks`.
Why: it is criterion 4's reference number (`swap vs full relaunch, same clock`) and it currently exists only on this disk.
How checked: `git status` clean afterwards; `python3 pal-findings/timing-report.py pal-findings/runs/baseline-*/ pal-findings/runs/baseline-noee-*/` still reproduces the two numbers (4.5/3.0 s log clock).
May touch: those paths only.

**0.2 — Resolve the root-level launch-file duplicates.**
What changes: delete `/navigation_public_sim.launch.py.fixed` (4292 B) and `/navigation_public_sim.launch.py.diff` after diffing against `tiago-pro-sim/nav…fixed` (4292 B) and the bug report's references; keep one canonical copy under `tiago-pro-sim/`.
Why: the working set map (`README.md`) already declares `tiago-pro-sim/` as the home of the navigation bug; two live copies will drift.
How checked: `diff` shows the copies are identical before deletion; `rg -n "navigation_public_sim" bug-report-pal-tiago-pro-nav.md README.md` shows no reference to the root copies, or references updated.
May touch: those two root files, `bug-report-pal-tiago-pro-nav.md`, `README.md`.

**0.3 — Refresh the map.**
What changes: `README.md` table gains the files that exist but are unmapped: `SWAP-REHEARSAL-2026-10-29.md`, `BASELINE-relaunch-2026-10-29.md`, `EMAIL-2026-10-29-pal.md`, `parked/`, and the `lab-notes/` directory.
Why: a stranger reads the map first; three of Demo B's inputs are invisible today.
How checked: every row of the table names a path that exists, and `ls` contradicts no row.
May touch: `README.md` only.

**0.4 — Commit boundary:** steps 0.1–0.3 as one commit (single change set: "tidy after Demo A"), presented for review, then commit + push on "go".

### Status log

**2026-11-16 — Part 0 done, plus criterion 4's numbers.**

- **0.1 done.** Baseline evidence staged for commit: `BASELINE-relaunch-2026-10-29.md`, `timing-report.py`,
  `runs/baseline-{1,2,3}/`, `runs/baseline-noee-{1,2,3}/`. `timing-report.py` re-run and reproduces
  4.5 s / 3.0 s (log clock) and 8 s / 7 s (poll clock).
- **Criterion 4 measured (not in the plan, added on request).** `test-swap.sh`'s spawners step now ends on
  readiness instead of on a launch that never exits (the 120 s timeout is gone), and writes
  `logs/stamps.txt` + `from_ee`/`to_ee`/`spawners_ready_seconds`. `swap-timing.py` derives the swap clock
  from a run's own logs. 3 swaps per direction: **25.3 s** (gripper → no-EE) and **27.2 s** (no-EE →
  gripper), stop → all controllers active, against **3.0 s / 4.5 s** for a cold relaunch on the same clock.
  Witness PIDs identical 6/6. Artifact: `pal-findings/TIMING-swap-vs-relaunch.md`; the rehearsal document's
  superseded ~25–30 s guess is corrected in place.
- **A swap failed and was kept.** `runs/rswap-2`: one controller's spawner never activated, the run still
  reached the timing predicate inside the good range, and the plan check returned rc=1. Recorded as the
  reason Demo B needs a deadline per step and a state-based health predicate — and as the natural first
  fault for criterion 3.
- **0.2 done.** Root `navigation_public_sim.launch.py.fixed` was byte-identical to the copy in
  `tiago-pro-sim/` (4292 B); the `.diff` moved beside it, the root copies deleted, and
  `tiago-pro-sim/README.md` now points at the sibling file.
- **0.3 done.** `README.md`: the unlisted `pal-findings` docs are rows, `ledger.md` and `parked/` are rows,
  and the stale "no remote yet" line names the GitHub remote.
- Demo A re-verified after the edits: 61/61 · 74 files / 0 gaps · 4/4 parity · 5/5 admission.
- Lab note: `lab-notes/2026-11-16-criterion-4-measured.md`.

---

## Part 1 — start Demo B (route B; items renumbered from `G0-ANSWER-2026-10-28.md`)

**Standing assumptions** (state now, revisit on evidence):
1. Swap pair is the fallback: `pal-pro-gripper` ↔ `no-end-effector`. Justified: the Allegro block's
   `admission.simulation = none` (measured, `demo-a/README.md`), and the rehearsal proves both directions.
2. The Cake resident runs **inside the same throwaway container** as the sim (bind-mounted binaries,
   image never mutated), so a slot's child is the sibling `ros2` process directly. Alternative — child
   command is `docker exec` — rejected: `terminate_child` SIGTERM would hit `docker exec`, not the node.
   **This is the one placement decision to verify in step 1.1 before anything else.**
3. Criteria 1–5 are taken from the roadmap, frozen. If a G1 freeze note is wanted as an artifact, it is
   step 1.0, half an hour.

**1.0 — Freeze the criteria as an artifact (optional, 0.5 h).**
What changes: new `pal-findings/DEMO-B-criteria.md` — criteria 1–5 verbatim + each one's predicate, probe and pass line.
Why: criterion 3 and 5 need named checks to be measurable; the roadmap's candidate list is not an artifact in this repo.
How checked: each criterion row names a command that already ran somewhere else in this repo (`test-swap.sh`, `timing-report.py`, `probe-model-respawn.sh`).
May touch: `pal-findings/DEMO-B-criteria.md`, `README.md` row.

**1.1 — Placement probe (item 0 opener, 0.5 d).**
What changes: a probe script (host, like `test-swap.sh`) that starts a throwaway container with the resident (existing `plan-resident` build) bind-mounted, spawns one trivial child via one supervisor slot inside it, and proves: fork works, child PID visible inside the container, `terminate_child` SIGTERM stops the ROS-shaped child, the child dies with the owned thread.
Why: every item below assumes the resident can hold ROS children in the sim environment; it is unproven and it is cheap.
How checked: a `runs/placement-1/meta.txt`-style record: child PID, PID unchanged after Recreate, no orphan after stop (`ps -ef` inside container = pre-swap set).
May touch: `pal-findings/probe-placement.sh`, `pal-findings/runs/placement-*/`. No Cake code.

**1.2 — Teardown of a `ros2 launch`-shaped slot (item 0 remainder).**
What changes: same probe pointed at a per-node launch file (`robot_state_publisher.launch.py`): signal the launch PID the way the supervisor would, read `ps` after.
Why: the rehearsal used per-node launches for the "up" path; Phase 0 showed the *main* launch orphans children. This decides whether a slot may ever be a launch file (and thus whether launch decomposition is optional or mandatory).
How checked: `ps -ef --forest` inside the container, before/after record; orphan count = 0 or the finding written down.
May touch: `pal-findings/probe-teardown.sh`, `pal-findings/runs/teardown-*/`.

**1.3 — N-slot Plan builder (item 1, 1–2 d).**
What changes: generalize `shinro-cake/crates/lekiwi-supervisor/src/demo.rs::build` (currently hardwired to one slot, `wire.rs::SLOT_NAME = "supervisor.lekiwi"`) so a builder takes a slot set — same implementation (the supervisor capsule), N distinct config blobs (child argv, cwd, stop signal, restart bound), and emits a staged store + Plan naming N slots.
Why: CAKE-UPD-002 + the one-supervisor-per-slot shape are the whole of route B; the affected set, the witnesses and the rollback all key off this.
How checked: `cargo test -p lekiwi-supervisor` (extended `tests/demo_plan.rs`): N-slot Plan round-trips, per-slot config blob digests differ, capsule digest shared; the resident's plan listing shows N instances.
May touch: `crates/lekiwi-supervisor/src/demo.rs`, `crates/lekiwi-supervisor/tests/demo_plan.rs` (or a sibling `tiago-demo` crate so `lekiwi-supervisor` stays the exemplar). **Coordination note:** `shinro-cake` is galimba's repo with a ratification workflow — landing code there needs a separate decision or a sibling crate/repo agreed first. No engine crate.

**1.4 — Launch decomposition (item 2, 2–4 d).**
What changes: a slot table that replaces `tiago_pro_gazebo.launch.py`'s 19 processes: 6 long-lived slots (gz, rsp, mg, pm2, gs1, gs2) + the 9 one-shots (ground, first spawn, 5–7 spawners) run as **steps with exit codes**; `default_controllers.launch.py` is never a slot or step (its `twist_relay` loop is what made the rehearsal 120 s — readiness comes from the controller set, not a process); the gz slot keeps a config that does not change across the swap, and delete+spawn is a step between Quiescing and Activating, so gzserver's PID survives (the criterion-1 witness).
Why: the swap must stop only the affected set and keep `gzserver`'s PID — both already proven by hand; this step makes the composition layer do it.
How checked: with a Cake-run swap, `runs/swaptree-1/` records: 0 controllers after spawn → spawners re-run → expected controller count (7/5), gzserver PID identical, witness PIDs identical.
May touch: `pal-findings/` probe scripts + a new `demo-b/` directory (slot table, step commands, per-slot configs); no launch-file edits in `pal-findings/repos/`.

**1.5 — Health probe (item 3, 2–4 d).**
What changes: (a) a checker CLI in this repo — one exit code answering "expected controllers active, EE link in TF, `compute_ik` OK, `plan_kinematic_path` OK" (the rehearsal's own checks, re-used verbatim); (b) the capsule wrapper around it whose `health()` reports the verdict instead of `recompute_health`'s "spawned = HEALTHY".
Why: criterion 2 is invisible to module health today; this is the only genuinely new primitive in the estimate.
How checked: `python3 demo-b/check_health.py <tag> <expected-controllers>` exits 0 on a good after-state and names the failed predicate with a non-zero code; the capsule's health() returns DEGRADED when a controller is missing (tested with an intentionally wrong expectation).
May touch: `demo-b/check_health.py`, a small capsule crate (or config-only if the existing supervisor can exec the checker as safe-stop/step — decide during 1.4).

**1.6 — Descriptors with ROS-side provides/requires (item 4, 1–1.5 d).**
What changes: per-slot descriptors whose `[[provides]]`/`[[requires]]` are the ROS-side facts listed in Demo A's blocks (`runtime.modules`, controller names, topics) so `plan_actions` derives the affected set from declarations instead of a hand list.
Why: this is Demo B's headline — "Cake derives the affected set from declarations" — and it is where Demo A's blocks pay off (`blocks/*.yaml` carry `runtime.modules` today).
How checked: flip one declaration (e.g. add `gripper_grasper` to a block's runtime set) and the closure plan changes membership accordingly; `cargo test` for the descriptor→closure link.
May touch: `demo-b/descriptors/`, `crates/cake-descriptor` fixtures only.

**1.7 — Verdict into the record (item 5, 0.5–1 d).**
What changes: route the health probe's failed-predicate name into the flight record/rollback entry, and export one readable file (criterion 5).
Why: criterion 3 and 5 are both decided by the record: rollback names the failed check, and PAL can read one file.
How checked: fault injection (broken controller configuration in a slot config) → transaction ABORTED → previous plan restored (controllers back to before-state) → exported record names `spawner_<name> exit != 0` or the exact failed check.
May touch: `demo-b/`, one event-code addition on the capsule side; flight/journal unchanged.

**1.8 — End to end, criteria 1–3 once (Phase 2 done-when).**
What changes: a full scripted Cake-run swap, gripper→no-EE→gripper, in a fresh throwaway container.
How checked: `demo-b/run-swap.sh` produces `runs/cake-swap-1/`: same witness PIDs (c1), controllers+TF+IK+plan pass (c2), injected-fault run with rollback + named check (c3).
May touch: `demo-b/run-swap.sh`, `demo-b/`.

**1.9 — Prove (Phase 3): fault matrix, timing beside baseline, export, screen recording.**
How checked: min-of-3 swap timings on the **log clock** (the same clock as `BASELINE-relaunch`, per that doc's instrument paragraph), criterion-3 fault matrix ≥3 injected faults, one exported record file, criteria 1–5 pass on a fresh container.

---

## Open questions (carried, not solved by this plan)

1. **Where does 1.3's code live?** New crate in `shinro-cake` (needs galimba's ratification flow), a sibling demo repo, or inside `exchange/demo-b/` against the installed ABI. Decide before 1.3.
2. **Can the resident hold six owned threads in the container's RAM budget?** One thread per slot by design (CAKE-ABI-014) — trivial on this laptop, but measure during 1.1.
3. **Spawner steps as Cake steps vs supervisor children:** one-shots exit non-zero per failing controller, which is the readiness signal; whether they are Plan steps (processes, transient) is a small design choice in 1.4.
4. **`play_motion2` motion lists** for the new value were never exercised in the rehearsal; include or explicitly exclude from the health predicate in 1.5.
5. Dates: the roadmap's G2 = Fri 20 Nov, session week of 23 Nov; 1.3–1.7 estimate 7–13 days from the G0 answer — the 6 Nov mid-point check applies.

## Verify what a stranger runs

- Demo A still green: `python3 demo-a/tools/verify_blocks.py && python3 demo-a/tools/check_coverage.py && python3 demo-a/tools/parity.py && python3 demo-a/tools/admit.py`
- Baseline: `python3 pal-findings/timing-report.py pal-findings/runs/baseline-*/ pal-findings/runs/baseline-noee-*/`
- Rehearsal: `pal-findings/test-swap.sh` (host; container from the pin in `pal-findings/runs/README.txt`)
- Cake side (1.3+): `cargo test -p lekiwi-supervisor` in the shinro-cake checkout
