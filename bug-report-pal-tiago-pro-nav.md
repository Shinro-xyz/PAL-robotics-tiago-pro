## Summary

In the public Docker image `palrobotics/public-simulation-humble-public`, the documented TIAGo Pro public-navigation command cannot launch. It always aborts with a launch substitution error, because the shipped `tiago_pro_gazebo` package (`1.14.1`) predates the fix that is already merged in `humble-devel`.

The command from the docs (`tutorial_public_docker.html` → "To launch the public navigation of the TIAGo Pro robot … adding the parameter `is_public_sim:=True`"):

```bash
source /opt/ros/humble/setup.bash
ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py navigation:=True world_name:=small_office is_public_sim:=True
```

aborts before anything is launched:

```
[ERROR] [launch]: Caught exception in launch (see debug for traceback):
    launch configuration 'base_type' does not exist
```

## Environment

| | |
|---|---|
| Image | `palrobotics/public-simulation-humble-public` (`sha256:aa5929b4535a3d658447f9ee6465ffb58735343fdd2f9650a5b31c03391d1715`, created 2026‑07‑13) |
| Package | `ros-humble-tiago-pro-gazebo 1.14.1-1jammy.20260219.063242` |
| Related | `ros-humble-tiago-pro-description 2.0.0-1jammy.20260305.105936` |
| Host / ROS | Ubuntu 26.04 desktop, ROS 2 Humble (in-container) |
| Note | `navigation:=False` works fine — Gazebo, controllers, MoveIt and the robot spawn all come up |

## Root cause

`tiago_pro_gazebo/launch/navigation_public_sim.launch.py` (v1.14.1) contains three defects. The first one hides the others.

**1. `base_type` is used but never declared.** `LaunchArguments` only declares `world_name`, `slam`, `use_sim_time`, `rviz`, yet:

```python
FindPackageShare(PythonExpression(["'", LaunchConfiguration('base_type'), "'_2dnav"])),
```

`base_type` is declared in `tiago_pro_gazebo.launch.py` but is **not** forwarded to this scoped include, so the substitution fails.

**2. The `PythonExpression` is malformed** (visible once #1 is worked around). It concatenates to `'omni_base'_2dnav`:

```
>>> eval("'omni_base'_2dnav")
SyntaxError: invalid syntax
```

The terminating quote is misplaced; it should be `"_2dnav'"`.

**3. The `params_file` value can never be resolved through `include_scoped_launch_py_description`.** This is the structural blocker, and it is why patching only #1 and #2 does not help. `include_scoped_launch_py_description` wraps the include in `GroupAction(forwarding=False)`, and `launch_pal.include_utils.get_nested_launch_configurations()` deliberately lifts every nested `LaunchConfiguration` found inside the argument substitutions into that group's reset dictionary. `base_type` therefore becomes `{'base_type': LaunchConfiguration('base_type')}`, which is evaluated *after* the scope has been cleared — a self-reference that cannot resolve. Instrumenting `SetLaunchConfiguration.execute` shows exactly this:

```
SetLaunchConfiguration NAME=params_file
  VALUE=PathJoin(FindPackageShare(PythonExpr(''' + LaunchConfig('base_type') + '_2dnav'')), 'config', 'nav_public_sim.yaml')
  FAILED=launch configuration 'base_type' does not exist
  SCOPE=['params_file', 'use_sim_time']
```

(Additionally, when using the non-scoped include instead, `launch_arguments` must be an iterable of `(name, value)` pairs — a `dict` raises `TypeError: too many values to unpack (expected 2)` inside `IncludeLaunchDescription.execute`.)

## Already fixed upstream — the image is stale

Commit `e2ef69cca` ("Non-passed argument issue removed", 2026‑04‑21, `humble-devel`) removes the substitution entirely and hardcodes the package, which is correct because `omni_base` is the only valid `base_type` for TIAGo Pro:

```diff
-        FindPackageShare(PythonExpression(["'", LaunchConfiguration('base_type'), "'_2dnav"])),
+        get_package_share_directory('omni_base_2dnav'),
```

That fix is included in the `1.18.0` tag (2026‑07‑17), i.e. **the fix landed three months before the image was built**, yet the image still ships the 2026‑02‑19 binary of `1.14.1`. The same broken file is present in tags `1.14.1` through `1.17.x`; `1.18.0` and `1.19.0` are fixed.

**Request:** rebuild/republish `palrobotics/public-simulation-humble-public` (and the tutorial's `docker run` pin, if any) from a `tiago_pro_gazebo` release ≥ `1.18.0`. Until then, the public-navigation half of the tutorial is not usable by anyone.

## Workaround for users on the current image

```bash
docker cp navigation_public_sim.launch.py.fixed \
  pal_docker:/opt/ros/humble/share/tiago_pro_gazebo/launch/navigation_public_sim.launch.py
```

where the corrected file declares `base_type: DeclareLaunchArgument = TiagoProArgs.base_type`, uses `["'", LaunchConfiguration('base_type'), "_2dnav'"]`, and includes `nav2_bringup` with `include_launch_py_description(...)` and `launch_arguments=[('params_file', ...), ...]`.

With that in place the full stack comes up correctly:

```
[lifecycle_manager_navigation]: Managed nodes are active
[lifecycle_manager_localization]: Managed nodes are active
[map_server]: Loading image_file: .../pal_maps/maps/small_office/map.pgm
```

verified running `amcl`, `map_server`, `planner_server`, `controller_server`, `bt_navigator`, `behavior_server`, `smoother_server`, `velocity_smoother`, `waypoint_follower`, `rviz2` and `gzclient` alongside the simulation.

## Separate issue (image entrypoint, not this package)

Worth routing to whoever owns the image if not you: `/gosu_entrypoint.sh` only auto-detects GNOME/GDM wayland xauth files:

```bash
if [ -f "$LOCAL_XDG_RUNTIME_DIR/gdm/Xauthority" ]; then
    LOCAL_XAUTHORITY=$(cd "$LOCAL_XDG_RUNTIME_DIR"; ls -1t {gdm/Xauthority,.mutter-Xwaylandauth.*} | head -1)
    export XAUTHORITY="$LOCAL_XDG_RUNTIME_DIR/$LOCAL_XAUTHORITY"
fi
```

On a KDE Plasma/Wayland session the cookie is `$XDG_RUNTIME_DIR/xauth_XXXXXX`, which matches neither pattern, so `XAUTHORITY` is never exported. `gzclient` then starts and immediately dies:

```
[gzclient-2] Authorization required, but no authorization protocol specified
[ERROR] [gzclient-2]: process has died [pid 50, exit code -6, cmd 'gzclient'].
```

The result is a running simulation with no window and no obvious error, which is easy to misread as "the simulation did not start". Adding `xauth_*` to the `ls -1t` glob (or honouring a passed-in `XAUTHORITY`) would fix it. The tutorial's `docker run` line also breaks when its `\` continuations are stripped by the terminal's paste mode, but that is a docs-only nit.
