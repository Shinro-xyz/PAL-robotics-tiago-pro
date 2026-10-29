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

1. **Demo A** — the second block (`pal-pro-gripper`), then diff the two blocks: the diff is the exhibit.
2. **Demo A** — finish the mapping rows read from grep context (motions, `default_controllers.launch.py`,
   the two `test_xacro.py`), and decide the output form (one table per block, or one with a block column).
3. **Demo A** — two corrections to carry forward: `ALLEGRO-provenance.md` says `pal_sea_arm` has zero
   allegro commits (measured: 3, plus `141bb8c` for the adapter meshes); the repo with zero is
   `pal_sea_arm_simulation`.
4. Open questions still needing PAL or the real robot: does `configure_module_manager` re-resolve
   `@robot_info@` for loaded modules; does stopping a `launch` module kill its whole process tree; is there
   an end-effector module set in `/opt/pal/$PAL_DISTRO` we cannot see.
