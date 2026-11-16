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

**2026-11-17 — N.1: the real slot table, and the closure predicts it.** `tiago-plan build --set
pal-gripper|pal-noee` now emits the demo's eight-slot Plan from the per-node invocations the rehearsal
measured (`pal-findings/test-swap.sh:131-186`), not the aggregate launch:

| slot | child | A → B |
| --- | --- | --- |
| `gz` | `ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py` | **unchanged** (the witness, by construction) |
| `rsp` | `robot_state_publisher.launch.py end_effector_{right,left}:=<V>` | changed |
| `mg` | `move_group.launch.py …<V>` | changed |
| `pm2` | `tiago_pro_play_motion2.launch.py …<V>` | changed |
| `gs1`, `gs2` | `gripper_grasper_srv`, or an inert child on the no-EE Plan | changed |
| `model-swap` | one-shot `model_swap.py`, `TARGET_EE=<V>` in its environment | changed |
| `spawners` | one-shot `spawner_step.py`, `TARGET_EE=<V>` | changed |

`tiago-plan diff --a pal-gripper --b pal-noee` answers `unchanged gz` / `changed gs1 gs2 mg model-swap pm2
rsp spawners` — the affected set the roadmap promises, derived from configuration identity, with the
gazebo slot untouched so criterion 1 holds by construction. `default_controllers.launch.py` is not a slot
and never will be (it never exits; `TIMING-swap-vs-relaunch.md`).

The `pal-*` sets are **not** routed through the deployed stub child: their configuration names the
container's own `ros2` and two helper scripts, so what a Plan says is what the resident will exec.

**Open, before a container run:** the ordering inside one transaction. All changed slots are recreated
together (`rsp` and `model-swap` come up in the same window), while the swap needs rsp(new) → model swap →
spawners → mg/pm2. Either the helpers carry the readiness predicates and deadlines themselves (N.5), or
the ordering is expressed in the Plan. That is the next design decision, and it is also where `rswap-2`'s
stall belongs.

**2026-11-17 — the multi-instance payload is implemented; the swap completes.** `payload/src/supervisor.rs`
now carries a per-instance table (`MAX_INSTANCES = 2`): per-slot atomics became arrays, the config copy,
argv/envp and safe-stop vectors became per instance, the owned thread carries its index in its argument,
and every entry point resolves its slot from the handle it was given. `create` takes a free slot instead
of refusing a second instance.

Measured (`/tmp` harness, evidence in this entry's numbers):

| check | result |
| --- | --- |
| `shared-capsule` — two slots on **one** capsule | `plan active … resources=4 slots=4`; two live instances of one mapping |
| `variants-a → variants-b`, **upstream resident, no engine change** | `COMPLETED`; `ee`/`ee-spare` → gen 2, `keeper`/`witness` untouched |
| reverse direction, and both directions on the fork resident | `COMPLETED`, same shape |
| config-change fixture on the fork resident | **`all properties held`**, exit 0 |
| the same fixture on the upstream resident | exit 3 (no staging — unchanged) |
| `cargo test --offline` | 9/9 |

Two defects the acceptance test found and fixed: the handle minted from `ctx.slot_handle` is per **slot**,
so two generations of one slot collided and the epoch refused the second publication
(`port-refused stage=publish_pointers`); and the first repair shifted the engine's handle *tag* into
overflow. The mint now strips the tag and widens the slot's ordinal by a per-mapping counter.

This changes the route table in `FINDING-two-bounds-to-a-configuration-swap.md`: route 2 is no longer "the
largest correct fix", it is the implemented one, and route 4 (stop-then-start) is no longer needed for the
demo. The config-staging patch is still required for a *configuration* change; the capsule swap needs
neither staging nor an engine change.

**2026-11-16 (late) — route 3 explored and RULED OUT by measurement; the demo's real blocker is the
child, not the parameter.** Added a capsule-variant axis to the builder (`SlotSpec::capsule_variant`, so
a slot can select a capsule shared by a variant instead of one derived from its own name; two slots
selecting one variant is refused at build time) and two fixture sets, `variants-a`/`variants-b`: four
slots, the end-effector capsule admitted at start **both ways**, the inactive variant held by a spare
slot, and **every configuration byte-identical across the two Plans** — measured: all four
`config_digest` values identical, only `ee` and `ee-spare` capsule digests exchanged. Applying B to the
**unpatched** copied resident answers `transaction_phase ABORTED`, and the instrumented fork resident
names it:

```text
DBG compose at Activating REFUSED: composition-incoming-generation-refused
```

So capsule-per-variant dies at the same bound as configuration staging. The bound is not about *what*
changes but *who changes it*: the incoming generation of a supervisor-backed slot needs a second live
instance of that capsule, the spare already holds the only one, and the payload refuses a second by
design (CAKE-ABI-014). microduck escapes because its swapped modules are leaf compute modules.

**The consequence, stated plainly:** on this build a slot whose child is supervised **cannot be replaced
at all** — neither by a configuration change nor by a capsule change. The transaction machinery is fully
demonstrable (closure, quiesce, drain, commit/abort, rollback); the *content* of a live replacement of a
supervised child is not. The remaining routes are (2) a multi-generation payload (per-instance state;
ours, forked, needs a CAKE-ABI-014 review) and (4) stop-then-start ordering in the engine (spec-ordering
change; contradicts CAKE-UPD-009 as written). Both go to [#47](https://github.com/Shinro-xyz/shinro-cake/issues/47)
as part 3. This corrects the previous entry's claim that the capsule-per-variant route "commits today".

**2026-11-16 (night) — F.1–F.5 executed on branch `demo-b/engine-fork-f47`; the fix is necessary and NOT
sufficient — a second bound found.** Pin `52d692a0`. Fork tree materialises from `FORK.md` + one patch
(two files, 153 diff lines, 103 changed): `LiveGraph::stage_candidate_configurations` in
`composition.rs` + one call site in `admin_ops.rs::apply_candidate` (which also serves `ReplaceSlot`).
`check-fork.sh` proven green on an **empty** patch before the patch existed, then re-proven and
`--materialise` rebuilds the tree in 2.4 s. `cargo test -p cake-runtime` 177/177 green in the fork
(including the new `staging_moves_configuration_content_into_the_map_and_nothing_else`).
`bin/plan-resident-fork` built offline in 51 s, sha256 `b13b7c40…`, recorded beside the copied upstream
binary.

**The measurement that matters.** Same fixture, same store, two residents:

| resident | apply `stub-a` → `stub-b` | where it stops |
| --- | --- | --- |
| upstream (copied) | `ABORTED` | VALIDATED — `composition-configuration-not-held` |
| fork | `ABORTED` | **ACTIVATING** — `composition-incoming-generation-refused` |

On the fork the staging step ran (`staged=1`, one new digest read from the store and re-hashed) and
VALIDATED passed, so **the configuration bound is genuinely opened**. The swap then meets a second,
independent bound in the *module*: the two-generation window needs `create()` twice on one capsule, and
the supervisor payload refuses a second live instance by design (one declared owned thread —
`supervisor.rs` `if SUP.instance != 0 { UNAVAILABLE }`, CAKE-ABI-014 working as intended). microduck never
meets it because its `replace-slot` moves between **different** capsules, which are different mappings.
Full write-up: `demo-b/FINDING-two-bounds-to-a-configuration-swap.md`.

Consequence for the roadmap: `#47` splits into two asks with different owners — part 2 (configuration
staging, ours, tested, necessary-but-insufficient) and part 3 (a module may hold N generations, a
CAKE-ABI-014 design question, not ours). The route that can be demonstrated on this build is the
capsule-per-variant one (`#47` part 2 is not required for it), which is also why the earlier sketch of
"EE as code" stands up: `replace-slot` among already-held capsules is exactly what commits today.

**2026-11-16 (evening) — the fork's second consequence: the slot table freezes.** `executable_action`
(`composition.rs:2295`, verbatim "ADD and REMOVE change the slot set, and this engine replaces a
generation within a slot set the process's Plan fixed at start") refuses both `Add` and `Remove`. The
Part 1 table's "Plan B = 6 slots, the grasper pair genuinely gone, `plan_actions`'s remove action handles
the difference" cannot commit on ANY build of this engine. Corrected shape for the fork demo: **both
Plans carry the same 8 slots**; on the no-EE plan, `gs1`/`gs2` Recreate to idle configs (a no-op waiter
child instead of `gripper_grasper_srv`) — itself a config change, committable by exactly the staging fix.
The "grasper pair is genuinely stopped" outcome is preserved; the mechanism is Recreate-to-idle, not
Remove. N.1's plan builder and N.4's assertions inherit this.

**2026-11-16 (later, after the user's confirmation) — the fork's success criterion strengthened.** The
deliverable is not "the fixture passes"; it is "the fixture passes **and the canonical gate
(`tests/run-all.sh`, FR-001) reaches `verdict PASS` on both trees with identical summaries**" — the
specification/invariant claim is a diff of two deterministic lane reports, not a feeling. F.6 added;
old F.6 renumbered F.7; F.3's scope amended to include the header/docs amendments the doc-truthfulness
lane forces.

**2026-11-16 (later) — decision point opened: build the validation fork ourselves.** Instead of waiting
on `shinro-cake#47`, demo-b may carry a labelled local fork of the engine (`cake-runtime` only) whose
whole deliverable is the tested patch: fixture-swap red on the upstream resident → green on the fork
resident → patch + evidence attached to #47. The surface is verified small (see Part 1.5); the question
"does the PAL demo run on the fork if upstream has not merged" stays a separate, later call.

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

## Part 1.5 — the validation fork: we test the #47 fix ourselves

**Purpose.** Not a substitute engine — a labelled local fork whose output is the *test result*: the
fixture-swap that is red on the upstream resident turns green on the fork resident, and the patch that
carried it goes back to `shinro-cake#47` as tested evidence. The boundary the question matters for:
"does the PAL session run on the fork if upstream has not ratified" stays open (open question 9).

**Standing discipline (this part's own rule):** `engine-fork/` = upstream tree at one pinned commit **+
one patch file, nothing else**. Enforced mechanically by a checker, not by promise: a fresh export of the
pinned commit, the patch applied to the export, byte-diffed against the fork tree. Extra drift ⇒ exit 1.

**Facts checked at plan time (derived, code-read):**

- `LiveGraph` holds `configurations: BTreeMap<[u8;32], Vec<u8>>` keyed by **config digest**
  (`composition.rs:689,801,823`); start-time staging key slot_uuid is re-keyed by
  `entry.configurations_by_digest()` (`plan_entry.rs:717-725`) before `adopt` (`plan_entry.rs:1828-1835`).
- Two lookup sites refuse from that one map: preview `composition.rs:1545`, commit `composition.rs:1624`.
  Stage once before preview and both are served.
- The mutating-op path that would stage from the store is `cake-runtime/src/admin_ops.rs` (`ApplyPlan`,
  `PlanComposition::new` at `admin_ops.rs:650` → `composition.rs:2398`), and it holds `state_root`, so a
  read-only `Store` is openable there; `Store::get` re-hashes, so staged bytes are the bytes the digest names
  (same invariant the start path relies on, `plan_entry.rs:585-590`).
- The patch is **config-only**: a slot's capsule digest is derived from its **name** (`slots.rs:26`,
  `capsule.rs:44`), identical across Plans A/B, so `CapsuleNotAdmitted` never fires for the demo and the
  capsule half of what #47 asks for stays out of this patch (it is a separate upstream ask, and op 108 is
  a separate decision).

**F.1 — Pin and record the base.**
What changes: a `demo-b/cake/engine-fork/FORK.md` naming the upstream commit (`git -C shinro-cake rev-parse
HEAD`), the two finding numbers it answers, and the fork rule.
Why: every later check (`git status` clean upstream, patch applicability) measures against one sha, not
"today's tree".
How checked: `git -C <shinro-cake> cat-file -e <sha>` succeeds; FORK.md names it; `git -C shinro-cake
status --porcelain` prints 0 entries.
May touch: `demo-b/cake/engine-fork/FORK.md` only.

**F.2 — Create the fork tree and the drift checker, before any code change.**
What changes: `demo-b/cake/engine-fork/shinro-cake/` = a fresh `git archive <pinned sha> | tar -x` export;
`engine-fork/check-fork.sh` (fresh export → apply `0001-*.patch` if present → `diff -r` vs the fork tree).`
Why: the checker must pass on an *empty* patch first, so it is proven against the fork it guards before the
patch exists to hide in.
How checked: `bash demo-b/cake/engine-fork/check-fork.sh` exits 0 with an empty patch (byte-identical
copies); `diff -r` of the fork tree vs the export is empty.
May touch: `demo-b/cake/engine-fork/**`.

**F.3 — The patch: stage candidate configurations at the mutating-op path.**
What changes: one patch file `engine-fork/0001-stage-candidate-configs.patch`, limited to
`crates/cake-runtime/src/composition.rs` (new method on LiveGraph, e.g.
`stage_candidate_configurations(plan, &Store)`, plus its own header note: the capsule bound stays, the
configuration bound is replaced by "staged from the store at the mutating-op path, re-hashed on read") and
`crates/cake-runtime/src/admin_ops.rs`
(stage before preview/commit lookups in the `ApplyPlan`/`PreviewUpdate` handlers, keyed by digest, only
digests not already in the map, refusal on `Store::get` mismatch — no silent fallback). Staged configs
persist in the map across transactions after commit (`composition.rs:2068` swaps `plan`). The header
comment that states the old bound (`composition.rs:52-59`) is amended in the same file — the
doc-truthfulness lane (41) would fail a stale claim otherwise; if a file under `docs/` states the bound,
amending that file joins the patch too.
Why: #47's own proposed fix, tested by us: before composing, the resident stages each changed slot's
configuration from the store; nothing else moves.
How checked: `cargo test --offline` in `engine-fork/shinro-cake/` (their whole suite green, plus one new
unit test in the patch: a candidate naming an unstaged config now commits, and a candidate naming a
**never-admitted capsule** still refuses `CapsuleNotAdmitted` — the capsule bound is untouched); then
F.5's red-vs-green run and F.6's canonical gate. Scope guard: patch ≤ 4 files and ≤ ~180 lines; more
than that = stop and reassess, not push through.
May touch: `engine-fork/shinro-cake/crates/cake-runtime/**` (nothing else inside the fork; shinro-cake's
own checkout never).

**F.4 — Build the fork resident; keep both binaries.**
What changes: `bin/plan-resident-fork` (built from the fork with the same 1.97.1 pin and the vendored
deps), recorded in `bin/sha256.txt` beside the upstream-copied binary it sits next to.
Why: the whole comparison needs *both* residents on disk; the copy property (T068) says a built-anywhere
resident is legitimate.
How checked: both binaries run `--version`-equivalent (the probe answers); sha256.txt names both; `git -C
shinro-cake status` still 0 entries.
May touch: `demo-b/cake/bin/**`, `demo-b/cake/generate.sh` (a `--engine root` flavor writing the second
binary name).

**F.5 — Flip the fixture: red on upstream, green on the fork, both asserted.**
What changes: `tests/fixture-swap.sh` parameterized over the resident; assertions per resident: upstream →
`transaction_phase ABORTED` with reason `composition-configuration-not-held` (the boundary, still
documenting itself), fork → `COMPLETED`: changed slots generation 2 with new child PIDs, unchanged slots
generation 1 same PID, clean shutdown (`barrier_violations=0`), no-op apply still commits, and A→B→A
round-trips.
Why: the deliverable of this whole part is the one table: same fixture, same store, two residents two
verdicts.
How checked: the script exits 0 over both residents; its per-resident verdict lines land in
`demo-b/evidence/fork/` and are committed with the patch.
May touch: `demo-b/cake/tests/fixture-swap.sh`, `demo-b/evidence/fork/**`.

**F.6 — The invariant proof: the canonical gate on both trees, same host.**
What changes: nothing in code. A run-record:
`bash tests/run-all.sh` in the **upstream** tree first (the per-host baseline; its pinned-tool check
refuses loudly on a missing tool — record what answered), then the identical command in
`engine-fork/shinro-cake/`, then diff the two summaries (`evidence/gate0/gate/summary.txt` is byte-deterministic).
This is the step the user asked for explicitly: `verdict PASS` on both, with lane names and results
identical (toolchain, format, lint, unit, fixtures, runtime, epoch, resident, admission, admin,
signature, race, journal, loader, doc-truthfulness, …), is the machine-readable statement that **all
Cake specifications and invariants are preserved** by the patch. A lane that flips is a finding: it is
reported in the #47 comment, never papered over.
Why: the fixture (F.5) proves the swap commits; the gate proves the patch preserved everything else.
How checked: both runs' stdout carry `verdict PASS`; `diff` of the two summary files is empty; the tool
pin check (rustc/cargo 1.97.1, zig 0.16.0, cargo-zigbuild 0.23.0, rustfmt) reports present — if
`cargo-zigbuild` is missing on this host the gate refuses by name and F.6 falls back to the unit +
lane subset that does run, recorded as such (`[unverified]` on the missing-lane rows).
May touch: `demo-b/evidence/fork/gate-{upstream,fork}*` records only; zero code.

**F.7 — Ship the result upstream.**
What changes: evidence comment on `shinro-cake#47`: the patch (byte-identical to the repo copy), the
two-resident verdicts, and an explicit note that the capsule half (op 108) is NOT in the patch. `findings`
doc gains a verdict line (result appended, nothing deleted).
Why: the fork existed to make the ask testable; the ask does not land in a PR without an owner's
ratification either way.
How checked: the patch committed to this repo reads back identical to what the comment attached; #47 URL
recorded in the finding.
May touch: `demo-b/FINDING-configuration-not-held.md` (verdict line), `lab-notes/` note.

Cost estimate: **1–2 engineer-days** (F.1–F.3 is most of it; F.4–F.7 are mechanical after a green F.5;
F.6's two gate runs cost wall-clock, not design).

> **Outcome (16 Nov, executed):** F.1–F.5 done on `demo-b/engine-fork-f47`. The patch is correct and the
> fixture proves it opens the configuration bound, but the swap then stops at a second bound inside the
> module (one live instance per capsule), so "viable" is answered **no for a configuration-only fix** —
> see `FINDING-two-bounds-to-a-configuration-swap.md` and the status-log entry above. F.6 (the gate) is
> the remaining item of this part.
No ratification needed to *run* it; ratification is only needed to *merge* it (and later, to run the demo
on it in front of PAL — open question 9).

## Open questions (carried, not solved by this plan)

**Open question 9 — new, decided in Part 1.5's own terms:** if #47 has not merged by the session date,
does the PAL demo run on the fork resident? A labelled `upstream <sha> + 1 patch` resident is defensible on
a slide if it says so; the honest number is that the fork changes the engine's one stated boundary, so the
demo line becomes "we tested the fix and it commits the swap" rather than "upstream committed it". Owner:
Adil, with the patch visible. Decided when the session date is fixed, not now.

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
