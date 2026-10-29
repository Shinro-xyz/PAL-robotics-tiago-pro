# Demo A — one block per end effector

> **What we show.** The PAL Pro Gripper and the Allegro Hand, each declared once in our module format.
> Beside each block, every place PAL's packages need that information today.
> **Done when.** PAL's Allegro change set is counted from public git history: repositories, packages, files,
> lines. One block per end effector covers every entry, and any gap is listed.
> — *PAL Robotics demo roadmap*, Demo A

Status: **counting done, both blocks drafted, coverage mechanical (0 unmapped files).**
The deliverable page for PAL is **`EXHIBIT.md`**; this file is the working record.
Evidence: `evidence/allegro-changeset.txt`, `evidence/ee-comparison.txt`, `evidence/coverage.txt`.

---

## 0. The flow

Today: the value is re-decided in ten packages, then expanded into 89 generated files.

```text
TODAY - one string, ten packages re-deciding it, 89 generated files downstream

    end_effector_left / end_effector_right         (a string in robot_info)
                       |
      +----------------+------------------+----------------+
      |                |                  |                |
      choices: x2      regen_em_file.py   gripper_grasper  4 x package.xml
      (menu lists)     (its own list)     == 'pal-pro-...' exec_depend conds
      |                |                  |                |
      +--[ 10 packages / 28 files, none of them able to see the others ]--+
                       |
                       v
61 collision SRDFs + 18 planner configs + motions + 2 STLs + 3 vendor pkgs
                       |
                       v
ros2 launch --> 19 processes (9 one-shot): no set, no check, no record
```

With the block: one declaration, two consumers, one transaction.

```text
WITH THE BLOCK - one declaration, two consumers, one transaction

  blocks/allegro-hand.yaml      <- the only place the hand is described
    identity, description, hardware, assets, controllers,
    capabilities, generation, runtime.modules, admission
  |
  +---------+-------------------------------+
  |         |                               |
  |         v Demo A (G1 scope)             v Demo B (item 4)
  |         PAL's files, generated            descriptors: provides/requires
  |           - 61 collision SRDFs            ee.description   ee.srdf
  |           - 18 planner configs            ee.controllers   ee.motions
  |           - menu, deps, guards: O(1)      ee.grasp_service
  |                                         |
  |                                         v
  |                                           Plan bindings + closure (Cake)
  |                                           membership by ChangePolicy
  |                                         |
  |                                         v
  |                                           affected set = these 6 slots
  |                                         |
  |                                         v
  +-- witnesses, never touched:               quiesce -> activate -> checks
      twist_mux, twist_marker,                controllers? TF? MoveIt?
      joystick_relay, add_analyzer          |
                                            v fail -> ABORTED
                                              old Plan back, record names
                                              the failed check
                                              pass -> COMMITTED
                                              one epoch, one record
```

The change budget, as measured.

```text
ADDING A FIFTH END EFFECTOR

  today   28 file edits in 10 packages  +  3 vendor packages to create
  after    1 block file                 +  the same 3 vendor packages
           0 edits in the 10 packages
           O(1) dispatch sites, written once, never per end effector
```

---

## 1. The count

Six public repositories, `humble-devel`, cloned at `../pal-findings/repos/`. Commits = message matches
`/allegro/i` **union** diff touches a path matching `*allegro*`, merges excluded.

| Repository | Feature commits | Files touched | Churn | Tree now (files / occurrences) |
| --- | --- | --- | --- | --- |
| `tiago_pro_robot` | 12 | 69 | +812 / −142 | 13 / 52 |
| `tiago_pro_moveit_config` | 1 | 83 | +10 685 / −2 | 59 / 298 |
| `tiago_pro_simulation` (carries `tiago_pro_gazebo`, `tiago_pro_mujoco`) | 5 | 2 | +33 / −18 | 4 / 8 |
| `pal_sea_arm` | 4 | 7 | +100 / −7 | 6 / 18 |
| `pal_sea_arm_moveit_config` | 2 | 5 | +564 / 0 | 5 / 45 |
| `pal_sea_arm_simulation` | 0 | 0 | 0 | 0 / 0 |
| **total** | **24** | **166** | **+12 194 / −169** | **87 / 421** |

The raw file count is misleading on purpose — that is the finding. Classified by what the file *is*:

| Class | Files | Allegro-bearing lines | Who writes them |
| --- | --- | --- | --- |
| **Generated per combination** — `config/srdf/disable_collisions/*` in both MoveIt configs | 61 (57 + 4) | 336 | `config/srdf/scripts/update.sh` loops end effector × FT sensor × side through `pal_moveit_config_generator` |
| **Generated per combination** — `motion_planner_*.yaml` (of the 50 checked in, 18 carry the name) | 18 named (50 total) | 0 (content is generic) | `regen_em_file.py` expands `motion_planner.yaml.em` over 4 EE × 4 EE × 2 arm × 2 arm × 2 teleop |
| **Hand-maintained declaration** — the real change set | **19** | **62** | a human, per end effector |
| **Binary assets** | 2 | — | `allegro_coupler_link.STL` (159 684 B), `allegro_tc_out_link.STL` (252 184 B) |
| **Release notes** (CHANGELOG) | 6 | 18 | generated by catkin/ament tooling |
| **Not in any public repo** | 3 packages | — | `allegro_hand_description`, `allegro_hand_controller_configuration`, `allegro_hand_system` |

**The 19 hand-maintained files, by repository:**

| Repository | File | Allegro lines |
| --- | --- | --- |
| `tiago_pro_robot` | `tiago_pro_description/config/tiago_pro_configuration.yaml` | 2 |
| | `tiago_pro_description/package.xml` | 1 |
| | `tiago_pro_description/robots/tiago_pro.urdf.xacro` | 4 |
| | `tiago_pro_description/ros2_control/ros2_control.urdf.xacro` | 23 |
| | `tiago_pro_description/test/test_xacro.py` | 4 |
| | `tiago_pro_controller_configuration/package.xml` | 1 |
| | `tiago_pro_controller_configuration/launch/default_controllers.launch.py` | 2 |
| | `tiago_pro_bringup/scripts/regen_em_file.py` | 1 |
| | `tiago_pro_bringup/config/motions/tiago_pro_motions_allegro-hand_{left,right}.yaml` | 2 |
| `pal_sea_arm` | `pal_sea_arm_description/config/pal_sea_arm_configuration.yaml` | 1 |
| | `pal_sea_arm_description/package.xml` | 2 |
| | `pal_sea_arm_description/robots/pal_sea_arm.urdf.xacro` | 1 |
| | `pal_sea_arm_description/urdf/end_effector/end_effector.urdf.xacro` | 10 |
| | `pal_sea_arm_description/test/test_xacro.py` | 1 |
| `tiago_pro_moveit_config` | `config/controllers/controllers.yaml.em` | 4 |
| `tiago_pro_simulation` | `tiago_pro_gazebo/launch/tiago_pro_gazebo.launch.py` | 1 |
| | `tiago_pro_gazebo/package.xml` | 1 |
| | `tiago_pro_mujoco/package.xml` | 1 |

**Correction to `../pal-findings/ALLEGRO-provenance.md`:** it states that `pal_sea_arm`'s history has
"zero commits mentioning allegro". Measured now: **3** (`25f3f67` *Add allegro hand as end effector*,
`f062f4b` *Add condition for allegro_hand dependencies*, `d00f833` *Fix humble tests excluding allegro hand
end-effector*) plus `141bb8c` touching the two adapter STLs. The repository with zero is
`pal_sea_arm_simulation`. One line to fix there.

---

## 2. What one block has to carry

Derived from the 19 files: every one of them encodes one of six *kinds* of fact about the hand. The block is
the union of those kinds, per end effector — the files become outputs.

```text
  block(allegro-hand)
|
+-- identity      the launch value PAL already uses: "allegro-hand"
+-- description   package + urdf + ros2_control xacro + joint set
|                 (21 joints, 22 links per hand)
+-- hardware      plugin allegro_hand_system/AllegroHandSystem, CAN device
|                 param, rw_rate 200, one instance per side (left, right,
|                 teleop_left, teleop_right)
+-- assets        2 STL adapters, owned by pal_sea_arm_description
+-- controller    <ee>_controller_configuration (derived from the value),
|                 2 controllers gripper_{left,right}_controller
+-- srdf          end-effector srdf + the collision-matrix seed it produces
+-- generation    the inputs that expand into 61 collision files + 18
|                 planner configs
+-- admission     what makes this value illegal on a target:
                  $PAL_DISTRO >= alum, no Gazebo controller, excluded
                  from humble xacro tests
```

Both blocks are drafted from these six kinds and live in `blocks/`:

- `blocks/allegro-hand.yaml` — a hand: 21 joints / 22 links, 16 actuated, CAN plugin, no simulation
  branch, 2 PAL adapter meshes, 3 packages that are **not public**.
- `blocks/pal-pro-gripper.yaml` — a parallel gripper: 1 actuated prismatic joint + 1 mimic, three plugin
  branches (`RobotControl`, `GazeboSystem`, `MujocoSystem`), 6 meshes, `tool_changer` variant, a grasper
  wrapper service, 3 packages that **ship as Humble debs** (`pal_pro_gripper_{description,
  controller_configuration,wrapper}` 1.11.4, content copied to `../pal-findings/share/`).

---

## 2b. Both end effectors, measured the same way

Same rule for both (`tools/compare_end_effectors.py` → `evidence/ee-comparison.txt`): a token family per
value, content matches only, split into declarations / generated / release notes.

| Value | Declaration files | Decl. lines | Generated files (content) | Files named for it | …of which generated |
| --- | --- | --- | --- | --- | --- |
| `pal-pro-gripper` | 31 | 81 | 59 | 98 | 79 |
| `allegro-hand` | 19 | 62 | 61 | 93 | 79 |
| `no-end-effector` | 19 | 66 | 97 | 95 | 80 |
| `custom` | 14 | 26 | 0 | 31 | 18 |

**The surprise, and the honest reading:** the Allegro is *cheaper* in declarations than the default
gripper — 19 files against 31 — and that is not good news. It is missing from the places that would have to
admit it: `pal_sea_arm_simulation` declares it nowhere (0 files), the gripper has both a Gazebo and a MuJoCo
branch while the hand has neither, and `pal_sea_arm_moveit_config` carries no non-collision Allegro
declaration. **The missing edits are the bug**, not the saving. A block makes that visible: the block has an
`admission` field, and the Allegro's says `simulation: none`.

Structural comparison, from the two blocks:

| | `pal-pro-gripper` | `allegro-hand` |
| --- | --- | --- |
| own packages | 3, published as Humble debs (1.11.4) | 3, **not published anywhere public** |
| DOF | 1 prismatic + 1 mimic | 16 actuated, 21 joints, 22 links |
| hardware plugin | `robot_control/RobotControl` | `allegro_hand_system/AllegroHandSystem` |
| simulation | Gazebo **and** MuJoCo, selected by `sim_type` | none — CAN only |
| assets | 6 meshes + rviz show | 2 PAL adapter STLs; the hand's 21 meshes are not public |
| controllers | `${EE_SIDE_PREFIX}_controller` (JTC, 1 joint) | `gripper_{left,right}_controller` |
| grasp service | `pal_pro_gripper_wrapper` (`$grasper_srv`) | none |
| variants | `tool_changer` × 4 side prefixes | left/right reflect × 4 side prefixes |
| admission | any distro, sim works | `>= alum`, **no sim path**, excluded from xacro tests |

Both are registered through the same 19–31 declaration files, and both expand into the same two generated
families (61 collision SRDFs, 18 planner configs). So the block is not an Allegro special case — it is the
shape both end effectors already have, written down once.

---

## 3. Mapping: every place PAL needs it → the block field

| # | PAL file / site (verified) | What it encodes | Block field | Status |
| --- | --- | --- | --- | --- |
| 1 | `tiago_pro_configuration.yaml`, `pal_sea_arm_configuration.yaml` — `choices:` | legal values in the launch menu | `id` / `launch_value` | covered by declaration; menu should be derived (gap G1) |
| 2 | `tiago_pro.urdf.xacro` — 4 × `not in [...]` guard + include | valid-value check | `id` | covered |
| 3 | `ros2_control.urdf.xacro` — `allegro_ros2_control` macro, 4 × `xacro:if` for the 4 EE slots, include of `allegro_hand.ros2_control.xacro` | hardware plugin, CAN param, rw_rate, per-slot instance | `hardware` | covered |
| 4 | `pal_sea_arm_description/urdf/end_effector/end_effector.urdf.xacro` — coupler + tc_out links, meshes, gazebo material | adapter links + assets | `assets` | covered |
| 5 | `pal_sea_arm_description/meshes/arm_tiago_pro/*.STL` | 2 binary adapters | `assets` | covered as artifacts; **no digest/signature** (see §4) |
| 6 | `pal_sea_arm_moveit_config/config/srdf/end_effectors/allegro-hand.srdf.xacro` | SRDF for the hand | `srdf` | covered |
| 7 | `*/config/srdf/disable_collisions/*` (61 files) | collision matrix per (EE, FT sensor, side) | `generation.collisions` | **generated** — the block supplies the loop |
| 8 | `motion_planner_*.yaml` (50 files, 18 named for allegro) + `motion_planner.yaml.em` | planner params per combination | `generation.planner` | **generated** |
| 9 | `controllers.yaml.em` | MoveIt controller config per arm/EE | `generation.controllers` | **generated** |
| 10 | `tiago_pro_motions_allegro-hand_{left,right}.yaml` | motion lists | not yet modelled | **gap G2** (motions are data, per EE × side) |
| 11 | 4 × `package.xml` — `<exec_depend condition="$PAL_DISTRO >= alum">` | distro gating of 3 packages | `admission.requires_distro` | covered |
| 12 | `tiago_pro_gazebo.launch.py:104` — `packages.append('allegro_hand_description')`, gated on `is_public_sim` | model path in sim | `admission.simulation` | covered as a *refusal* (no sim support) |
| 13 | `default_controllers.launch.py` — builds `<ee>_controller_configuration` from the value | derivation of a package name | `controllers.package` | covered (declared, not derived at runtime) |
| 14 | `regen_em_file.py` — its own `end_effectors = [...]` list | second, blind enumeration | `id` (block is the only list) | covered → **this file disappears** |
| 15 | 2 × `test/test_xacro.py` — exclusion of the value on humble | test matrix | `admission.tests` | covered |
| 16 | `allegro_hand_description`, `allegro_hand_system`, `allegro_hand_controller_configuration` | the hand's own packages | `description` / `hardware` / `controllers` | **gap G3** — not public, referenced by name only |

---

## 4. Gaps (what the block does not cover, listed as Demo A requires)

- **G1 — the menu.** The launch menu (`choices:` in two YAMLs) is hand-maintained and drifts: `allegro-hand`
  and `custom` are offered on Humble but cannot resolve. A block list should generate the menu, and the
  menu should refuse what the block's `admission` refuses.
- **G2 — per-slot motions.** `tiago_pro_motions_<ee>_<side>.yaml` is data (joint targets), not a
  declaration. The block can name where it lives; it cannot invent it.
- **G3 — the hand's own packages** are outside the public repos. The block can declare them, with
  `requires_distro` and a refusal when absent — which is exactly what makes `allegro-hand` un-runnable on
  Humble today.
- **G4 — content identity.** Two STL assets and two `.em` templates have no digest in PAL's world. Our block
  should carry `artifact_sha256`-style identity (Cake's `CAP_SIGNATURE` model) so a swap can be attested;
  PAL's files cannot.
- **G5 — the collision matrix is genuinely combinatorial**, not derivable from the block alone: it is
  computed by MoveIt from the actual URDF collision geometry. The block supplies the loop (EE × FT sensor ×
  side); `pal_moveit_config_generator` still has to run. Declare this as a *generation step*, not a
  declaration, or the claim overreaches.

---

## 5. Next

1. **The exhibit itself:** render the two blocks as one page for Thomas — the six kinds as rows, the two end
   effectors as columns, and the 19–31 declaration files listed beneath. That page is Demo A.
2. Fill mapping rows 10 and 13–15 by reading those files end to end (currently from grep context), and add
   the pro-gripper versions of every row.
3. **A third block that must fail:** `custom` (14 declaration files, 0 generated, no package, no SRDF) — the
   block's `admission` should refuse it by name, the same way it refuses `allegro-hand` on Humble. That is
   the pre-flight demo in Demo A clothing.
4. Feed G1 back into the roadmap: the launch menu is a Demo A gap that also justifies Demo B's refusal.
5. Correct `../pal-findings/ALLEGRO-provenance.md`: the "zero commits mentioning allegro" line belongs to
   `pal_sea_arm_simulation`, not `pal_sea_arm` (measured: 3 allegro commits + the adapter meshes commit).
