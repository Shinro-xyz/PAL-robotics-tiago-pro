# Phase 0 — Actions #3 and #4: end-effector inventory of the PAL public image

**Status:** done · **Owner:** Adil · **Roadmap actions:** #3, #4 (due Fri 23 Oct) · **Date:** Mon 26 Oct 2026
**Feeds:** Phase 0 "Done when" (simulation runs with each available end effector), Demo B fallback pair, Phase 1 baseline (#8)

---

## Bottom line

The public image declares **four** end-effector values and **runs two of them**.

| `end_effector_left/right` | Launch accepts | Simulation reaches steady state | What happens otherwise |
| --- | --- | --- | --- |
| `pal-pro-gripper` (default) | yes | **yes** — 7 controllers active, 80 links | — |
| `no-end-effector` | yes | **yes** — 5 controllers active, 56 links | — |
| `custom` | yes | **no** — `ros2 launch` exits rc 1 | `pal_sea_arm_moveit_config/config/srdf/end_effectors/custom.srdf.xacro` does not ship |
| `allegro-hand` | yes | **no** — `ros2 launch` exits rc 1 | `package 'allegro_hand_controller_configuration' not found` |

### The failure is not clean — it leaves debris

Both bad values abort **after** Gazebo has started, and `ros2 launch` does **not** clean up after
itself. Measured with `ps` inside the container, sampled while the launch was already dead:

| Value | Processes orphaned at sample time (ppid 1) |
| --- | --- |
| `allegro-hand` | `gzserver` ×1, `move_group` ×1, `python3` ×2 (`spawn_entity`), `sh` ×4 (spawner wrappers) |
| `custom` | `gzserver` ×1 |

`gzserver` was still running when the probe sampled (≈40 s after launch); `move_group` dies by itself
around t≈35 s. A human has to
hunt the leftovers down by hand.

Why: `include_scoped_launch_py_description` returns an `IncludeLaunchDescription`, which is expanded
during **execution**, not when the launch description is built. So Gazebo and the spawners are already
running when the controller-package (or SRDF) resolution raises, and `ros2 launch` exits leaving them
alive and reparented to pid 1.

**Methodological trap:** the launch log does *not* show them — it truncates at the abort (18 lines for
`allegro-hand`, and no `process started with pid` line for `gzserver` at all, because the buffered
stream is lost on abnormal exit). An earlier pass of this work wrongly concluded "no `gzserver` process
ever spawned" from exactly that log. **Use `ps`, not the log.**

**Answer to roadmap action #4: the Allegro Hand does not load in the public image.**
**Consequence for Demo B: the fallback pair is not a fallback, it is the demo.** Demo B swaps
`pal-pro-gripper` ↔ `no-end-effector` unless PAL supplies an Allegro-capable image or we install the
three missing packages ourselves (see "What it would take").

This closes roadmap risk row *"No Allegro Hand in the public image — Week 0 check — Swap the PAL Pro
Gripper and no end effector."* The fallback is confirmed to work.

---

## Answer to action #3: the values the launch accepts

Enumerated from `tiago_pro_description/config/tiago_pro_configuration.yaml`, and **enforced**: the
config drives `DeclareLaunchArgument(choices=[...])` via `launch_pal.arg_utils.LaunchArgCreator.dict_to_launch_arg`,
so anything else is rejected before the launch description is built.

```text
$ ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py ... end_effector_right:=robotiq-2f-85
[ERROR] [launch.actions.declare_launch_argument]: Argument "end_effector_right" provided value
        "robotiq-2f-85" is not valid. Valid options are:
        ['pal-pro-gripper', 'custom', 'no-end-effector', 'allegro-hand']
[ERROR] [launch]: Caught exception in launch (see debug for traceback): ...
```

So: **4 accepted, 2 usable.** `robotiq-2f-85` / `robotiq-2f-140` / `pal-hey5` appear as SRDF files in
`tiago_moveit_config` (TIAGo, not TIAGo Pro) and are **not** valid for TIAGo Pro.

The full launch surface of `tiago_pro_gazebo.launch.py` is 17 robot-configuration arguments plus 10
common ones — all of them come from the same YAML:

- robot: `arm_type_{right,left}` `wrist_model_{right,left}` `tool_changer_{right,left}`
  `end_effector_{right,left}` `ft_sensor_{right,left}` `ft_sensor_teleop_{right,left}`
  `camera_model` `laser_model` `has_teleop_arms` `has_wrist_camera`
- common: `base_type` `navigation` `advanced_navigation` `slam` `docking` `moveit` `world_name`
  `tuck_arm` `is_public_sim` `namespace` `rviz` `gzclient`

Note `torque_estimation`, `calibration_tool`, `limits_v2`, `wheel_model` exist in the YAML but are
**not** declared by `tiago_pro_gazebo.launch.py` — only by the bringup/controller launches.

### Measured: what each working value produces

| | `pal-pro-gripper` | `no-end-effector` |
| --- | --- | --- |
| Active controllers | 7 — `arm_{left,right}`, `head`, `torso`, `joint_state_broadcaster`, `gripper_{left,right}_controller` | 5 — same minus both gripper controllers |
| URDF links / joints | 80 / 79 | 56 / 55 |
| URDF size (`robot_description`) | 102 331 B | 70 474 B |
| End-effector links present | `gripper_{left,right}_base_link`, `…_grasping_link`, `…_fingertip_{left,right}_link`, screws, inner/outer fingers | none |
| TF `base_footprint` → `arm_right_7_link` | resolves — (0.839, −0.441, 0.386) | same translation (rotation differs in the 3rd decimal) |
| TF `base_footprint` → `gripper_right_grasping_link` | resolves — (0.983, −0.493, 0.303) | `frame does not exist`, retried until SIGINT |

The affected set for Demo B is therefore **exactly two controllers** (`gripper_left_controller`,
`gripper_right_controller`) plus everything that re-parses the description: `robot_state_publisher`
(URDF), `move_group` + `play_motion2` (SRDF, `disable_collisions`). The description delta is **24 URDF
links / 24 joints** (80/79 → 56/55) — the entire gripper chain, which is also the 24 TF frames that
appear and disappear. That is the smallest honest transaction, and it is the number to quote at G1.

---

## Answer to action #4: why the Allegro Hand cannot load

The image ships **none** of the three Allegro packages. They are declared as `exec_depend` in the
PAL packages, but **only for `$PAL_DISTRO >= alum`** — i.e. deliberately excluded from Humble:

| Package | Declared in | `tiago_pro_*` in image |
| --- | --- | --- |
| `allegro_hand_description` | `tiago_pro_description/package.xml:21`, `tiago_pro_gazebo/package.xml:20`, `pal_sea_arm_description/package.xml:21` | absent |
| `allegro_hand_controller_configuration` | `tiago_pro_controller_configuration/package.xml:18` | absent |
| `allegro_hand_system` | `pal_sea_arm_description/package.xml:20` | absent |

```text
$ grep -rn allegro /opt/ros/humble/share/*/package.xml
pal_sea_arm_description/package.xml:20:  <exec_depend condition="$PAL_DISTRO >= alum">allegro_hand_system</exec_depend>
pal_sea_arm_description/package.xml:21:  <exec_depend condition="$PAL_DISTRO >= alum">allegro_hand_description</exec_depend>
tiago_pro_controller_configuration/package.xml:18:  <exec_depend condition="$PAL_DISTRO >= alum">allegro_hand_controller_configuration</exec_depend>
tiago_pro_description/package.xml:21:  <exec_depend condition="$PAL_DISTRO >= alum">allegro_hand_description</exec_depend>
tiago_pro_gazebo/package.xml:20:  <exec_depend condition="$PAL_DISTRO >= alum">allegro_hand_description</exec_depend>
```

Four independent breakages, in the order the launch hits them:

1. **Controller package missing** (the one that fires first, from `tiago_pro_controller_configuration`):
   ```python
   ee_pkg_name = f'{end_effector_underscore}_controller_configuration'   # → allegro_hand_controller_configuration
   ```
   → `[ERROR] [launch]: Caught exception in launch: "package 'allegro_hand_controller_configuration'
   not found, searching: ['/opt/ros/humble']"`

2. **`allegro_hand_description` is deliberately withheld in public sim.** `tiago_pro_gazebo.launch.py:104`:
   ```python
   if not is_public_sim == 'True':
       packages.append('allegro_hand_description')     # GAZEBO_MODEL_PATH
   ```
   So even on a distro that has it, `is_public_sim:=True` never puts the Allegro meshes on
   `GAZEBO_MODEL_PATH`/`GAZEBO_RESOURCE_PATH`.

3. **The URDF `$(find allegro_hand_description)` would hard-fail.** `tiago_pro_description/ros2_control/ros2_control.urdf.xacro:167-168`:
   ```xml
   <xacro:if value="${… end_effector_right == 'allegro-hand' …}">
     <xacro:include filename="$(find allegro_hand_description)/urdf/allegro_hand.ros2_control.xacro" />
   ```
   `$(find …)` on an absent package is a fatal xacro error, not a warning.

4. **The Allegro hand is declared as real hardware, not simulated.** Same file, the macro it uses:
   ```xml
   <ros2_control name="ros2_control_allegro_hand_system_${side}" type="system" rw_rate="200">
     <hardware><plugin>allegro_hand_system/AllegroHandSystem</plugin>
              <param name="${can_device_name}">${allegro_can}</param>
   ```
   This is a CAN `system` plugin (the `${allegro_can}` param is `can1`/`can2`; EtherCAT appears elsewhere
   in this file, on the arm, not here). There is **no Gazebo plugin** for the Allegro hand in the
   image. `default_controllers.launch.py:183` confirms the split:
   ```python
   if end_effector == 'allegro-hand' and use_sim_time == 'False':
       ee_launch_file = 'allegro_hand_controller_libhand.launch.py'    # real robot only
   ```
   `tiago_pro_bringup/config/motions/tiago_pro_motions_allegro-hand_{left,right}.yaml` are both
   headed `# PLAY MOTION NOT SUPPORTED YET FOR ALLEGRO`.

**Not an artifact of a stale image:** re-checked against `humble-devel` (`tiago_pro_gazebo` 1.19.0, 26 Oct
2026) — all four still apply. The URDF still declares `allegro_hand_system/AllegroHandSystem` with CAN
params (`ros2_control.urdf.xacro:26-33`); `default_controllers.launch.py` still gates the Allegro launch
on `use_sim_time == 'False'` (now line 215); `tiago_pro_gazebo.launch.py` still appends the description to
`GAZEBO_MODEL_PATH` only `if not is_public_sim == 'True'` (now lines 103-104); and
`allegro_hand_description` is still `exec_depend condition="$PAL_DISTRO >= alum"` (`package.xml:20`).
What *has* changed upstream is the Gazebo stack: `tiago_pro_gazebo` now takes
`gazebo_version:={classic,gazebo}` and depends on both `gazebo_ros` and `ros_gz_sim`, so "Gazebo Classic"
is a property of this image, not of the stack.

**Where the Allegro does exist:** `pal_sea_arm_moveit_config` ships 5 SRDF files (`allegro-hand.srdf.xacro`
plus four `disable_collisions/*allegro*` variants), `tiago_pro_moveit_config` ships **57**
`config/srdf/disable_collisions/tiago_pro_*allegro*.srdf.xacro` plus **9** autogenerated
`config/controllers/controllers_*allegro*.yaml` controller-name lists, `tiago_pro_bringup` ships **18**
`config/motion_planner/motion_planner_*allegro-hand*.yaml` combinations, and
`pal_sea_arm_description/meshes/arm_tiago_pro/` ships the two adapter meshes
(`allegro_coupler_link.STL`, `allegro_tc_out_link.STL`). So the *MoveIt and adapter* side of the
Allegro is fully present; the *hand description + controller + hardware* side is not. That asymmetry
is itself a finding: it is exactly the "one parameter in ten packages" fan-out Thomas described,
visible in one image. See `ALLEGRO-provenance.md`.

### What it would take to show Allegro in Demo B

Not a config flag — three things, roughly in order of risk:

1. `allegro_hand_description` from the Wonik/ROS source (`allegro_hand_ros2` / PAL's alum build) — **meshes + URDF**.
2. A Gazebo controller for the hand: replace `allegro_hand_system/AllegroHandSystem` with
   `gazebo_ros2_control` in the URDF (a fork of `allegro_hand.ros2_control.xacro`), or accept the
   hand as a fixed, unactuated visual.
3. `allegro_hand_controller_configuration` (or a hand-written replacement) — the controller YAML.

Plus a decision on whether an unactuated hand is honest enough for the demo. My read: **do not spend
Phase 2 on this.** Demo B's claim is "the affected set derived from declarations, health check,
rollback, record" — that claim is identical with `no-end-effector`, which the image supports today.
Keep Allegro as the *Demo A* payload (declaration + mapping), where it costs nothing and still shows
PAL the fan-out.

---

## Method (reproducible)

```bash
cd ~/exchange/pal-findings
./test-ee.sh <ee_value> <tag> [uptime_seconds] [ros_domain_id]
# e.g. ./test-ee.sh allegro-hand ee-allegro-hand 40
```

Runs **from the host**: it detects it is outside the image and re-execs itself in a throwaway
`--rm` container (`pal_ee_<tag>`) with this directory mounted at `/home/user/exchange/pal-findings`,
so no setup is needed. It still works if invoked inside the PAL container. `IMAGE=<tag>` overrides the
image.

Each run launches
`tiago_pro_gazebo.launch.py world_name:=empty is_public_sim:=True navigation:=False rviz:=False
gzclient:=False moveit:=True tuck_arm:=False end_effector_{right,left}:=<value>` (headless), under
`setsid` so one negative-PID signal reaches the whole tree; holds it up for `uptime`; samples
nodes / topics / `ros2 control list_controllers` / `ros2 control list_hardware_interfaces` /
`ros2 param get /robot_state_publisher robot_description` / `tf2_echo`; then sends `SIGINT` and waits.

**Health accounting is split at our own SIGINT** (`launch.pre-shutdown.log` is the run, the rest is
teardown). This matters: PAL's launches print benign `ERROR` lines at startup and one
`Interrupted while waiting for the service. Exiting.` at shutdown, so a naive `grep -c ERROR` reports
false failures on a healthy run. Verdicts:

| `verdict` | Meaning |
| --- | --- |
| `survived_window` | alive at sample time, exited cleanly (rc 0 / 130) |
| `died_before_sample` | launch was gone before sampling — the config did not come up |
| `survived_but_needed_sigkill` | alive throughout, ignored SIGINT |
| `exited_rc_<n>` | anything else, with the code |

Evidence per value in `runs/<tag>/`: `meta.txt` (verdict + `controllers_active`,
`errors_pre_shutdown`, `deaths_pre_shutdown`, `orphans_at_sample`, `forced_kill`), `launch.log`,
`launch.pre-shutdown.log`, `graph.txt`, `controllers.txt`, `hw_interfaces.txt`, `urdf.txt`,
`tf_arm7.txt`, `tf_gripper.txt`.

| Tag | Value | Verdict | Controllers | Orphans left behind |
| --- | --- | --- | --- | --- |
| `ee-pal-pro-gripper` | `pal-pro-gripper` | `survived_window` (110 s) | 7 | none |
| `ee-no-end-effector` | `no-end-effector` | `survived_window` (110 s) | 5 | none |
| `ee-custom` | `custom` | `died_before_sample` — missing `custom.srdf.xacro` | 0 | `gzserver` ×1 |
| `ee-allegro-hand` | `allegro-hand` | `died_before_sample` — missing controller package | 0 | `gzserver`, `move_group`, `spawn_entity`, 4 × `sh` spawners |

### Environment

| Field | Value |
| --- | --- |
| Image | `palrobotics/public-simulation-humble-public` — `sha256:aa5929b4…91d1715`, built 2026‑07‑13 |
| Host | Ubuntu, x86‑64, no GPU passthrough (llvmpipe); headless (`gzclient:=False`) |
| Key packages | `tiago_pro_description` 2.0.0 · `tiago_pro_gazebo` 1.14.1 · `tiago_pro_bringup` 2.0.0 · `tiago_pro_controller_configuration` 2.0.0 · `tiago_pro_moveit_config` 1.4.1 · `pal_sea_arm_description` 1.24.0 · `pal_sea_arm_moveit_config` 1.0.5 · `pal_pro_gripper_description` 1.11.4 · `launch_pal` 0.20.3 |
| ROS pkgs in image | 412 (`ros-humble-*`), of which 46 are PAL packages (30 `ros-humble-tiago*`, 16 `ros-humble-pal*`), 0 Allegro debs |

### Side observations (not blockers, worth knowing for the baseline)

- **`custom` is a declared choice with no assets.** `pal_sea_arm_moveit_config` ships SRDF for only
  `no-end-effector`, `pal-pro-gripper`, `allegro-hand`. So "custom" means "you supply the files" —
  and it fails in MoveIt before it ever reaches the controller layer.
- **Pre-existing SRDF/URDF mismatch**, printed on every run: move_group and play_motion2 both report
  `Error: Joint 'arm_teleop_left_N_joint' declared as part of group 'arm_teleop_left' is not known to
  the URDF` (14 joints) with the default `has_teleop_arms:=False` — 40 log lines per run. These are
  **not** `[ERROR]`-tagged, so they are invisible to both `grep ERROR` and to `errors_pre_shutdown`.
  Cosmetic, but it means neither "no `[ERROR]` lines" nor "no 'error' substring" is a health signal;
  the checks must assert on controllers/TF/MoveIt state.
- **Shutdown behaviour is not a health signal.** A clean `SIGINT`/`SIGTERM` to the launch brings
  everything down without complaint, and killing `gzserver` alone leaves `move_group` alive and
  apparently healthy. I saw one `move_group` `exit code -11` in `~MoveItCpp` during an early probe,
  but could not reproduce it in two controlled runs, so I am not drawing a conclusion from it.
  The rule stands regardless: the rollback record must name the *check* that failed, not
  "process died".
- `Navigation` with `is_public_sim:=True` is still broken in 1.14.1 — three defects in
  `navigation_public_sim.launch.py`, already reported with a working patch in
  `../../bug-report-pal-tiago-pro-nav.md` and `tiago-pro-sim/`. Not needed for Demo B (criterion 2 is
  *MoveIt plans a motion*, not nav2).

---

## Roadmap open question answered: does configuration-by-combination drive the fan-out?

The roadmap asks this explicitly ("What PAL already has" → **Configuration by combination**: *a launch
helper builds a suffix from arm, end effector and force sensor, such as `_pal-pro-gripper_rokubi`.
Phase 1 checks whether this drives the fan-out.*).

**Verdict: it amplifies the fan-out. It does not drive it.**

**What the helper actually does.** `tiago_pro_launch_utils.get_tiago_pro_hw_suffix()` concatenates
`get_single_arm_hw_suffix(arm, end_effector, ft_sensor)` per side, producing `_<ee>`, `_<ee>_<ft>` or
`_no-arm`. It composes a **name** — it is a string builder, not a decision point. It never sees the
menu, the dependency conditions, the xacro include, the Gazebo model path or the SRDF choice.

**What it genuinely costs.** Combinatorial *filenames*, which is why the motion-planner config set is
18 files (4 end effectors × 2 arm configurations × 2 teleop settings). Those 18 are produced by
`tiago_pro_bringup/scripts/regen_em_file.py` expanding `motion_planner.yaml.em` — so they are **not 18
hand edits**. That distinction matters when the number goes in front of Guillaume.

**What actually drives it.** The value is independently re-decided in ~10 packages with no shared
source, and the two places that *do* enumerate the legal values cannot see each other:

| Site | Values it believes in |
| --- | --- |
| `tiago_pro_description/config/tiago_pro_configuration.yaml` | `['pal-pro-gripper', 'custom', 'no-end-effector', 'allegro-hand']` |
| `tiago_pro_bringup/scripts/regen_em_file.py` | `["pal-pro-gripper", "custom", "no-end-effector", "allegro-hand"]` (+ `arm_types`, `has_teleop_arms`) |
| 4 × `package.xml` | condition `$PAL_DISTRO >= alum` on the Allegro's three packages |
| `tiago_pro.urdf.xacro` / `ros2_control.urdf.xacro` / `end_effector.urdf.xacro` | valid-value checks ×4, include + hardware plugin + 21-joint set |
| `tiago_pro_gazebo.launch.py` | `GAZEBO_MODEL_PATH` package list, gated on `is_public_sim` |
| `pal_sea_arm_moveit_config` | which `<ee>.srdf.xacro` + `disable_collisions` to load |

That mutual blindness is the mechanism: `allegro-hand` is offered by the menu, enumerated by the
generator, and **switched off** in the dependency conditions — and nothing reconciles the three.

**Scale, for the mapping (not yet the final count — that is #8a).** Working-tree `end_effector`
references across the public repos: **47 files / 394 hits** — `tiago_pro_robot` 26/271,
`pal_sea_arm` 18/98, `tiago_pro_simulation` 3/25. These must be **classified** into *must edit by hand*,
*already derived at runtime* (e.g. `default_controllers.launch.py` builds `<ee>_controller_configuration`
from the value), and *incidental* — the defendable number is the first bucket, not 394.

---

## What this changes in the roadmap

1. **Risk row "No Allegro Hand in the public image" → closed, fallback confirmed.** Demo B pairs
   `pal-pro-gripper` ↔ `no-end-effector`.
2. **A failed swap leaves a half-built robot running.** This is the sharpest argument for Demo B that
   this phase produced, and it is not a declaration-model argument — it is purely a transaction
   argument. Set an unsupported `end_effector_*`, and PAL's stack starts Gazebo, then abandons it
   orphaned along with the spawners and `move_group`. Nothing stops, nothing reports, nothing records.
   Cake's claim lands directly on that: derive the affected set, stop precisely it, start the new one,
   verify, and on failure roll back — so the previous end effector is still working and the record
   names the check that failed. Pair it with the four `custom`/`allegro-hand` debris measurements.
3. **The affected set is small and countable**: 2 gripper controllers, `robot_state_publisher`,
   `move_group`, `play_motion2`, 24 TF link frames. Good news for the G0 conversation in both
   directions — it is a cheap transaction to attempt, and it is also a cheap transaction for
   Module Manager to already do, so the demo must lead with health check + rollback + record
   exactly as the risks table says.
4. **Phase 0 "Done when" is answered, not satisfied**: the simulation runs with 2 of the 4 declared
   values, and the two that fail fail for reasons outside our control. Recommend stating that
   explicitly in the G0 answer rather than claiming "each available end effector".
5. **The roadmap's "configuration by combination" question is answered** (see above): the suffix
   helper amplifies, the re-decided-value-in-ten-packages pattern drives. That closes a Phase 1
   "checks whether…" item instead of leaving it dangling.
6. **Demo A gets a better exhibit than planned.** The `allegro-hand` case is not hypothetical: it is
   a real entry in PAL's own choice list that is broken across description, controller configuration,
   hardware plugin and public-sim model path, while MoveIt already supports it. One block per end
   effector covering *that* is a sharper demo than counting git lines.

## Next

- **#8a** — count the Allegro change set from public git history (repos, packages, files, lines).
- **#8b** — time a full relaunch on this machine (baseline for criterion 4); map what Module Manager
  already covers.
- Both are due Fri 30 Oct and feed G1 (criteria freeze) the same day.
