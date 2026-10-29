# EMAIL draft — PAL Robotics

**Subject:** TIAGo Pro public sim — end-effector findings (2 min read)

---

Hi Thomas,

Short summary of our Phase 0 checks against `public-simulation-humble-public`. The runs are attached — four runs, an index in `runs/README.txt`, and the probe script `./test-ee.sh`, so any number below can be reproduced in a stock container in about 40 seconds.

### What the image does

- The launch interface offers four end effectors; the public image runs two — `pal-pro-gripper` and `no-end-effector`. `custom` and `allegro-hand` both abort at launch.
- `allegro-hand` is not a missing-files problem. The hand model is public (Wonik's ROS 2 stack), but PAL's `allegro_hand_description`, `_controller_configuration` and `_system` are alum-only — we found them in no public channel (apt, rosdistro, PAL GitHub, Docker Hub). And even with those packages there is no simulation path: the URDF declares a real-hardware CAN plugin, and the Allegro controller launch is used only when `use_sim_time` is false.
- What does ship is everything *around* it — the SRDFs, the adapter meshes, the generated planner and controller configs. The contract is fully specified; the implementation isn't. Half the stack supports an end effector the other half cannot admit, and the menu has no way to know.
- A bad value does not fail cleanly. Gazebo and the spawners start before the controller check runs, so `ros2 launch` exits and leaves `gzserver`, `move_group` and the spawner wrappers orphaned — nothing stops, nothing records. Worth stressing: this is a supported value in the menu, not an injected fault.
- The swap itself is small and countable: two gripper controllers, the description, MoveIt, 24 TF frames. That is good news for a timed demo.
- On "one parameter in ten packages": the value is re-decided in ~10 packages, and three declarations of the legal list cannot see each other (the YAML `choices`, the config generator, the `package.xml` conditions). The changelog shows the pattern — five `tiago_pro_gazebo` releases in two weeks to keep one end effector out of the public image.

### Two small bugs, in passing

- `navigation_public_sim.launch.py` still fails with `navigation:=True is_public_sim:=True` — already reported as [pal-robotics/tiago_pro_simulation#5](https://github.com/pal-robotics/tiago_pro_simulation/issues/5); the fix is merged upstream, so it needs a rebuilt image rather than a patch.
- `tiago_pro_mujoco.launch.py` passes the wrist models to the wrong sides.

### The ask

- Is there a supported route to the three alum Allegro packages for a public-sim image?
- If not, we treat `allegro-hand` as intentionally real-robot-only and build the demo around `pal-pro-gripper` ↔ `no-end-effector`.

Best,
Adil
