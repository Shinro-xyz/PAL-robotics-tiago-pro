# TIAGo Pro public-simulation, working locally

Two problems with `palrobotics/public-simulation-humble-public` on this machine, and
the scripts that work around both. Delete this whole folder once PAL publishes an
image with `tiago_pro_gazebo` >= 1.18.0 (see "Upstream status" below).

## Steps

```bash
cd ~/exchange/tiago-pro-sim

./run-sim.sh                    # starts container 'pal_docker' with a working X cookie

# in a second terminal on the host:
./apply-fix.sh pal_docker       # patches the broken nav launch file inside the container
```

Then, inside the container's shell:

```bash
source /opt/ros/humble/setup.bash
ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py \
  navigation:=True world_name:=small_office is_public_sim:=True
```

Expect two windows (Gazebo + RViz), `Managed nodes are active` from both lifecycle
managers, and this map load:

```text
[map_server]: Loading image_file: .../pal_maps/maps/small_office/map.pgm
```

Re-attach later with `docker start -ai pal_docker`. Re-run `./apply-fix.sh` only if
the container is recreated (`run-sim.sh` removes and recreates it every time).

## Problem 1 — no Gazebo window (fixed by `run-sim.sh`)

`gzclient` starts, then dies within a second:

```text
[gzclient-2] Authorization required, but no authorization protocol specified
[ERROR] [gzclient-2]: process has died [pid 50, exit code -6, cmd 'gzclient'].
```

The image's `/gosu_entrypoint.sh` only looks for `$LOCAL_XDG_RUNTIME_DIR/gdm/Xauthority`
and `$LOCAL_XDG_RUNTIME_DIR/.mutter-Xwaylandauth.*`. This desktop is KDE Plasma /
KWin Wayland, where the cookie is `$XDG_RUNTIME_DIR/xauth_XXXXXX`, so `XAUTHORITY` is
never exported and the GUI client cannot authenticate. The simulation runs fine
headless, which makes this look like "the simulation did not start".

`run-sim.sh` resolves the live cookie and passes it as
`XAUTHORITY=/tmp/local-xdg-runtime/<name>` into the already-mounted runtime dir.
No `xhost +` needed, so X access control stays enabled.

## Problem 2 — `navigation:=True` cannot launch (fixed by `apply-fix.sh`)

The image ships `ros-humble-tiago-pro-gazebo 1.14.1` (binary built 2026-02-19). Its
`navigation_public_sim.launch.py` has three defects:

1. uses `LaunchConfiguration('base_type')` without declaring it
   -> `launch configuration 'base_type' does not exist`
2. its `PythonExpression` concatenates to `'omni_base'_2dnav` -> `SyntaxError`
3. the `params_file` value cannot survive `include_scoped_launch_py_description`:
   `GroupAction(forwarding=False)` clears the scope, and
   `launch_pal.include_utils.get_nested_launch_configurations()` lifts nested
   `LaunchConfiguration`s into the reset dict, so `base_type` becomes a
   self-reference evaluated after the clear

The patched file declares `base_type`, fixes the quote to `"_2dnav'"`, and uses the
non-scoped `include_launch_py_description` with `launch_arguments` as a list of
tuples. See `navigation_public_sim.launch.py.fixed`, beside this file; the diff
against the shipped 1.14.1 is `navigation_public_sim.launch.py.diff` in the same
directory.

## Upstream status

Already fixed on `humble-devel` in commit `e2ef69cca` ("Non-passed argument issue
removed", 2026-04-21), which replaces the substitution with a hardcoded
`get_package_share_directory('omni_base_2dnav')` — correct, since `omni_base` is the
only valid `base_type` for TIAGo Pro.

| tag | file |
| --- | --- |
| 1.14.1 - 1.17.x | broken |
| 1.18.0 (2026-07-17), 1.19.0 | fixed |

Reported upstream: pal-robotics/tiago_pro_simulation#5.

## Worlds that have both a `.world` and a matching map

`small_office`, `pal_office`, `home`, `hospital`, `willow_garage`,
`corridor_110cm`, `corridor_85cm`, `corridor_95cm`.

Anything else will start Gazebo but break localization (`pal_maps/maps/<world>/map.yaml`
missing). Note the PAL docs use `world_name:=emtpy` — a typo that silently falls back
to a bare empty world; use `empty`.

## Performance

No `/dev/dri` is passed, so Gazebo renders with Mesa llvmpipe at about 0.8-0.9x real
time. For hardware rendering on the Intel Arc iGPU, uncomment the two lines in
`run-sim.sh` (`--device /dev/dri --group-add <render gid>`); the container user is not
in the `render` group, so `--group-add` is required, not optional.
