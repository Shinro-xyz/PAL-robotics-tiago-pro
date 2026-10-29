Phase 0 — end-effector probe evidence (TIAGo Pro public simulation)
====================================================================

Image:   palrobotics/public-simulation-humble-public
         sha256:aa5929b4…91d1715, built 2026-07-13, ROS 2 Humble, tiago_pro_gazebo 1.14.1
Host:    x86-64, headless (gzclient:=False), llvmpipe, no GPU passthrough
Date:    26 Oct 2026

Command (identical for all four runs; only the end-effector value changes):

  ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py \
    world_name:=empty is_public_sim:=True navigation:=False rviz:=False \
    gzclient:=False moveit:=True tuck_arm:=False \
    end_effector_right:=<value> end_effector_left:=<value>

Run from a stock container, no patches, no source changes. One `setsid` process
group per run so a single signal reaches the whole tree.


Summary
-------

  tag                    end_effector       verdict             controllers  orphans
  ee-pal-pro-gripper     pal-pro-gripper    survived_window     7            none
  ee-no-end-effector     no-end-effector    survived_window     5            none
  ee-custom              custom             died_before_sample  0            gzserver x1
  ee-allegro-hand        allegro-hand       died_before_sample  0            gzserver, move_group,
                                                                              spawn_entity x2, sh x4

The two failing values exit rc 1 within seconds. `ros2 launch` does not stop the
children it had already started: at the sample instant they are alive and
reparented to pid 1.


Files per run
-------------

  meta.txt                  machine-readable result (fields below)
  launch.log                full launch output, including shutdown
  launch.pre-shutdown.log   launch output up to our own SIGINT (the run itself)
  controllers.txt           `ros2 control list_controllers` at sample time
  hw_interfaces.txt         `ros2 control list_hardware_interfaces`
  graph.txt                 `ros2 node list` / topic list at sample time
  urdf.txt                  `ros2 param get /robot_state_publisher robot_description`
                            (80 links / 79 joints with the gripper, 56 / 55 without)
  tf_arm7.txt               `tf2_echo base_footprint arm_right_7_link` — identical
                            translation in both working configurations
  tf_gripper.txt            `tf2_echo base_footprint gripper_right_grasping_link` —
                            resolves with the gripper, "frame does not exist" without


meta.txt fields
---------------

  exited_rc            exit code of `ros2 launch`
  alive_at_sample      was the launch still running when we sampled
  sampling             "skipped_launch_dead" when the launch was already gone
  verdict              survived_window | died_before_sample | survived_but_needed_sigkill
                       | exited_rc_<n>
  controllers_active   count of active controllers at sample time
  errors_pre_shutdown  `[ERROR]`-tagged lines before our SIGINT
  deaths_pre_shutdown  "process has died" lines before our SIGINT
  orphans_at_sample    processes with ppid 1, sampled with `ps` AFTER the launch
                       had exited (this is the field that matters for the two
                       failing values)
  forced_kill          whether SIGKILL was needed
  shutdown_lines       lines produced during teardown

Health accounting is split at our own SIGINT on purpose: PAL's launches print
benign `[ERROR]` lines at startup (40 "not known to the URDF" lines per run,
which are not `[ERROR]`-tagged at all) and one "Interrupted while waiting for
the service. Exiting." at shutdown. A `grep -c ERROR` therefore reports false
failures on a healthy run. The checks assert on controller / TF / URDF state.

Note on the failure modes: `gzserver` and the spawners are alive at the sample
instant, roughly 40 s after launch (the failing runs were given a 40 s window;
the working ones 110 s). `move_group` terminates on its own shortly after.


Exact failure strings
---------------------

  allegro-hand:
    [ERROR] [launch]: Caught exception in launch (see debug for traceback):
    "package 'allegro_hand_controller_configuration' not found,
    searching: ['/opt/ros/humble']"

  custom:
    [ERROR] [launch]: Caught exception in launch (see debug for traceback):
    No such file or directory: /opt/ros/humble/share/pal_sea_arm_moveit_config/
    config/srdf/end_effectors/custom.srdf.xacro


Reproduce
---------

  ./test-ee.sh <end_effector_value> <tag> [uptime_seconds] [ros_domain_id]

Runs from the host and re-execs itself inside a throwaway `--rm` container with
this directory mounted, so no setup is required. Passes the same launch command
as above, holds the stack up for `uptime`, samples nodes / topics / controllers /
hardware interfaces / robot_description / TF, then sends SIGINT and waits.
`IMAGE=<tag>` overrides the image.
