# `tiago_pro_mujoco.launch.py` forwards `wrist_model_left`/`wrist_model_right` crossed

## Summary

`tiago_pro_mujoco/launch/tiago_pro_mujoco.launch.py` passes each side's `wrist_model` argument to
the **opposite** side, at two places: the `tiago_pro_bringup` include (the robot description) and the
`tiago_pro_moveit_config` include (`move_group`). Every neighbouring argument in both blocks is
forwarded straight through.

Effect: asking for a straight-wrist left arm gives you a straight-wrist **right** arm. The two wrist
models are geometrically different — different meshes, masses, inertias and joint origins — so this
silently builds a mirrored robot rather than renaming anything.

Fix: swap the two values at both sites.

## Environment

| Field | Value |
| --- | --- |
| Source | `pal-robotics/tiago_pro_simulation`, branch `humble-devel` |
| File | `tiago_pro_mujoco/launch/tiago_pro_mujoco.launch.py` (verbatim copy attached, sha256 `117ec35b9b61ec2150bade7e20f290a6022666874fb16adb0ba21c798252b987`) |
| Retrieved | 2026-10-26 |
| Image used for the probes | `palrobotics/public-simulation-humble-public`, `sha256:aa5929b4…91d1715` (ROS 2 Humble, 2026-07-13) |

`tiago_pro_mujoco` is **not installed** in the public image, and neither is its runtime dependency
`mujoco_ros2_control`, so the MuJoCo simulation itself cannot be run there. The two probes below
therefore exercise the launch file and the description separately — both run in the stock image.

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

`end_effector_*`, `ft_sensor_*`, `ft_sensor_teleop_*`, `tool_changer_*`, `arm_type_*` are all
`_right: ..._right`, `_left: ..._left` in both blocks. Only `wrist_model_*` is inverted.

## Evidence

**1. The forwarding, read out of the built launch description** (3 consecutive runs, byte-identical —
`md5 3ef83ba8fe1da1d562ae6221a62c9a33`):

```text
include #1  tiago_pro_bringup.launch.py
    wrist_model_right            <- LaunchConfiguration('wrist_model_left')
    wrist_model_left             <- LaunchConfiguration('wrist_model_right')

include #2  move_group.launch.py
    wrist_model_right            <- LaunchConfiguration('wrist_model_left')
    wrist_model_left             <- LaunchConfiguration('wrist_model_right')
```

**2. Which arm each value actually builds** (`tiago_pro.urdf.xacro`, expanded in the image):

| expansion arguments | `arm_left` | `arm_right` |
| --- | --- | --- |
| `wrist_model_left:=straight-wrist wrist_model_right:=spherical-wrist` | `straight-wrist` | `spherical-wrist` |
| `wrist_model_left:=spherical-wrist wrist_model_right:=straight-wrist` | `spherical-wrist` | `straight-wrist` |

The two expansions differ by **132 diff lines**: mesh paths (`straight-wrist/arm_5_link.stl` vs
`spherical-wrist/arm_5_link.stl`), link masses and inertias, and joint origins. This is a different
physical arm, which is why the transposition is not cosmetic.

## Reproduce

Both commands run in the stock image, unmodified:

```bash
# 1. what the launch file forwards (walks the LaunchDescription it builds)
python3 probe-mujoco-args.py tiago_pro_mujoco.launch.py

# 2. what each wrist model builds, per side
xacro /opt/ros/humble/share/tiago_pro_description/robots/tiago_pro.urdf.xacro \
      wrist_model_left:=straight-wrist wrist_model_right:=spherical-wrist
```

Note on the first command: on `humble-devel` the launch file references
`CommonArgs.mj_initial_pose`, which the image's `launch_pal` (0.20.3) does not define, so it cannot
even be imported there — the attached wrapper supplies that one placeholder attribute name and
nothing else. (Worth knowing independently: this launch file requires a `launch_pal` newer than the
image ships.)

## Impact

Anyone setting `wrist_model_left`/`wrist_model_right` asymmetrically on `tiago_pro_mujoco` gets the
mirrored robot, in the description **and** in the MoveIt configuration, with no warning. Symmetric
configurations (`spherical-wrist` on both sides, the default) are unaffected — which is presumably
why this has gone unnoticed.

## Fix

```diff
-            "wrist_model_right": launch_args.wrist_model_left,
-            "wrist_model_left": launch_args.wrist_model_right,
+            "wrist_model_right": launch_args.wrist_model_right,
+            "wrist_model_left": launch_args.wrist_model_left,
```

at lines 100-101 and again at lines 162-163.
