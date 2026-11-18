# Design — how a live end-effector swap is ordered

**Date:** 18 Nov 2026 · **Owner:** Adil · **Status:** design, for review before N.4's code
**Answers:** ledger O.2 · **Depends on:** `FINDING-transaction-ordering.md` (measured, 18 Nov),
`../pal-findings/TIMING-swap-vs-relaunch.md` (measured, 16 Nov), `G0-ANSWER-2026-10-28.md`
**Subject:** the eight-slot PAL Plan (`tiago-plan build --set pal-gripper|pal-noee`) and what each
changed slot's child must wait for.

## Verdict

The engine gives us a **simultaneous start wave** and no sequencing, ever. Everything the swap needs in
order must therefore be a **wait inside the child**, declared in that slot's configuration. Two
consequences decide the rest of this document: a failed predicate is discovered **after** the transaction
has committed (so the abort is an explicit `RequestRollback`, not a refusal), and the deadline of every
wait is **seconds**, because one measured apply took 4.1 s on this host and one measured spawner never
finished at all.

## What the engine actually does (measured, and why it cannot help)

`FINDING-transaction-ordering.md`, 8 runs on the fork resident:

| property | measured |
| --- | --- |
| retiring child gone before the incoming one exists | **yes, 8/8** (`+3.3…+4.6 ms`, `+23.6…+25.2 ms`) |
| all incoming children fork together | **yes**: start wave `0.0–0.1 ms` |
| fork order | the Plan's slot order (`composition.rs:1620-1629`) |
| apply-plan, request→answer | `55–77 ms`; one run `4087 ms` |

So a transaction is, for the eight-slot Plan:

```text
        QUIESCING                        ACTIVATING           COMMITTING   RETIRING
  ┌──────────────────────────────┐  ┌──────────────────────┐  ┌────────┐  ┌────────┐
  │ prepare_quiesce on every     │  │ create() + activate()│  │ publish│  │destroy │
  │ affected slot: its child is  │  │ for every affected   │  │        │  │ the old│
  │ SIGTERM'd, deadline-killed   │  │ slot — a WAVE, all   │  │        │  │instances│
  │ if needed, and REAPED        │  │ within ~0.1 ms       │  │        │  │        │
  └──────────────────────────────┘  └──────────────────────┘  └────────┘  └────────┘
         6 children stop                  6 children start, in no order at all
```

Nothing consults a lifecycle edge on this path: `bring_up_incoming` iterates the changed slots and calls
each module, and the Plan's `lifecycle_edges` are read only by the **drain** barrier
(`composition.rs:1427-1512`, `gating_edges`), never by the creates. An edge in the Plan can order a
*stop*; it cannot order a *start*. That is the whole reason this design exists, and the reason the
alternative — "express the ordering in the Plan" — is not available.

## The chain the swap actually needs (measured by the shell rehearsal)

`../pal-findings/test-swap.sh` performed the swap by hand in this order, and its stamps say every arrow
is real:

```text
  gz            (never touched: its configuration is identical in both Plans, so the closure skips it)
   └─ rsp(new)                publishes /robot_description for the target end effector
       └─ model-swap          /delete_entity, then spawn from /robot_description
           └─ spawners        load the 7 (gripper) or 5 (no-EE) controllers
               ├─ gs1, gs2    the grasper services (gripper Plan only; inert otherwise)
               └─ mg, pm2     move_group and play_motion2 for the target end effector
```

Measured cost per link, on the log clock, since the stop (min-of-N, `tswap-c`):

| link | measured | of which real work |
| --- | --- | --- |
| stop the affected set | 5.0 s | ~0 (the rehearsal's four fixed `sleep`s) |
| `/delete_entity` + world query | 11.7 s | ~0 (two `ros2 service call` CLI startups) |
| `rsp` up | 5.0 s | ~0 (a fixed 5 s wait) |
| spawn from `/robot_description` | **1.5 s** | 1.5 s |
| controller spawners | **2.1 s** (reverse direction bimodal 2.4–12.2 s) | 2.1 s |
| `move_group` + `play_motion2` → after-state | **2.0 s** | 2.0 s |

So the sequence is real and the wall-clock is mostly the rehearsal's CLI and waits. Cake removes the CLI
cost (in-process service calls, one per helper), not the dependencies.

## The predicate table

Every row is **inside the slot's child**, configured by the slot's own environment, and waits on a
condition that can be checked without knowing which other slot exists — so an unchanged slot's
configuration does not depend on a changed one.

| slot | child | waits for | deadline | on timeout |
| --- | --- | --- | --- | --- |
| `gz` | `pal_gazebo_worlds/pal_gazebo.launch.py` (gazebo only) | nothing — it is the root | — | n/a |
| `rsp` | `robot_state_publisher.launch.py end_effector_*:=<V>` | nothing — it is the first provider | — | n/a |
| `model-swap` | `model_swap.py` | `/robot_description` carries `EE_MARKER` **and** the `/delete_entity` service exists (i.e. gazebo is up) | 150 s, one overall deadline | exit 10, `verdict=description-not-ready` / `verdict=gazebo-not-ready` |
| `spawners` | `spawner_step.py` | `model-swap`'s verdict is `ok` | 180 s to see it, then 90 s for the controllers | exit 11, `verdict=model-not-ready` |
| `gs1`, `gs2` | **gate** → `pal_pro_gripper_wrapper.launch.py side:=right` (resp. `left`), or `/bin/sleep` on the no-EE Plan | `spawners.verdict=ok` (gripper only) | 300 s (the chain's budget) | exit 12 |
| `mg` | **gate** → `move_group.launch.py …<V>` | `spawners.verdict=ok` | 300 s (the chain's budget) | exit 13 |
| `pm2` | **gate** → `tiago_pro_play_motion2.launch.py …<V>` | `spawners.verdict=ok` | 300 s (the chain's budget) | exit 14 |

**The deadlines are one arithmetic, not four preferences.** A consumer's deadline has to exceed
its producer's whole budget, or the chain fails through no one's fault and the record blames the
wrong step. So `model-swap 150 ≤ spawners (180 + 90 = 270) < gate 300`, and `tests/pal.rs`
(`every_consumer_outwaits_its_producer`) checks the arithmetic rather than trusting it. This
was the sixth thing the stress pass found: `model-swap` had three separate budgets whose worst
case was 390 s while its consumer waited 90 s.

### The gate, and why the wait is a process in front of the launch

`mg`, `pm2`, `gs1` and `gs2` are **PAL's own launch files**. PAL's launch has no idea a
swap is happening and cannot wait for a file of ours, so the predicate cannot live
"inside the child" for them — the child is somebody else's program. The wait is
therefore a process in front of the launch:

```text
module child ─► ros-env.sh ─► python3 gated_launch.py -- ros2 launch <PAL's launch>
                 (the env)    │ waits for spawners:ok (freshness-checked)
                              │ ok      ─► exec ─► the process IS PAL's launch
                              │ timeout ─► verdict fail verdict-timeout, exit 13
```

Two properties make it acceptable rather than an extra layer: it `exec`s (so nothing
survives as a third process between the module and PAL), and it publishes a verdict
only when it **refuses**. A gate that published `ok` would be claiming something about
a node it no longer supervises.

This is the correction a stress pass forced on the first version of this table, which
had the consumers "waiting" as if their child could.

### The spawners step runs PAL's own launch, and kills it at readiness

A driver that ran seven `controller_manager/spawner` executables itself would have to
name each controller's parameter file — the one fact in this area PAL already owns
(`generate_load_controller_launch_description(controller_name, controller_params_file)`,
`tiago_pro_controller_configuration/launch/default_controllers.launch.py:77-120`). So
`spawner_step.py` starts **PAL's launch**, counts the readiness line it prints, and ends
the step itself:

```text
 wait for spawners.verdict=model-swap:ok  (90 s)
 └─ ros2 launch tiago_pro_controller_configuration default_controllers.launch.py …<V>
     tail its output for "Configured and activated"  ── count == EXPECTED_ACTIVATIONS → ok
        └─ SIGTERM the launch tree (it never exits on its own: its twist_relay respawns
           forever), write spawners.verdict=ok, exit 0
     └─ PER_CONTROLLER_DEADLINE_S=45 with the count short → name EXPECTED_CONTROLLERS
        minus seen, write spawners.verdict=fail <controller>, exit non-zero
```

Two reasons this is the launch and not hand-rolled spawners: the parameter files stay
PAL's, and the readiness signal is **the same line the relaunch baseline reads**
(`TIMING-swap-vs-relaunch.md`), so criterion 4's two sides keep one instrument. The
launch's habit of never exiting is what turns "step" into "deadline", which is exactly
what `rswap-2` asked for.

Per-controller deadline inside `spawner_step.py`: **45 s**, total **180 s**. That number is chosen from
evidence, not taste: the good runs activate 7/7 in 2.1 s, the reverse direction was measured bimodal at
2.4–12.2 s, and the failure mode is a spawner that **sits at `waiting for service
/controller_manager/list_controllers` indefinitely** — 213 s in one observation, and 2 of 8 swap attempts
on 16 Nov (`runs/rswap-2`). A per-controller deadline turns that silence into a named failure.

### Why a file, and not a ROS poll

`spawners.verdict` is a line-oriented file in the demo's deployment directory: `ok` or
`fail <controller> <reason>`. The alternative — each consumer polling `ros2 control list_controllers` —
was measured to be the wrong instrument twice over: the rehearsal's 2 s poll put a fresh DDS participant
into the window while `controller_manager` was being recreated, and the same stall then happened without
any polling (`TIMING-swap-vs-relaunch.md`), so a poll buys risk without buying the signal. Two files also
make the failure **nameable** (criterion 3): the file says which controller, the record says which file.

Stated plainly, because it is the one inelegance: **this is a hand-rolled DAG across three helper
processes, not a Cake mechanism.** Cake gives a simultaneous wave and honest per-slot state; the helpers
give the order. Descriptor provisions (`N.7`) will make the *closure* derive the affected set from
declarations, which is what the roadmap actually promises — they do not and cannot sequence a start,
because `bring_up_incoming` never reads them.

## What the stress pass found (18 Nov, before any container time)

The helpers were written and then attacked on the host with fake ROS (`tests/test_helpers.py`,
5 cases, no container). Four of the five findings are design holes; the fifth was a bug.

| # | what was wrong | what it would have looked like in the container | fix |
| --- | --- | --- | --- |
| **S1** | the previous swap's verdict file is still on disk when the next one starts, and all children fork in one wave | `move_group` starts against a world about to be replaced — flaky, not reproducible, blamed on ROS | a reader only accepts a verdict written **after it started** (`VerdictReader`, `STALE_TOLERANCE_S = 0.5`) |
| **S2** | the consumers' children are PAL's launches, which cannot wait | the table promised a wait nothing implemented | `gated_launch.py` in front of four slots, `exec`ing PAL's launch |
| **S3** | the step's own child (PAL's controller launch) is a *new process group*; SIGTERM to the step alone leaves it running | the next generation fights ghosts of the last one; the module SIGKILLs the step and the tree is orphaned | `start_new_session=True` + `killpg` at teardown, and a `STOP_POLL_S` slice in the read loop |
| **S4** | the readiness line's controller name is wrapped in ANSI colour (`spawner.py:272-278`) | a set comparison that never matches, read as "the controllers never came" | `contract.strip_ansi` + names parsed, not counted |
| **S5** | *(a bug)* the step only re-checked its stop flag when a read returned, i.e. after up to `PER_CONTROLLER_DEADLINE_S` | the module's 20 s terminate deadline passes, SIGKILL, orphaned launch tree | read in `STOP_POLL_S = 0.2` slices |
| **S6** | `model-swap` carried three separate deadlines (worst case 390 s) while its consumer waited 90 s | the chain fails through no one's fault, and the record names the wrong step | one overall deadline per step, consumer budgets derived from producer budgets, and the arithmetic asserted |

S5 was found by the suite, not by reading: the `teardown` case hung for its full 30 s timeout
on the first run. That is the argument for the suite existing — the failure it prevents looks
like "the swap worked but a node is missing" and would have been chased in the container.

## Where a failed predicate lands

**After the commit.** A child that exits — successfully or not — is an *event*, not a phase: the module
reports HEALTHY on any spawn (`lekiwi-supervisor/capsule/src/supervisor.rs::recompute_health`), and no
transaction phase polls a child's verdict. So the transaction that recreates six slots returns
`COMPLETED` before `model-swap` has even finished waiting.

The abort is therefore explicit and belongs to the demo driver (`demo-b/run-swap.sh`, N.4/N.6):

```text
  ApplyPlan B ──► COMPLETED            the closure did its job; the children are now racing the clock
     │
     ├─ every helper's verdict file says ok, and the driver's own health predicate passes
     │        └─► keep it; export the record (criterion 5)
     │
     └─ any helper exits non-zero, or the health predicate fails
              └─► RequestRollback (op 110) ──► GetActivePlan shows Plan A again
                       └─► record.jsonl names the failed check and the reverted generation (criterion 3)
```

That ordering is a property of the engine and is worth stating in the demo's own words: **a swap can
commit and still be wrong**, and criterion 3 is precisely about proving we can tell.

## What this puts into the slot table (the O.3 payload)

All of it is **configuration**, so changing a predicate or a deadline changes the Plan's digest and shows
up in `tiago-plan diff` — which is what makes the ordering reviewable rather than hidden in a script.

| slot | configuration added (env, therefore part of the digest) |
| --- | --- |
| *(all slots)* | `PATH`, `HOME`, and the wrapper as `argv[0]` (D4) |
| `gz` | `WORLD` is in argv; `GAZEBO_MODEL_PATH` in env |
| `model-swap` | `TARGET_EE`, `EE_MARKER`, `EE_MARKER_PRESENT=0` or `1`, `ENTITY=tiago-pro`, `VERDICT_DIR`, `WAIT_DEADLINE_S=150` |
| `spawners` | `TARGET_EE`, `EXPECTED_ACTIVATIONS`, `EXPECTED_CONTROLLERS=<comma list>`, `VERDICT_DIR`, `WAIT_VERDICT=model-swap`, `WAIT_DEADLINE_S=180`, `PER_CONTROLLER_DEADLINE_S=45`, `TOTAL_DEADLINE_S=90` |
| `gs1`,`gs2` | `SIDE=right` (resp. `left`), `SLOT`, `VERDICT_DIR`, `WAIT_VERDICT=spawners`, `WAIT_DEADLINE_S=300` — gripper Plan only |
| `mg`,`pm2` | `SLOT`, `TARGET_EE`, `VERDICT_DIR`, `WAIT_VERDICT=spawners`, `WAIT_DEADLINE_S=300` |

`VERDICT_DIR` is a directory beside the store in the deployment, so it is deployment-local
the way `working_directory` already is — both Plans of one swap are built into one root, and
the demo says so rather than deriving a path at run time (a module has no import for that).
| `gz` | `WORLD=empty`, `GAZEBO_MODEL_PATH=<the six description shares>` |

The expected controller sets, measured in `runs/*/after/controllers.txt`:

- **gripper (7):** `joint_state_broadcaster`, `torso_controller`, `head_controller`,
  `arm_left_controller`, `arm_right_controller`, `gripper_left_controller`, `gripper_right_controller`
- **no-EE (5):** the same without the two `gripper_*` controllers

## Four defects this design found in the slot table as it stands

None of these is a Cake problem; all three would waste a container run, so they belong here rather than in
N.4's log. All four are fixed in `src/pal.rs` and pinned by `tests/pal.rs`.

**D1 — the `gz` slot is the whole aggregate launch.** `pal_set` names
`tiago_pro_gazebo tiago_pro_gazebo.launch.py`, which unconditionally includes `robot_state_publisher`,
`robot_spawn` and `tiago_pro_bringup` (which starts the controller spawners) in addition to gazebo
(`tiago_pro_simulation/tiago_pro_gazebo/launch/tiago_pro_gazebo.launch.py:209-250`). With the separate
`rsp`/`spawners` slots that is **two `robot_state_publisher`s from the first second**. The `gz` slot must be
gazebo only: `pal_gazebo_worlds/pal_gazebo.launch.py world_name:=empty gzclient:=False gazebo_version:=classic`,
with `GAZEBO_MODEL_PATH` composed from the description shares in its environment exactly as the aggregate
does (`SetEnvironmentVariable(GAZEBO_MODEL_PATH, model_path)`, same file). Verified in the image:
`/opt/ros/humble/share/pal_gazebo_worlds/launch/pal_gazebo.launch.py` starts `gzserver` (+ optional
`gzclient`) and nothing else.

**D2 — `gs1`/`gs2` name a package that does not exist.** The current argv is
`ros2 run gripper_grasper_srv gripper_grasper_srv`; the executable lives in `pal_pro_gripper_wrapper`, and
the node takes a `side` (`/opt/ros/humble/lib/pal_pro_gripper_wrapper/gripper_grasper_srv`, started by
`pal_pro_gripper_wrapper.launch.py`, which renames `EE_SIDE_PREFIX` to `gripper_right`/`gripper_left`). As
written the two slots would fail `exec` at every start.

**D3 — "has a grasper" is tested by substring.** `pal_set` decides with
`ee.contains("end-effector")`, which is true for `"no-end-effector"` and false for `"gripper"` — right for
these two values by coincidence of spelling. It becomes an explicit `has_gripper: bool` on the slot set,
so a third value cannot silently get the wrong plan.

**D4 — the ROS slots declare no environment, so every one of them would die.** The supervisor
`execve`s its child with exactly the configuration's environment and inherits nothing
(`lekiwi-supervisor/src/demo.rs::CHILD_ENVIRONMENT`, verbatim: "the module passes the bytes of its own
configuration copy to `execve(2)` and inherits nothing"). `pal_set` declared `env: vec![]`. `ros2` would
start — its shebang is absolute — and fail to import `ament_index_python`, because `PYTHONPATH`,
`AMENT_PREFIX_PATH` and `LD_LIBRARY_PATH` only ever came from the container's shell (`/pal_entrypoint.sh`
sources `/opt/ros/humble/setup.bash` and then `exec`s). With `restart_bound = 3` that is three identical
deaths and a fault, on all six ROS slots, at start. Fix: a deployed wrapper
(`child/ros-env.sh`, written by the builder like the stub child) that sources PAL's own setup and
`exec`s the command, with `PATH` and `HOME` as the only inherited facts; every slot's `argv[0]` becomes
the wrapper. **This one would have failed the first container run outright**, and it is not visible in
any Plan's manifest.

## What this does not settle

- **The 4.1 s apply stall** (`FINDING-transaction-ordering.md`) is unexplained. It is why deadlines are in
  seconds; it is not a reason to add retries.
- **`move_group.launch.py`'s own readiness** is unmeasured — it may come up before the controllers are
  loaded even with the verdict file satisfied. The demo's health predicate (`probe-plan-check.py`'s
  `compute_ik`/plan on `arm_right`) is the thing that catches it, not the predicate table.
- **`[unverified]`** everything here that has not run in the container: the three helpers do not exist yet
  (N.5 and the `model-swap` helper), and the gz slot's gazebo-only shape has been read out of the image but
  never launched as a slot.

## What it changes in the plan

**O.3 is done** (18 Nov): the table lives in `demo-b/cake/src/pal.rs` rather than in `tiago-plan`, so it
can be asserted; `demo-b/cake/tests/pal.rs` pins D1–D4, S2 and the env table (8 tests);
`tiago-plan diff --a <pal-gripper> --b <pal-noee>` still answers `unchanged gz` / `changed gs1 gs2 mg
model-swap pm2 rsp spawners`.

**N.5 is written** (18 Nov): `demo-b/spawner_step.py`, `demo-b/model_swap.py` and
`demo-b/gated_launch.py`, over the shared contract in `demo-b/helpers/contract.py`, with the host suite
`demo-b/tests/test_helpers.py` (5 cases, no ROS) covering ordering, staleness, the named deadline,
nested teardown and atomic writes, and `demo-b/cake/tests/pal.rs` (9 tests) covering the table and the
deadline arithmetic. `cargo test --offline` 9/9 in each of the crate's two suites. What is **not**
covered: every ROS call inside `model_swap.py`'s ROS backend — that needs the container (O.4).

N.4's driver inherits the "commit-then-verify-then-maybe-roll-back" shape and the exit codes 10–14.
