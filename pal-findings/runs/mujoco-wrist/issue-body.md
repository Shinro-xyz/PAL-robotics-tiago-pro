## Summary

`tiago_pro_mujoco/launch/tiago_pro_mujoco.launch.py` passes each side's `wrist_model` argument to the **opposite** side, in two places: the `tiago_pro_bringup` include (the robot description) and the `tiago_pro_moveit_config` include (`move_group`). Every neighbouring argument in both blocks is forwarded straight through.

Effect: asking for a straight-wrist left arm gives you a straight-wrist **right** arm. The two wrist models are geometrically different — different meshes, masses, inertias and joint origins — so this silently builds a mirrored robot rather than renaming anything.

Fix: swap the two values at both sites.

## Environment

| | |
| --- | --- |
| Repo / branch | `pal-robotics/tiago_pro_simulation`, `humble-devel` |
| File | [`tiago_pro_mujoco/launch/tiago_pro_mujoco.launch.py`](https://github.com/pal-robotics/tiago_pro_simulation/blob/humble-devel/tiago_pro_mujoco/launch/tiago_pro_mujoco.launch.py) — last touched by `78fd8a9` (2026-04-07) |
| File sha256 | `117ec35b9b61ec2150bade7e20f290a6022666874fb16adb0ba21c798252b987` (bytes as fetched 2026-10-26) |
| Probes run in | `palrobotics/public-simulation-humble-public`, `sha256:aa5929b4…91d1715` (ROS 2 Humble, built 2026-07-13) |

`tiago_pro_mujoco` is **not installed** in the public image, and neither is its runtime dependency `mujoco_ros2_control`, so the MuJoCo simulation itself could not be run there. The launch file and the description were exercised separately — both run in the stock image, without installing anything.

## Root cause

Two blocks, identical transposition. First, the description include (lines 92-101):

```python
    tiago_bringup = include_scoped_launch_py_description(
        pkg_name="tiago_pro_bringup", paths=["launch", "tiago_pro_bringup.launch.py"],
        launch_arguments={
            "use_sim_time": LaunchConfiguration("use_sim_time"),
            "arm_type_right": launch_args.arm_type_right,
            "arm_type_left": launch_args.arm_type_left,
            "end_effector_right": launch_args.end_effector_right,
            "end_effector_left": launch_args.end_effector_left,
            "wrist_model_right": launch_args.wrist_model_left,      # <- crossed
            "wrist_model_left": launch_args.wrist_model_right,      # <- crossed
            "ft_sensor_right": launch_args.ft_sensor_right,
            "ft_sensor_left": launch_args.ft_sensor_left,
```

Second, the `move_group` include (lines 162-163), same two lines:

```python
            "wrist_model_right": launch_args.wrist_model_left,      # <- crossed
            "wrist_model_left": launch_args.wrist_model_right,      # <- crossed
```

In both blocks `end_effector_*`, `ft_sensor_*`, `ft_sensor_teleop_*`, `tool_changer_*` and `arm_type_*` are all `_right: ..._right`, `_left: ..._left`. Only `wrist_model_*` is inverted.

## Evidence

**1. What the launch file forwards**, read out of the `LaunchDescription` it builds (three consecutive runs, byte-identical):

```text
include #1  tiago_pro_bringup.launch.py
    wrist_model_right            <- LaunchConfiguration('wrist_model_left')
    wrist_model_left             <- LaunchConfiguration('wrist_model_right')

include #2  move_group.launch.py
    wrist_model_right            <- LaunchConfiguration('wrist_model_left')
    wrist_model_left             <- LaunchConfiguration('wrist_model_right')
```

**2. Which arm each value actually builds** (`tiago_pro.urdf.xacro` expanded in the image):

| expansion arguments | `arm_left` | `arm_right` |
| --- | --- | --- |
| `wrist_model_left:=straight-wrist wrist_model_right:=spherical-wrist` | `straight-wrist` | `spherical-wrist` |
| `wrist_model_left:=spherical-wrist wrist_model_right:=straight-wrist` | `spherical-wrist` | `straight-wrist` |

The two expansions differ by **132 diff lines**: mesh paths (`straight-wrist/arm_5_link.stl` vs `spherical-wrist/arm_5_link.stl`), link masses and inertias, and joint origins. This is a different physical arm, which is why the transposition is not cosmetic.

## Reproduce

The description half needs nothing installed:

```bash
xacro /opt/ros/humble/share/tiago_pro_description/robots/tiago_pro.urdf.xacro \
      wrist_model_left:=straight-wrist wrist_model_right:=spherical-wrist
```

Swap the two values and diff; the `arm_left`/`arm_right` mesh paths and inertias swap sides.

The forwarding half comes from calling `generate_launch_description()` on the file and printing, for each `IncludeLaunchDescription` it creates, the `(name, value)` pairs — showing `wrist_model_right` reading `wrist_model_left`. I can post the small probe script if useful.

One note while probing: on `humble-devel` this launch file references `CommonArgs.mj_initial_pose`, which the image's `launch_pal` (0.20.3) does not define, so the file cannot even be imported there. That looks like ordinary version skew rather than a bug, but it means this launch file needs a `launch_pal` newer than the one in the public image.

## Impact

Anyone setting `wrist_model_left` / `wrist_model_right` asymmetrically on `tiago_pro_mujoco` gets the mirrored robot, in the description **and** in the MoveIt configuration, with no warning. Symmetric configurations (`spherical-wrist` on both sides, the default) are unaffected, which is presumably why it has gone unnoticed.

## Fix

```diff
-            "wrist_model_right": launch_args.wrist_model_left,
-            "wrist_model_left": launch_args.wrist_model_right,
+            "wrist_model_right": launch_args.wrist_model_right,
+            "wrist_model_left": launch_args.wrist_model_left,
```

at lines 100-101, and again at lines 162-163.
