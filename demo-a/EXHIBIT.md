# Demo A — an end effector, declared once

Date: 29 Oct 2026 · Owner: Adil · Status: **draft for G1 — checked, not asserted**
Evidence: `evidence/allegro-changeset.txt`, `evidence/ee-comparison.txt`, `evidence/coverage.txt`,
`evidence/verified.txt`, `evidence/parity.txt`. Plan to generalise: `PLAN.md`.
Reproduce: `tools/{count_allegro_changeset,compare_end_effectors,check_coverage,verify_blocks,parity}.py`

**Checks that currently pass:** 5 blocks; **74** declaration files answered, 0 gaps · **61/61**
assertions against the artefacts · **4/4** parity with measurement · **5/5** pre-flight admission.

---

## The claim

PAL's own launch menu offers four end-effector values. Adding one today touches **10 packages and 28
files** in the default case, and the files that make it *work* are spread across description, controllers,
MoveIt, bringup, Gazebo and MuJoCo — no single place knows what an end effector is. We propose one block
per end effector: a declaration that carries every fact those files encode, from which the files follow.

Measured, both directions:

| | `pal-pro-gripper` (default) | `allegro-hand` |
| --- | --- | --- |
| packages to edit | **10** | 7 |
| declaration files | **28** | 19 |
| generated files | 59 | 61 |
| files named for it | 98 | 93 |

Ten is Thomas's own number — *« il faut rajouter ce paramètre dans 10 paquets différents »* — measured
exactly, for the gripper PAL ships by default.

---

## What one block is

Eleven kinds of fact, and nothing else. Every one of them is a thing a PAL package currently decides
separately:

```text
block(<ee>)
  id            the launch value, and the *only* list of legal values
  description   package, urdf, ros2_control xacro, joints/links, adapter links
  hardware      which plugin, which bus, which rate — per target (real / gazebo / mujoco)
  assets        the meshes the block owns, and who owns the rest
  controllers   names, package, and the derivation rule PAL already uses
  capabilities  motions, grasp service, DoF — declared, not implemented
  srdf          the end-effector srdf and the SRDF root that must include it
  params        per-end-effector parameter files (joy_teleop today)
  generation    the *inputs* that expand into the collision matrix and planner configs
  runtime       which supervised processes the value reaches (Demo B's affected set)
  admission     what makes the value illegal on a target, by name
```

`blocks/pal-pro-gripper.yaml` and `blocks/allegro-hand.yaml` are the two declarations, v0.

---

## The two blocks, side by side

| | `pal-pro-gripper` | `allegro-hand` |
| --- | --- | --- |
| kind | parallel gripper | dexterous hand |
| DoF | 1 prismatic + 1 mimic | 16 actuated, 21 joints, 22 links |
| own packages | 3 — **shipped as Humble debs** 1.11.4 | 3 — **not published anywhere public** |
| hardware plugin | `robot_control/RobotControl` | `allegro_hand_system/AllegroHandSystem` |
| simulation | Gazebo **and** MuJoCo, chosen by `sim_type` | none — CAN only |
| assets | 6 meshes + rviz show | 2 PAL adapter STLs; 21 hand meshes not public |
| controllers | `${EE_SIDE_PREFIX}_controller` | `gripper_{left,right}_controller` |
| grasp service | `pal_pro_gripper_wrapper` (`$grasper_srv`) | none |
| per-EE params | `params/joy_teleop/end_effectors/…` ×2 | **none exist** |
| SRDF root includes it | yes, by substitution | yes, by substitution |
| admission | any distro, sim works | `>= alum`, **no sim path**, excluded from xacro tests |

The right column is why Demo B's fallback pair is `pal-pro-gripper` ↔ `no-end-effector`: the Allegro cannot
reach a running simulation on Humble at all, and the block says so in one field instead of five packages
discovering it one at a time.

---

## The mapping: every place PAL needs it today

`tools/check_coverage.py` walks the declaration files and maps each to the block field that carries its
fact. **All 28 + 19 files map; 0 unmapped** (`evidence/coverage.txt`). By kind:

| Block field | `pal-pro-gripper` | `allegro-hand` | What the files are |
| --- | --- | --- | --- |
| `admission.requires` | 6 | 5 | `<exec_depend>` lines, `$PAL_DISTRO >= alum` conditions |
| `description.urdf` | 6 | 3 | robot + `ros2_control` + `end_effector` xacros, incl. the humanoid adapter |
| `id` | 2 | 2 | the `choices:` lists — two YAMLs that cannot see each other |
| `generation.enumerations` | 3 | 1 | `regen_em_file.py` ×2, `pal_register_configs` in CMake |
| `hardware` | 2 | 1 | ros2_control macro + plugin selection |
| `params.joy_teleop` | 2 | 0 | per-EE teleop parameter files |
| `generation.controllers` | 2 | 1 | `controllers.yaml.em` in both MoveIt configs |
| `srdf.root` | 2 | 2 | the SRDF root — includes `end_effectors/${end_effector}` generically |
| `controllers` | 0 | 1 | `default_controllers.launch.py` — its **one** literal |
| `capabilities.motions` | 0 | 2 | per-EE motion lists |
| `capabilities.grasp_service` | 1 | 0 | `gripper_grasper.launch.py` — its **one** literal |
| `admission.tests` | 0 | 2 | the xacro test that *excludes* the unsupported value |
| `admission.simulation` | 1 | 1 | `GAZEBO_MODEL_PATH` append, gated on `is_public_sim` |

Two observations that only appear once the mapping is mechanical:

- **PAL's code names an end effector in exactly two places**, and each is a hard-coded literal:
  `gripper_grasper.launch.py` (`== 'pal-pro-gripper'`) and `default_controllers.launch.py`
  (`if end_effector == 'allegro-hand' and use_sim_time == 'False'` → the `libhand` launch file). Everything
  else either reads the value or re-decides it in data.
- **The Allegro's 19 files are missing exactly the entries that would admit it**: no `joy_teleop` params, no
  description of its own, no test row beyond the exclusion. The cheaper column is the broken one.
- **One claim here was wrong and the check caught it.** An earlier draft said the Allegro is absent from
  the SRDF root. It is not: `tiago_pro.srdf.xacro` includes `end_effectors/${end_effector}.srdf.xacro` — a
  substitution, so every value is included the same way, and an absence test on a literal proved nothing.
  `checks/allegro-hand.yaml` now asserts the substitution, and the false row is gone.

---

## What the block replaces, and what it cannot

| | Today | With the block |
| --- | --- | --- |
| legal values | 3 blind lists (2 YAMLs, 2 scripts) + 4 conditional deps | the block list |
| collision matrix | 61 files generated per EE × FT sensor × side | same files, generated from `generation.collisions` |
| planner configs | 18 named files from one `.em` | same, from `generation.planner` |
| description / plugin / controllers | hand-edited per package | `description`, `hardware`, `controllers` |
| the hand's own packages | referenced by `$(find …)` | declared, and **refused by name** when absent |
| adding a 5th value | 28 edits in 10 packages | **1 file** (+ the vendor's package) |
| dispatch sites in PAL's tree | one branch per value | O(1), written once |

Not claimed: the block does not generate the vendor's package (Wonik ships `allegro_hand_description`), the
collision matrix is computed by MoveIt from real geometry (the block supplies the loop, not the numbers),
and per-end-effector motion lists are authored data, not derivable.

---

## Gaps, listed as the roadmap requires

1. **The menu drifts.** `choices:` offers `custom` and `allegro-hand` on Humble; nothing can resolve them.
   A block list should generate the menu and refuse what `admission` refuses.
2. **Motions are data.** `tiago_pro_motions_<ee>_<side>.yaml` are joint targets. The block names where they
   live; it cannot invent them.
3. **The hand's packages are outside the public repos.** Declared with `requires_distro`, refused when
   absent — which is the correct behaviour, not a workaround.
4. **No content identity.** Two STL adapters and two `.cmdl`-less templates have no digest; a swap cannot be
   attested. (Demo B's admission needs this; PAL's files cannot supply it.)
5. **The collision matrix is genuinely combinatorial** — 61 files, EE × FT sensor × side. Declare it as a
   generation step or the claim overreaches.
6. **`custom` is a menu value with no implementation** — its xacro branches are commented out and
   `custom_ee_description` is in no public repository. It now has a block whose only job is to **refuse**,
   which is the cheapest demonstration of the pre-flight rule; 4 of its 8 declaration files are facts the
   block answers with "nothing".

---

## The fifth value: what a value nobody dispatches does

The menu offers four values. We added a fifth that PAL ships but never names — `hey5`, a five-finger hand
whose description, controller configuration, six meshes and five Gazebo underactuated-finger plugins are
installed in the public image, and which appears in **no** file of the six public repositories.

| | `hey5` | `allegro-hand` | `custom` |
| --- | --- | --- | --- |
| artifacts on the target | **yes** (2 debs) | no | no |
| named by the host's menu | **no** | yes | yes |
| where it fails | launch-argument declaration | after Gazebo started | after Gazebo started |
| **orphans left behind** | **0** | 8 | 2 |

That row is the sharpest thing in this document, because it is a compliment to PAL: **the host does check
admission, and the check is fail-fast.** `DeclareLaunchArgument(choices=[…])` rejects `hey5` before a single
process starts — *"Argument "end_effector_right" provided value "hey5" is not valid"*. What the check asks is
*"is this string in my list?"*, not *"can anything satisfy it?"*, and the two values the list **does** admit
are precisely the two that fail late and leave debris.

It also caught our own model: `admit.py` said ACCEPT for `hey5` (its packages are installed, its Gazebo branch
exists) until it was given the host's own menu to read. It now takes the `choices:` list from a product
manifest, verifies that list against the product's YAML, and refuses with the right reason — 5/5 grounded
verdicts agree.

---

## How we know any of this is true

Three checks, all mechanical, all re-runnable:

| Check | What it proves | Command | Result |
| --- | --- | --- | --- |
| `verify_blocks.py` | the block is not invented: every path, plugin, number, name and **absence** is asserted against the artefact that carries it | `python3 demo-a/tools/verify_blocks.py` | 61/61 |
| `check_coverage.py` | nothing in PAL's tree is left unmapped: every declaration file maps to a block field | `python3 demo-a/tools/check_coverage.py` | 74 files, 0 gaps (5th value: 0 files, as it is named nowhere) |
| `parity.py` | the declaration predicts behaviour: block verdict vs what the image actually did | `python3 demo-a/tools/parity.py` | 4/4 |
| `admit.py` | the verdict is computed from the target and the host's own menu, not from the block's opinion | `python3 demo-a/tools/admit.py` | 5/5 |
| `roundtrip_generators.py` | the block produces PAL's files: fidelity must be byte-identical, declaration may only remove lines | `python3 demo-a/tools/roundtrip_generators.py --family all --mode declaration` | 0 added lines |

And they are falsifiable — the mutation battery each must survive is listed in `PLAN.md`. One survived a
draft: the SRDF-root absence claim above. That is the intended failure mode: a wrong claim fails a check
rather than reaching a review.

---

## The round-trip: the block actually produces files

`tools/roundtrip_generators.py` drives PAL's own templates and diffs the checked-in outputs, family by
family. Two modes, because there are two separate claims: **fidelity** (our driver reproduces PAL's
generator) and **declaration** (the template asks the block instead of comparing a hard-coded value, and the
diff is nothing but the wrong lines disappearing).

| Family | Files | Fidelity | Declaration |
| --- | --- | --- | --- |
| **controllers** — `controllers.yaml.em` | 25 | 24 identical, 1 differ | 22 differ, **0 added**, 54 removed |
| **planner** — `motion_planner.yaml.em` | 50 | **50 identical** | **50 identical** |
| **SRDF** — `config/srdf/disable_collisions/` | 122 | names only, see below | same |
| **joy_teleop** — `params/joy_teleop/end_effectors/` | 2 | authored, not generated | same |

Two substitutions in the templates, and what they do:

```text
controllers  @[if end_effector_left == "pal-pro-gripper" or "allegro-hand"]@   always true
             @[if has_gripper_left]@                                      capabilities.dof

planner      @[if end_effector_left in ["pal-pro-gripper"]]@
             @[if exclude_left]@                          capabilities.exclude_from_planning
```

The controllers diff is exactly the defect:

```text
 controllers_no-ee_no-ee.yaml          (no end effector attached)
      - head_controller
 -    - gripper_left_controller          <- MoveIt was told to manage
 -    - gripper_right_controller         <- controllers that do not exist
    arm_left_controller:
```

The planner result is the cleanest form available: replacing the value check with `exclude_left` changes
**nothing** across all 50 files — the template stops naming an end effector and still produces identical
output, because the fact it needed (the Pro Gripper's mimic finger joint is the only joint excluded from
planning) is in the block.

**The SRDF family cannot be reproduced from the public artefacts, and that is measurable:**
`pal_moveit_config_generator` is not in the public image (`ros2 pkg prefix` → *Package not found*), so the
122 collision files — computed from real geometry — cannot be regenerated here. What the round-trip does
check is the **file set**, and it reads the declaration to know what to expect: `custom` and `hey5` declare
`srdf: null`, and PAL indeed has no collision files for them, so absence is a pass; the other three values
have all 6 side × FT-sensor files present.

Three things the round-trip found that no amount of reading had:

1. **A filename does not determine a file's content here.** 39 of the 64 combinations collapse onto the same
   25 names, because a `no-arm` side drops the end effector from the suffix; the generator writes each file
   as it goes, so the **last** combination wins. Two different robots can share one config file's name.
2. **One checked-in file cannot be produced by its own generator.** `controllers_pal-pro-gripper_pal-pro-gripper.yaml`
   carries `arm_teleop_left_controller` / `arm_teleop_right_controller` blocks, and it is the only file in the
   set that does — while **zero** files carry the `_teleop-arms` suffix the generator appends.
3. **A declared absence is not a failure.** The first version of the SRDF check counted `custom`'s missing
   files as defects; the block declares no SRDF, so the correct result is "0 files, as declared". The check
   now reads the declaration to decide what to expect.

---

## The decision this asks for (G1)

Stop at the mapping — two blocks, the file-by-file table, the counts, the gaps — or **generate** PAL's files
from the blocks and run the simulation from the generated set. The first is what this document is; the
second is a build step whose inputs are already listed above.

Either way, Demo A does not use Cake's runtime: the claim is about declaration and derivation, and it stands
on its own at a PAL review.

---

## Evidence index

| File | Produced by | What it is |
| --- | --- | --- |
| `evidence/allegro-changeset.txt` | `tools/count_allegro_changeset.py` | 24 commits, 166 files, +12 194 / −169, per repo |
| `evidence/ee-comparison.txt` | `tools/compare_end_effectors.py` | the four menu values measured the same way |
| `evidence/coverage.txt` | `tools/check_coverage.py` | every declaration file → block field, 0 gaps |
| `evidence/verified.txt` | `tools/verify_blocks.py` | 37 assertions against the artefacts, incl. absences |
| `evidence/parity.txt` | `tools/parity.py` | block verdict vs measured verdict, 4 values |
| `blocks/*.yaml` | — | five declarations: gripper, hand, none, custom, hey5 |
| `evidence/live-loop.txt` | the container runs | verdict, readiness, controllers, orphans per value |
| `evidence/roundtrip-fidelity.txt` | `tools/roundtrip_generators.py --mode fidelity` | four families regenerated and diffed against what is checked in |
| `evidence/roundtrip-declaration.txt` | `tools/roundtrip_generators.py --mode declaration` | the same, driven by blocks; 0 added lines |
| `products/tiago_pro.yaml` | — | the host's menu, checked against the product's YAML |
| `../pal-findings/share/pal_pro_gripper_*` | `docker cp` from the image | the Pro Gripper packages as shipped |
| `../pal-findings/ALLEGRO-provenance.md` | Phase 0 | where Allegro support exists and where it stops |
