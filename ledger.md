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

**2026-11-16 — the two-lane review, and what it cost.** `code-review-swarm` over `demo-b/` (mimo-v2.6-flash on
correctness, mistral-large-4 on quality): 21 findings, no SEV1, 4 SEV2. Two of the SEV2s were the fixture's own
assertion machinery — `check_pair` read `awk '{print $2}'` against lines that carry several names, so the
control slot was never asserted, and `child_of` end-anchored a tag that a *changed* slot spells
`<name>-<variant>`, so it would have failed forever on the first real swap. Both fixed and demonstrated (a
child carrying `end-effector-b` matches the prefix pattern and not the anchored one). Also fixed: absolute
out-dir canonicalised (the resident had refused a relative one), the duplicate `diff` collapsed onto
`slots::diff_facts`, whitespace in slot names refused, `--target` forwarded to the nested payload build,
`bin/sha256.txt` verified instead of write-only, the byte-spliced digest oracle replaced by `plan_digest` from
the builder, four stale doc claims corrected, two wrong upstream citations (`composition.rs:1624`,
`domain.rs:437`), and the evidence the findings cite now committed under `demo-b/evidence/` (it was under a
gitignored directory, against this repo's own rule). One finding is documented rather than removed: the config
blob carries an absolute child `working_directory` (the wire refuses an empty one), so a slot's digest is
deployment-local — `config.rs` says so now and `tests/plan.rs` pins both halves. `cargo test` 9/9; the fixture
still stops after `apply-plan B`, which is #47 part 2.

**2026-11-16 — N.0 found TWO blockers; the second is a documented product boundary.** After the payload fork
(decision: patch here, labelled — `demo-b/cake/payload/`), a three-slot Plan **activates**: `plan active …
resources=3 slots=3`, three capsules, three configs, three live children, clean shutdown, all under
`signature_policy = require`. An apply of the *same* Plan commits (`transaction_phase COMPLETED`). An apply
that changes **one environment value in one slot's configuration** aborts, cleanly, with nothing moved.
Cause, and it is upstream's stated bound (`cake-runtime/src/composition.rs:52-59`): configurations are loaded
once at start (`plan_entry.rs:592`) and a candidate's config is looked up in that same map
(`composition.rs:1636` → `ConfigurationNotHeld`); **`AdmitCapsule` is unimplemented on purpose** ("this
repository implements no `AdmitCapsule` … that bound is stated here rather than worked around"). Swapping an
end effector *is* a configuration change, so the demo as the roadmap describes it cannot commit on this
build. Write-up and four options: `demo-b/FINDING-configuration-not-held.md`. **Second decision point** — decided:
report it upstream and build around it. **Both findings are now [shinro-cake#47](https://github.com/Shinro-xyz/shinro-cake/issues/47)**
(sent 16 Nov 18:53 UTC, one report, two self-contained issues, the payload patch inline).

**2026-11-16 — N.0 built, and it found a blocker that changes the route.** `demo-b/cake` now exists: a
standalone crate that builds **offline** against the vendored Cake tree (12 s, first try), with the N-slot
Plan builder, per-slot configuration blobs, per-slot PERSISTENCE grants, a `tiago-plan` tool (build + diff)
and 6 unit tests green. One-slot Plans activate and run their child under `signature_policy = require` with
a freshly built capsule. **Two slots do not.** The supervisor payload mints its instance handle from a
counter inside its own mapping (`capsule/src/supervisor.rs:1492`), so every instance reports the same
`cake_instance_t`; the engine keys published ports by that handle, refuses the second as `AlreadyPublished`,
and tears the generation down (`creates=2 destroys=2 reason=port-refused stage=publish_pointers`). One
capsule for N slots fails even earlier, at the Plan check (`non-multi-instance-selected-twice`). So route B
as written cannot be built on this capsule: `multi_instance: false` is true of the payload and enforced
twice. Write-up and options: `demo-b/FINDING-n-slots-in-one-resident.md`. **This is the decision point —
N.1 should not start until it is settled.**

**2026-11-16 — Part 1 re-homed: everything lives in this repo.** The user moved the demo out of
`shinro-cake`; N.0–N.8 are unchanged in substance, but `demo-b/cake/` is a standalone cargo crate with
**read-only path dependencies into** `shinro-cake` (`cake-plan`, `cake-store`, `cake-runtime`,
`cake-admission`, `cake-target`, `lekiwi-supervisor`), vendored against their committed `vendor/` by
absolute path, with `plan-resident` + `admin-probe` copied artifacts (`demo-b/cake/bin/`, sha256
recorded — T068's "admits with the build tree deleted" property). Feasibility verified in the sources:
the supervisor capsule payload self-assembles in our build (`lekiwi-supervisor/build.rs` nests
`cargo build --offline` with the target dir under OUR `OUT_DIR` and `include_bytes!`-embeds the `.so`),
and the T051 reuse points are public (`deploy::signed_demo_capsule`, `drive::ConfigSpec`,
`demo::SigningKey`, `cake_plan::model::*`). `shinro-cake` is never written to — not even locally.

- **One new demo crate, `demo-b/cake` (in this repo)**, path-depending on `shinro-cake` read-only and reusing its supervisor capsule *unchanged*; the swap = two signed Plans (A/B) sharing 4 slots byte-identically, so the engine's own closure (`cake-runtime/src/closure.rs::plan_actions`, line 581) derives the affected set with no new engine code — the mechanism T056 already proved on one slot (`evidence/gate3/supervisor/replace.txt`).
- **Resident placement inside the PAL container** is assumed (the supervisor's children are direct forks; `docker exec` would make the child `docker`, not the node) and proven at N.2, not asserted.
- **The model swap is itself a slot** (`model-swap`) whose config changes per plan and whose child performs delete+spawn; the gz slot's config stays byte-identical so `plan_actions` never touches it (criterion 1 by construction, not by luck).
- **Spawners = one slot + a host-side step driver with a deadline** (`demo-b/spawner_step.py`) because PAL's spawners already exit non-zero per controller (G0 item 3, halved) and because runs/rswap-2 proved a stall needs a deadline, not an exit code.
- Fixture-first (N.0, no ROS), then real ROS children (N.1–N.3), then the end-to-end swap (N.4), then the checks (N.5–N.7) and Phase 3 (N.8).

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

## Part 1 — Demo B as N-slot Cake modules (route B, per `G0-ANSWER-2026-10-28.md`)

**Standing decisions** (each with its evidence):

1. **Everything Cake-side lives in this repo: `demo-b/cake/` is a standalone cargo crate** with path
   dependencies **into** `shinro-cake` (read-only): `cake-plan`, `cake-store`, `cake-runtime`,
   `cake-admission`, `cake-target`, `lekiwi-supervisor`. Feasibility verified against the sources:
   (a) every external dep is vendored/committed — our `.cargo/config.toml` replaces crates-io with
   `directory = "/mnt/E/github-projects/shinro-repos/shinro-cake/vendor"`, so both builds are offline and
   byte-identical to the workspace's; (b) the supervisor capsule payload is compiled by
   `lekiwi-supervisor`'s own `build.rs` (nested `cargo build --release --offline` in `capsule/`, target
   dir under OUR `OUT_DIR`) and `include_bytes!`-embedded — building our crate self-assembles a fresh,
   host-triple supervisor module without touching their tree; (c) `Pack`-surface reuse points are public:
   `lekiwi_supervisor::{pack::{elf_bytes, profile, manifest}, deploy::{signed_demo_capsule, ...},
   drive::ConfigSpec, demo::SigningKey}` and `cake_plan::model::{Plan, PlanSlot, PlanResource}`. (d) the
   **resident binaries are copied artifacts**, not dependencies: `plan-resident` + `admin-probe` from
   `shinro-cake/target/release/` land in `demo-b/cake/bin/` with their sha256 recorded (`T068` proves a
   resident admits capsules from any directory with the build tree deleted, so copies are legitimate).
   **shinro-cake is never written to, never committed to — not even locally.** Toolchain pinned to
   1.97.1 (`rust-toolchain.toml` here too, matching theirs, already installed).
2. **The resident runs inside the PAL container.** The supervisor's child is a direct `fork`+`exec`
   (`lekiwi-supervisor/capsule/src/supervisor.rs` header, “The child cannot outlive the resident”), so the
   child must be a sibling process — a `docker exec` child would be `docker`, not the node (SIGTERM would
   kill the wrong thing). The demo container gets `plan-resident` + the deployment tree bind-mounted; the
   image is never mutated. Placement is proven by the first test that forks a ROS child under the resident
   (N.2), not assumed.
3. **The transaction is a Plan-to-Plan apply over the real admin socket** (`cake-admin` op 106
   `ApplyPlan`, protocol.rs:386), the mechanism T056 proved for one slot (`evidence/gate3/supervisor/replace.txt`:
   `observer slot generation advanced, supervisor slot generation unchanged`). Two Plans, A and B — the two
   end-effector values. The affected set is derived by the engine: 4 slots' `config_digest` are identical
   across A and B → `plan_actions` (closure.rs:581) leaves them “unchanged”; the changed slots `Recreate`.
   That derivation is CAKE-UPD-002 doing its job — this is Demo B's headline and needs no new engine code.
4. **gz keeps its PID by construction:** the `gz` slot's config blob is byte-identical across both Plans,
   so it gets no action — but then the model swap must be performed by a slot that DOES change. That slot
   (`model-swap`) carries the target EE in its config (`TARGET_EE` env; env is config, and env is an argv
   element — a different arg is a different `config_digest`), and its child is the swap helper: wait for
   `/delete_entity`, call it, spawn from the new `/robot_description`, exit 0. `model-swap` is placed
   AFTER the six slots in `lifecycle_edges` (the Model's own “starts after” ordering), so the engine brings
   the new rsp/mg/pm2/grasper generation up around the swap's exit; the spawner slots re-do their
   controller loads with the new model, also at the new generation. Ordering A→B and B→A works the same
   way. **Open sub-question, settled in N.4's test:** a child that exits successfully makes its module
   report HEALTHY (recompute_health, supervisor.rs:386: any spawn is HEALTHY), so `model-swap`'s
   “done” signal is its exit event — the composition layer polls `/spawn_entity` presence rather than
   the health export.

### The slot table (both Plans; identical except where stated)

All slots are the **same implementation** — `dev.shinro.lekiwi.supervisor`, capsule digest shared — with
per-slot config blobs (that is the G0 answer's premise; CAKE-ABI-014's per-thread cost comes with it).
Plan A = 8 slots, Plan B = 6 (the grasper pair is genuinely gone, and `plan_actions`'s `remove` action
handles the difference — CAKE-UPD-001's vocabulary, already built).

| slot | child command (`argv` from the config blob) | plan A | plan B | long-lived? |
| --- | --- | --- | --- | --- |
| `gz` | `gzserver` with PAL's plugin args (from `tiago_pro_gazebo.launch.py`) | same | same | yes |
| `rsp` | per-node launch `robot_state_publisher.launch.py end_effector_<side>:=<VALUE>` | `<A>` | `<B>` | yes |
| `mg` | per-node launch `move_group.launch.py …:=<VALUE>` | `<A>` | `<B>` | yes |
| `pm2` | per-node launch `tiago_pro_play_motion2.launch.py …:=<VALUE>` | `<A>` | `<B>` | yes |
| `gs1`/`gs2` | `gripper_grasper_srv` ×2 (gripper only) | present | **refused by the block's admission (no grasp service for no-EE)** | yes |
| `model-swap` | the swap helper CLI; `TARGET_EE=<VALUE>` in its config | `<A>` | `<B>` | one-shot child |
| `spawners` | one supervisor slot whose child is a step driver that runs PAL's spawners in order and exits with the first failure | same argv (EE comes from the current robot at runtime) | same | one-shot child |

Spawners stay one slot, not 5–7: PAL's own spawners each exit with the controller's verdict — that is
G0 item 3's “free” health signal — but a slot per controller would multiply the owned-thread bill for
processes that live 2 s. The step driver (N.5) runs the 5–7 spawners serially inside one child and maps
their exit codes to one verdict; the deadline that `rswap-2` demands lives in that driver, not in the
supervisor module. `default_controllers.launch.py` is never a slot or step (its `twist_relay` loop made
the rehearsal 120 s; TIMING-swap-vs-relaunch.md).

Per-slot config encodes stop signal (`SIGTERM` default — measured: per-child SIGTERM stops these nodes and
the original `ros2 launch` does not resurrect them, SWAP-REHEARSAL “What it settled about stopping”),
`restart_bound` 0 for one-shot slots (one spawn, then terminal give-up semantics are the driver's, not a
crash loop), `terminate_deadline_ns` 20 s for the launch-shaped slots (launch files that orphaned children
per Phase 0 — the deadline is where the orphan question is answered for the demo; N.3 measures what the
grace actually needs), a PERSISTENCE-class log grant per slot (per-slot logs come free via `ck-grt`).

### N.0 — The fixture: a stubbed swap, all Cake, no ROS

**STATUS 16 Nov: built, and it found the blocker.** `demo-b/cake` builds offline from the vendored Cake tree,
`cargo test` is green (6 tests), one-slot Plans activate and run their child, and **two slots do not**: the
supervisor payload mints its instance handle from a counter inside its own mapping, so every instance reports
the same handle, the epoch domain refuses the second port publication, and the generation is torn down
(`reason=port-refused stage=publish_pointers`). One capsule for N slots is refused even earlier
(`plan non-multi-instance-selected-twice`). Full write-up with code citations and the three measurements:
`demo-b/FINDING-n-slots-in-one-resident.md`. Four ways forward are listed there; the cheapest honest one is
one line in their capsule (mint from `ctx.slot_handle`), which needs galimba's ratification. **Decision
needed before N.1.**

What changes: new `demo-b/cake/` (workspace-independent cargo crate, repo-root rust-toolchain.toml pinning
1.97.1): `src/slots.rs::build(options: SlotSet)` — N-slot generalisation of T051 (distinct `slot_uuid`
per slot via `cake_artifact::id128` over a demo-owned domain constant, distinct config digest, one
PERSISTENCE-class grant per slot; one shared capsule digest), `src/bin/tiago-plan.rs` printing the
T051-style manifest, and `.cargo/config.toml` vendoring from shinro-cake's committed `vendor/`. Binaries
`plan-resident` + `admin-probe` copied into `demo-b/cake/bin/` with sha256 recorded.
Why: the builder generalisation and the admin-socket transaction are the only genuinely new Cake-side
artifacts; N.0 proves both on the machine, under CI, before the sim's slowness and flakiness can muddy a
finding. A and B name two different stub children; a third Plan C changes only the gz slot's config to
prove the Recreate that CAKE-UPD-002 owes.
How checked: `cargo run -p tiago-plan build --slots stub-a` (in `demo-b/cake/`) produces Plans A and B;
then, via the copied `admin-probe` against the copied `plan-resident`: `ApplyPlan B` → `ListSlots` shows
the changed slots at generation 2, the unchanged slots at 1; the changed stub children got new PIDs, the
unchanged stub child kept its PID; the swap helper slot's child exit is in the flight ring;
`RequestRollback` restores plan A. Then A→C, C→B, B→C all apply, and the closure's unchanged slots never
move. The whole script `demo-b/cake/tests/fixture-swap.sh` exits 0.
May touch: `demo-b/cake/**` only (plus the two binary copies). Nothing in shinro-cake, nothing in
`crates/cake-*`, no launch files.

### N.1 — Launch decomposition, measured against PAL's own arguments

What changes: `demo-b/slots.yaml` — the table above with the real argv per slot, extracted from PAL's
per-node launch files (`robot_state_publisher.launch.py`, `move_group.launch.py`,
`tiago_pro_play_motion2.launch.py`, the grasper launch, `robot_spawn.launch.py`), PAL's arguments
preserved; `demo-b/build-plans.py` renders `slots.yaml` into per-slot config blobs + the two Plan
invocations of `tiago-plan`, and diffs the controller list it predicts (from Demo A's blocks —
`demo-a/blocks/pal-pro-gripper.yaml`, `demo-a/blocks/no-end-effector.yaml`) against PAL's own
`controllers.yaml.em` output for each value.
Why: the G0 answer's item 2; the blocks become the source of which slots exist per value (gs present only
for the gripper) — the first place Demo A's declaration drives Cake's membership.
How checked: `python3 demo-b/build-plans.py --check`: per slot, the argv matches what the launch file
would exec (verified by running each launch file with `--show-args`/dry substitution inside the container
once); predicted 7/5 controller names match PAL's checked-in files.
May touch: `demo-b/**` only.

### N.2 — Resident holding real ROS children (the placement probe, as tests)

What changes: N.0's stub child replaced by first `ros2 --help`-shaped children, then the actual `rsp`
slot: `tiago-plan build --slots gazebo-rsp` in the demo container, resident starts, `rsp` slot forks the
launch file, `admin-probe GetHealth`/`ListSlots` show it ACTIVE; `RequestCleanShutdown` → the launch tree
is gone (pgrep = pre-start set) — the answer to the placement and teardown questions at once.
Why: the child cannot outlive the resident by PDEATHSIG; the sim container is where this must be true.
How checked: `demo-b/probe-placement.sh` (host, pattern of `pal-findings/probe-model-respawn.sh`) records
child PIDs, an owned-thread count, RSS with six slots, and the orphan count = 0 at
`pal-findings/runs/placement-N/`.
May touch: `demo-b/probe-placement.sh`, `pal-findings/runs/placement-*`; the crate gains no code.

### N.3 — Stop timing and the orphan question, measured

What changes: same probe, one variable: how a `ros2 launch`-shaped child (rsp, mg, pm2) releases its
children under SIGTERM vs SIGINT (`stop_signal` is per-slot config — one rebuild per signal) and what
terminate deadline they actually need; `ps --forest` before/after; the launch-file's own restart behaviour
re-tested (the rehearsal: the original launch did NOT resurrect pkill'd children — confirm per-node
launches behave the same way).
Why: criterion 1 fails silently if a stop leaves a `move_group` behind; the deadline default (20 s) must
be earned, not chosen.
How checked: per signal × per slot, `runs/teardown-N/meta.txt`: orphan count, seconds until exit,
whether the parent relaunched children.
May touch: `probe-teardown.sh`, `runs/teardown-*`, and the `slots.yaml` deadline fields it feeds.

### N.4 — The Cake-run swap, criteria 1 and 2

What changes: `demo-b/run-swap.sh`: from→to over the real socket (`PreviewUpdate` then
`ApplyPlan`, `CancelPreparedTransaction` for an abort path), the model-swap helper as `demo-b/model_swap.py`
(waiting for `/delete_entity`, calling it, spawning from `/robot_description` — the rehearsal's stage 3,
as a child), health via `demo-b/check_health.py` (the rehearsal's own predicates: expected controller
count, TF link, `compute_ik`, `plan_kinematic_path` — one exit code) polled alongside GetHealth. Timing on
the log clock via `swap-timing.py`'s conventions, stamps in `logs/stamps.txt`.
Why: criteria 1–2 end to end under the composition layer the roadmap promised, with the affected set
derived (decision 3), not hand-listed.
How checked: `runs/cake-swap-N/`: before/after PID sets (witnesses `gz`, and — new — anything else the
slot table leaves unchanged per plan pair), controller count 7↔5, `probe-plan-check.py` PASS both
directions, and the admin surface's own readings (flight rows: generations advanced exactly where the
closure said). Min-of-3 per direction in Phase 3, not here.
May touch: `demo-b/**`, `runs/cake-swap-*`.

### N.5 — Spawner step driver with a deadline (the new primitive, host-side)

What changes: `demo-b/spawner_step.py`: run PAL's spawners serially (`/opt/ros/humble/lib/
controller_manager/spawner <name>`), each with a deadline (the `rswap-2` stall bounded, not retried —
a stuck spawner means the check names `spawner_<name> deadline` and the transaction rolls back), exit
non-zero on the first failure, printing one `verdict=` line per controller; wired as the `spawners`
slot's child.
Why: G0 item 3 halved to host-side because PAL's spawners already exit non-zero per controller — the
remaining work is the deadline and the verdict naming, both host-side.
How checked: good run exits 0 with 7/5 verdicts; a deliberately-wrong controller name in a scratch config
exits non-zero naming it; a hung spawner is killed at the deadline and named (a reproduction of the
`rswap-2` stall, provoked by a second run if the flake coöperates).
May touch: `demo-b/spawner_step.py`, `slots.yaml`.

### N.6 — Verdict into the record (criterion 3 + 5)

What changes: the health verdict and the slot exit facts are exported as **one file** (`demo-b/record.py`):
the admin surface's flight rows for the transaction (via `ReadFlight`), each changed slot's generation
transition, the health probe's predicate results with names, and the swap's clock — PAL-readable, the
roadmap's “The record exports as one file”.
Why: criterion 3 wants “the record names the failed check”; criterion 5 wants the export itself; both are
served by the same artifact.
How checked: fault injection (a slot config naming a controller that cannot load) → ApplyPlan → the
health predicate fails → `RequestRollback` → `GetActivePlan` shows the previous plan digest, the
controllers are back to the before-state, and `record.jsonl` names `predict: spawner_arm_right_controller
ever activated=0`, the failed predicate, and the reverted generation. `python3 demo-b/record.py --latest
runs/cake-swap-N/` renders it.
May touch: `demo-b/record.py`, nothing in `crates/cake-*` (the flight ring already carries the rows;
if a naming gap shows up, it is a finding first, an engine change never).

### N.7 — Descriptors make the closure ROS-side (the G0 item that turns the affected set into a declaration)

What changes: per-slot **source descriptors** (`cake-descriptor/src/source.rs` `[[provides]]`/`[[requires]]`,
compiled through `cmdl.rs`) whose contracts are the ROS-side facts: `rsp` provides `tiago/robot_description`,
`mg` requires it plus `tiago/srdf`, `pm2` requires it, `gs1`/`gs2` provide `tiago/grasp` (gripper Plans
only), `spawners` requires `gz/controller_manager`, `model-swap` requires `gz/world`. The Plans in N.4
already carried NO bindings between ROS slots (each supervisor module declares none —
`supervisor.rs` “No epoch guard”), so this step changes what the closure has available, and the affected
set demonstrably comes from declarations when a slot's contract changes.
Why: the roadmap's “Cake derives the affected set from declarations” is only true if the declarations are
in the descriptors; today the derivation is config-digest change + engine defaults, which is honest but
not the headline. The Demo A blocks (`demo-a/blocks/*.yaml`, field `runtime.modules`) are where the
slot↔contract table comes from.
How checked: a fixture in `demo-b/cake/tests/descriptors.rs`: two plans identical except one requires a
provision no slot provides (the `gs1` grasp service on a no-EE plan) → the compile refuses; and one plan
adding a `spawners` requirement of `gz/controller_manager` moves the closure to include `gz` — measured on
`plan_actions`’ output, not asserted.
May touch: `demo-b/cake/src/descriptors.rs`, `demo-b/cake/tests/`; `cake-descriptor` untouched (fixture
inputs only).

### N.8 — Prove (Phase 3)

Min-of-3 per direction on the log clock vs `BASELINE-relaunch-2026-10-29.md`'s 3.0/4.5 s; the criterion-3
fault matrix ≥3 (stall → rollback, bad-controller → rollback, abort mid-transaction → no commit);
`demo-b/record.py` exports; criteria 1–5 green on a fresh container; one page `demo-b/FINDINGS.md` and the
`lab-notes/` note. The screen recording is a follow-up once the session date is fixed.

---

## Open questions (carried, not solved by this plan)

1. **DECIDED: fork the payload.** `demo-b/cake/payload/` is a two-line fork of the module (handle minted
   from `ctx.slot_handle`), documented line for line, with the upstream ask written down. A three-slot Plan
   now activates.
2. **DECISION OPEN (blocks N.4): a transaction cannot introduce configuration it did not start with.**
   Upstream states the bound openly and `AdmitCapsule` is unimplemented. Options in
   `demo-b/FINDING-configuration-not-held.md`: (a) ask for the engine change (staging the candidate's config
   from the store before composing — 1–3 engine days by whoever owns the engine); (b) fork the engine (no);
   (c) reshape so the change is a capsule change (checked — also refused; `shinro-demo-microduck` works
   only because its variants are separate capsules staged at start with one constant config, and PAL's
   varying datum is the child command, which is configuration by design); (d) demo only what commits today
   and show the swap as a dated next step. Recommendation: (a). The payload says it
   cannot (finding above). (a) one line in their capsule — mint the handle from `ctx.slot_handle`, which the
   create context already carries and which is unique per slot — needs galimba's ratification; (b) a patched
   copy of the payload in this repo, labelled as ours; (c) route A (engine process slot, ~five weeks);
   (d) one slot running the whole ROS tree, which is not a demo of what was promised. Recommendation: (a).
3. **shinro-cake is read-only by construction.** `demo-b/cake/.cargo/config.toml` vendors from their
   committed `vendor/` directory by absolute path; `lekiwi-supervisor`'s `build.rs` writes nested build
   artifacts only under OUR `OUT_DIR`; nothing in this plan edits, commits or pushes their repo. If a
   future step needs a change in their sources, that is a new decision — it is not this plan.
4. **The copied resident binary vs our freshly built capsule.** `plan-resident` copied from their tree
   (built 11 Nov, toolchain 1.97.1) must admit a capsule our build assembles today: same capsule source,
   same pinned toolchain, and the T068 property (admission works with the build tree deleted) says a
   copied binary is legitimate — but N.0's manifest records both sha256s, so any refusal is attributable
   to one of the two rather than to the architecture.
5. **The resident inside the PAL container needs glibc ≥ its target profile floor.** The image is Ubuntu
   22.04 (glibc 2.35); the ratified profile's floor is named in `pack::profile()` — confirm the two agree
   at N.2 before reading anything else into failures (a mismatch is a deployment-profile question, not a
   Cake bug). The `plan-resident` driver sidesteps profile matching the way `demo/run-local.sh` does on
   this x86_64 host.
6. **One-shot slot semantics:** a child that exits cleanly currently reads HEALTHY, never "done" — the
   composition layer must poll state, and give-up-on-first-exit (`restart_bound` 0) must be verified in
   the N.0/N.4 tests. If a terminal-exit module reports FAULTED on a second spawn attempt, the
   `restart_bound` 0 choice is wrong and the fallback is a `model-swap` slot that holds a sentinel process
   instead of a one-shot child.
7. **`play_motion2` motion lists** were never exercised in the rehearsal; excluded from the health
   predicate unless the demo session needs them (then they are one more probe-plan-check row).
8. **Criterion 4's caveat still stands:** the Cake-swap number must name this script — sleeps, CLI calls,
   deadlines — and not be read as Cake's own cost; the honest pairing is per-stage, side by side with
   `TIMING-swap-vs-relaunch.md`. Date pressure: the roadmap's G2 = Fri 20 Nov, session week of 23 Nov;
   the G0 estimate for the whole of part 1 is 7–13 engineer-days, and N.0–N.4 alone are not the demo —
   N.5 and N.6 are the checks criteria 2 and 3 need.

## Verify what a stranger runs

- Demo A still green: `python3 demo-a/tools/verify_blocks.py && python3 demo-a/tools/check_coverage.py && python3 demo-a/tools/parity.py && python3 demo-a/tools/admit.py`
- Baseline: `python3 pal-findings/timing-report.py pal-findings/runs/baseline-*/ pal-findings/runs/baseline-noee-*/`
- Rehearsal: `pal-findings/test-swap.sh` (host; container from the pin in `pal-findings/runs/README.txt`)
- Part 1 N.0 on: `cargo test` in `exchange/demo-b/cake` (the vendored path deps resolve without
  shinro-cake involvement), plus the fixture-swap script over the copied resident exiting 0.
