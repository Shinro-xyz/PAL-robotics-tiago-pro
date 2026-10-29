# 2026-10-29 — Module Manager coverage, Cake side by side, Demo A kickoff

Owner: Adil · Repo state at start: `exchange/` untracked · at end: local git repo, `main`, no remote.

## Did

- **Swept PAL's documentation** for everything the module system touches: 112 pages under
  `docs.pal-robotics.com/sdk-dev/` — all 17 `/module_manager_node/*` service pages, all 65 `modules/*`
  pages, all 25 `management/*` pages, the end-effector swap pages, the controller-swap page,
  `/change_controllers`, `/set_configuration`. Sweep script kept in the session only; method recorded in
  `../pal-findings/MODULE-MANAGER-coverage.md` §0.
- **Keyword sweep** of 111 of those pages for `transaction`, `rollback`, `audit`, `atomic`, `health`,
  `auto-restart`, `supervis`, `retry` → 0 hits on all of them (only `verif*` hit, in networking pages).
- **Inspected the public image** (`palrobotics/public-simulation-humble-public`) for the manager: no `pal`
  CLI, no `/opt/pal`, no `pal_module_manager` / `pal_module_srvs` debs, no module YAML, no systemd unit.
- **Read PAL's published module definitions**: 11 YAMLs across `tiago_pro_robot`, `pal_sea_arm`,
  `pal_sea_arm_moveit_config`; 9 consume `@end_effector@`, 14 substitution sites in total.
- **Wrote** `../pal-findings/MODULE-MANAGER-coverage.md` (capability inventory, coverage matrix against
  Demo B's criteria, the end-effector fan-out, the delta we add, open questions).
- **Added `§3b`**: Cake properties vs Module Manager, seven rows, both columns sourced — Cake from
  `shinro-cake` (Spec v1.1, `crates/{cake-capsule,cake-loader,cake-admission,cake-runtime}`,
  `docs/{signature-policy,event-code-registry,gate1-encoding-decisions}.md`), Module Manager from the
  pages listed above.
- **Put this folder under git** (local only): `git init -b main`, `.gitignore` (untracked
  `pal-findings/repos/` + bytecode), root `README.md`, `AGENTS.md`, `lab-notes/`, initial commit `7cc24e0`.
- **Repaired** `pal-findings/repos/pal_sea_arm_simulation`: the clone had `HEAD -> refs/heads/.invalid`
  and zero objects. Re-fetched `humble-devel` (`90bbccc`, 1.1.2) to match its three sibling clones, which
  are full clones on `humble-devel`.
- **Cloned the three missing repositories** for the Demo A count (`tiago_pro_moveit_config`,
  `tiago_pro_simulation` — which carries the `tiago_pro_gazebo`/`tiago_pro_mujoco` packages) and
  unshallowed `pal_sea_arm_simulation`, so the count sees full history for all six.
- **Counted the Allegro change set** (roadmap action #8a) with `demo-a/tools/count_allegro_changeset.py`;
  output in `demo-a/evidence/allegro-changeset.txt`. Wrote `demo-a/README.md`: the count, the class split,
  the block draft, the file→field mapping and five gaps.
- **Investigated the PAL Pro Gripper's own packages**, which the public image ships as Humble debs
  (`pal_pro_gripper_{description,controller_configuration,wrapper}` 1.11.4) while the Allegro's three
  equivalents are absent everywhere. Copied their content to `pal-findings/share/pal_pro_gripper_*/`.
- **Measured all four launch values the same way** (`demo-a/tools/compare_end_effectors.py` →
  `demo-a/evidence/ee-comparison.txt`) and wrote both blocks (`demo-a/blocks/{allegro-hand,
  pal-pro-gripper}.yaml`).
- **Made the coverage mechanical** (`demo-a/tools/check_coverage.py` → `demo-a/evidence/coverage.txt`):
  every declaration file must map to a block field that exists. First run: 10 covered / 18 gaps for the
  gripper, 9 / 10 for the hand — the checker found six kinds of fact the blocks were missing
  (`capabilities.grasp_service`, `capabilities.motions`, `params.joy_teleop`, `srdf.root`,
  `generation.enumerations`, `admission.requires`). After folding them in: **28 / 0** and **19 / 0**.
- **Ran a fifth value through the loop** (`hey5` — a five-finger hand whose debs *do* ship in the image and
  which **no** file in the six public repos names). Result: PAL rejects it at launch-argument declaration,
  before any process starts — **0 orphans** — while the two menu-admitted values that fail leave 2 and 8.
  The host's admission is fail-fast but asks "is this string in my list?", not "can anything satisfy it".
  Our own `admit.py` said ACCEPT for `hey5` until it was made to read the host's `choices:` list from a
  product manifest (`demo-a/products/tiago_pro.yaml`); it now refuses with the right reason, 5/5 grounded.
- **Worked the refusal case end to end** (`custom`): 12 assertions now prove *why* it must be refused
  (both xacro branches commented out, `custom_ee_description` in no repo, no srdf, no motions, no params),
  and `tools/admit.py` evaluates a block against a target registry — grounded on the image's 46 PAL debs
  (`evidence/image-packages.txt`). `custom` refuses on the public sim for two concrete reasons; the four
  grounded verdicts agree with the blocks (4/4). Two of my own assertions were wrong and were fixed by the
  check: quoting (`'custom'` vs `"custom"`), and — a finding — the two generators spell the empty value
  differently (`no-ee` vs `no-end-effector`), so they cannot see each other even in vocabulary.
- **Did the first round-trip** (`tools/roundtrip_controllers.py`, rung R4's first slice): drove PAL's
  `controllers.yaml.em` and diffed the 25 checked-in outputs. Fidelity: **24/25 byte-identical**. Driving it
  from the blocks (and fixing the always-true condition to read `capabilities.dof`): **22 files differ, 0
  added lines, 54 removed** — i.e. exactly the gripper controllers disappearing where no gripper exists.
  Two findings fell out: 39 of 64 combinations collapse onto 25 filenames (a `no-arm` side drops the EE, so
  last-write-wins), and exactly one checked-in file carries teleop-arm controllers without the
  `_teleop-arms` suffix its own generator appends.
- **Extended the round-trip to all four families** (`roundtrip_generators.py`): controllers 25 files
  (fidelity 24/25; declaration 22 differ, 0 added, 54 removed), planner 50 files (**50/50 identical in both
  modes** — the template stops naming a value and produces identical output via
  `capabilities.exclude_from_planning`), SRDF **names only** (122 collision files need
  `pal_moveit_config_generator`, which is not in the public image — measured), joy_teleop authored (2 files,
  one value). The SRDF check also taught the right semantics: a block declaring `srdf: null` is *supposed*
  to have no files, so absence is a pass.
- **Wrote the deliverable page** `demo-a/EXHIBIT.md` (two blocks side by side, the file→field mapping, the
  counts, the budget, six gaps, the G1 decision), and corrected the provenance line it contradicted.

## Found

**Module Manager covers the mechanics of a swap, not its semantics** (documented):

- Covers: `run`/`launch`/`exec` modules, 7 process states (incl. `CRASHED`), `after`/`waits`/`dependencies`
  (diagnostics OK|WARN), `finishes`, `termination_timeout` (5 s SIGTERM→SIGKILL), start/stop/restart of a
  **named list**, virtual groups (hand-written), `@robot_info@` substitution at runtime, per-module logs,
  WebUI state counts, boot enable/disable.
- Absent: derivation of an affected set, pre-flight refusal, a post-start health predicate, rollback
  (`CRASHED` is terminal; no auto-restart documented), any cross-module record, atomicity over a set.
- 17 services; **no `restart_modules`** — `pal module restart` is a CLI stop+start.
- The public sim image has **no Module Manager at all**, and `gzserver` is never a module.

**The end-effector fan-out is already half-centralized**: 14 `@end_effector@` substitution sites in 9
module YAMLs (the module layer), over 394 `end_effector` references in 47 files (the packages behind them),
plus 50 checked-in `motion_planner_*.yaml` expanded from one `.em` template (generator loops
4 EE × 4 EE × 2 arm × 2 arm × 2 teleop = 128).

**Cake's four properties have no counterpart, not a weaker one**: admission (Spec §12.4, nine rules,
`plan-target-profile-mismatch` and friends), content identity + signature (`CAP_SIGNATURE` 0x1004, over
`artifact_sha256`, CAKE-ART-002), sealed memfd load (Spec §10.4, FR-017), transaction + rollback
(CAKE-UPD-008 / §13.4: rollback is "a new ordinary transaction selecting a previously admitted
Plan/capsule/configuration set").

**The two end effectors cost about the same, and the cheaper one is the broken one.** Declaration files:
`pal-pro-gripper` 31 / 81 lines, `allegro-hand` 19 / 62, `no-end-effector` 19 / 66, `custom` 14 / 26.
Generated content files: 59–61 for the two real end effectors. The Allegro is *cheaper* only because it is
missing from the places that would have to admit it — `pal_sea_arm_simulation` declares it nowhere, the
gripper has Gazebo **and** MuJoCo branches while the hand has neither. The missing edits are the bug.

**The gripper's package is sim-aware; the hand's is hardware-only.** `pal_pro_gripper_description` selects
`robot_control/RobotControl` / `gazebo_ros2_control/GazeboSystem` / `mujoco_ros2_control/MujocoSystem` by
`use_sim_time` + `sim_type`, and carries 6 meshes, an rviz show config, and a grasper wrapper service. The
Allegro's `allegro_hand_system/AllegroHandSystem` is CAN-only, its 21 meshes are not public, and PAL ships
2 adapter STLs. That asymmetry — not complexity — is why one is demoable in the public image and one is not.

## Changed

- Roadmap risk row *"Module Manager already restarts exactly the affected modules"* → confirmed **half**-true;
  mitigation moves from "lead with health checks" to "lead with derivation, verified commit, record".
- Criterion 1 (PID stability) is demoted: trivial for any per-module supervisor. It needs replacing by a
  derivation criterion (the computed set covers every module the swapped value reaches).
- Criterion 4's baseline is the **documented** procedure (edit `robot_info` → restart manager → reboot), not
  a module restart.
- Demo A's exhibit sharpens: the honest numbers are 14 substitution sites in the module layer over 394
  references behind them — not "10 packages".

## Next

1. **Demo A** — the exhibit page is written (`demo-a/EXHIBIT.md`); next is the third block that must be
   refused: `custom` (14 declaration files, nothing behind them).
2. **Demo A** — finish the mapping rows read from grep context (motions, `default_controllers.launch.py`,
   the two `test_xacro.py`), and decide the output form (one table per block, or one with a block column).
3. **Demo A** — two corrections to carry forward: `ALLEGRO-provenance.md` says `pal_sea_arm` has zero
   allegro commits (measured: 3, plus `141bb8c` for the adapter meshes); the repo with zero is
   `pal_sea_arm_simulation`.
4. Open questions still needing PAL or the real robot: does `configure_module_manager` re-resolve
   `@robot_info@` for loaded modules; does stopping a `launch` module kill its whole process tree; is there
   an end-effector module set in `/opt/pal/$PAL_DISTRO` we cannot see.
