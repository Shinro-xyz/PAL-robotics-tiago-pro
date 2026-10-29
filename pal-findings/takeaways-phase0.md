# Phase 0 takeaways — the argument sheet

**Date:** Mon 26 Oct 2026 · **Owner:** Adil · **Status:** argument sheet for G0/G1
**Evidence:** `FINDINGS-phase0.md` (measurements), `ALLEGRO-provenance.md` (package provenance), `runs/*/` (raw probes)

This is not a findings document. It is the short list of claims we are prepared to defend, each with
the rebuttal it invites and the answer to that rebuttal. Everything here is backed by a measurement
in the companion files.

---

## The three arguments, tightened

### 1. The Allegro cannot be simulated — and that is a missing simulation story, not missing files

**Claim.** `allegro-hand` is an **offered, enforced menu value** in PAL's own launch interface, whose
artifact set is **deliberately excluded on Humble**, and for which **no Gazebo controller exists even
in principle**.

**Why it is not just "the files aren't there."**
- `tiago_pro_configuration.yaml` lists it as a valid `end_effector_{left,right}` choice, and
  `DeclareLaunchArgument(choices=…)` enforces that list.
- The three packages it needs are `exec_depend` **only for `$PAL_DISTRO >= alum`** — a deliberate
  exclusion from Humble, not an oversight.
- `ros2_control.urdf.xacro` resolves the hand to **`allegro_hand_system/AllegroHandSystem`** — a
  CAN real-hardware plugin. `default_controllers.launch.py` only uses the Allegro controller
  when `use_sim_time == 'False'`. So there is no simulation path at all, irrespective of packages.
- `tiago_pro_gazebo.launch.py:104` puts the description on `GAZEBO_MODEL_PATH` **only when
  `is_public_sim != 'True'`**.

**Rebutted by:** *"We ship the SRDF, the coupler meshes, 18 motion-planner configs, and it works on the
real robot with our alum distro."*

**Answer:** All true, and it is the point — MoveIt and the adapters `allegro_coupler_link.STL` (159 684 B)
/ `allegro_tc_out_link.STL` (252 184 B) ship, the description/controller/hardware plugin do not. Half
the stack supports an end effector the other half cannot admit, and the launch menu does not know that.

**Consequence we act on:** Demo B's fallback pair is the demo — `pal-pro-gripper` ↔ `no-end-effector`.
Both verified to reach steady state in the public image.

---

### 2. The transaction boundary is small and computable

**Claim.** The affected set is **derivable and countable** — which is what makes an honest, timed demo
possible. Size is the *enabler*; the argument is that the boundary can be computed rather than guessed.

**Measured boundary.** 2 gripper controllers (`gripper_left_controller`, `gripper_right_controller`),
`robot_state_publisher` (description), `move_group` + `play_motion2` (SRDF, `disable_collisions`), and
**24 URDF links / joints** (80/79 → 56/55) — i.e. exactly the TF frames that appear and disappear.

**Rebutted by:** *"That is a restart, and Module Manager already restarts exactly the affected
modules."* The roadmap names this as the biggest risk. Do not defend size — defend semantics.

**Answer:** Restarting a set is not a transaction over it. The set has to be *computed from
declarations* (it is currently implicit, smeared across ten packages that each re-decide from
`end_effector_*`), the target has to be *checked before anything starts*, and the swap has to be one
unit that can be rolled back and recorded. A restart has none of those properties.

**Not yet claimed (do not overreach):**
- **Gazebo model swap in place is unverified.** `robot_spawn.launch.py` is
  `spawn_entity.py -topic robot_description -entity tiago-pro` with no delete step, so re-spawning over
  a live entity will likely fail. Roadmap Phase 1 test / risk row.
- **Criterion 2 is not demonstrated.** Controllers and TF verified; MoveIt *planning* with the new end
  effector is not.

---

### 3. PAL's launch composition admits before it validates, and abandons what it admitted

**Claim.** Not "ROS leaves wreckage" — a generic claim PAL can wave off. Precisely: **PAL's launch
topology admits components before checking them, and leaves the admitted parts running when the check
fails.**

**Mechanism.** `include_scoped_launch_py_description` returns an `IncludeLaunchDescription`, which is
expanded during **execution**, not when the launch description is built. Gazebo and the spawners are
therefore already running when the controller-package (or SRDF) resolution raises. `ros2 launch` then
exits rc 1 and **abandons its children**.

**Measured debris** (sampled with `ps` inside the container, launch already dead):

| Value | Orphans left behind (ppid 1) |
| --- | --- |
| `allegro-hand` | `gzserver` ×1, `move_group` ×1, `spawn_entity` (`python3` ×2), 4 × `sh` spawner wrappers |
| `custom` | `gzserver` ×1 |

`gzserver` still alive when the probe sampled (≈40 s after launch); `move_group` dies by itself around
t≈35 s. Someone has to hunt the
leftovers down by hand. And this is not an injected fault — `allegro-hand` is a **supported value in
PAL's own menu**.

**Rebutted by:** *"That is your launch file, not ROS."*

**Answer:** Correct — which is why the claim is scoped to PAL's composition. The launch log does not
even show it (truncated at the abort: 18 lines, no `process started` line for `gzserver`), so the
evidence is `ps`, not the log.

---

## The argument the three are missing: derivation

The admission decisions are **hand-maintained and have drifted**. `tiago_pro_configuration.yaml` offers
four end effectors; **two do not resolve** (`allegro-hand`: no controller config; `custom`: no SRDF and
no controller config). Nothing derives the menu from what actually exists for the target distro.

Two places enumerate the legal values and **cannot see each other**: the YAML `choices` list and
`tiago_pro_bringup/scripts/regen_em_file.py`'s `end_effectors = [...]`. Add the four `package.xml`
conditions and you have three mutually blind declarations of one fact — which is how `allegro-hand`
ends up offered by the menu, enumerated by the generator, and switched off in the dependencies, with
nothing reconciling them.

Measured answer to the roadmap's *"Phase 1 checks whether this drives the fan-out"*: the
configuration-by-combination suffix helper **amplifies** the fan-out (combinatorial filenames → the 18
motion-planner YAMLs, which are generated, not hand-written), but the driver is the re-decided value
in ~10 packages. Say it that way or the 18 generated files get counted as 18 hand edits.

This matters because without it, #3 reduces to *"your process supervisor has no rollback"*, which
invites *"we'll add rollback."* With it, the ask is:

> **Derive the set from one declaration, check it against the target before anything runs, then swap it
> as a unit and record it.** Rollback is one property of that, not the whole pitch.

Cake already has this shape rather than us inventing it:
- `modules.toml`: *"the Plan's bindings and lifecycle edges are derived from the descriptors'
  `[[provides]]`/`[[requires]]` contract names, not written by hand."*
- A Plan is **refused before it runs** on a target mismatch — `plan plan-target-profile-mismatch`
  (Spec 12.4 rule 1). Same rule applied to an end-effector artifact set rejects `allegro-hand` on
  Humble, by name, before Gazebo starts.

Note `.cmdl` (`format = "cake.module/1"`) is **"interface only"** — typed contracts, config schema,
`change_policy`, execution mode. It carries no meshes, no ROS params (`encoding = "opaque"`), no
hardware plugin. So the Demo A block is an *artifact-set* declaration, not a stretched module
descriptor.

---

## One-liner

> PAL admits an end effector ad hoc, once per package, at execution time, with no boundary and no
> record. We derive the set from a declaration, check it against the target **before** anything starts,
> swap it as one unit that can be rolled back, and write down what happened.

## What keeps this honest

- **Claims 1 and 4 are Demo A** (declaration + derivation + admission). Claim 3 is **Demo B** and the
  only one that needs Cake's runtime. Do not let a Demo A sentence lead the pitch for B.
- **Health must be read from state, not logs.** A healthy run emits 40 `Error: … not known to the URDF`
  lines that are not `[ERROR]`-tagged; a clean shutdown emits `exit code -2` deaths. Neither
  `grep ERROR` nor "no 'error' substring" is a signal.
- **Two claims were retracted during Phase 0** rather than quietly kept: "no `gzserver` ever spawned"
  (wrong — the log truncates) and "`move_group` segfaults on clean shutdown" (unreproducible). If asked
  how the numbers were obtained, that is the answer.
- **Scope of the image sweep:** 4 of 25 `palrobotics` Docker Hub repos. The `deploy-alum-*` images are
  base shells with zero PAL packages (`/opt/pal` absent), so they are neither a counterexample nor
  evidence of shipping. One line to Thomas is the remaining move, not more pulling.

## Environment the numbers come from

`palrobotics/public-simulation-humble-public`, `sha256:aa5929b4…91d1715`, built 2026-07-13 ·
`tiago_pro_gazebo` 1.14.1 · `tiago_pro_description` 2.0.0 · `tiago_pro_moveit_config` 1.4.1 ·
`pal_sea_arm_moveit_config` 1.0.5 · headless x86-64 (`gzclient:=False`), ROS 2 Humble · 412 ROS
packages, 46 of them PAL (30 `ros-humble-tiago*`, 16 `ros-humble-pal*`), 0 Allegro debs.

Reproduce with `./test-ee.sh <ee_value> <tag> [uptime_seconds]` — runs from the host, re-execs into a
throwaway container, records `verdict`, `controllers_active`, `errors_pre_shutdown`, `orphans_at_sample`.
