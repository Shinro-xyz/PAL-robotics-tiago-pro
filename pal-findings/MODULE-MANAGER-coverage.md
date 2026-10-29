# PAL Module Manager — what it covers

**Date:** 29 Oct 2026 · **Owner:** Adil · **Status:** Phase 1 evidence for action **#8b**
**Answers:** roadmap open question *"Can Module Manager restart only those processes today? If yes, what
exactly do we add?"* and the risk row *"Module Manager already restarts exactly the affected modules."*

**Verdict in one line.** Module Manager covers the **mechanics** of a swap — stop/start a named list of
modules, per-module process state, dependency-ordered start, graceful stop with timeout, per-module logs.
It covers none of the **semantics**: it cannot *derive* the affected set, *refuse* a bad target before
anything starts, *judge* whether the swap worked, *undo* it, or *record* it. It also does not own the
end-effector value: that lives in `robot_info`, and changing it is documented as restart-the-manager,
then (Allegro) reboot the robot.

---

## 0. How this was established

| Method | What was read | Result |
| --- | --- | --- |
| Documentation sweep | **112 pages** of `docs.pal-robotics.com/sdk-dev`: all 17 `/module_manager_node/*` service pages, all 65 `modules/*` pages, all 25 `management/*` pages, the end-effector swap pages, the controller-swap page, `/change_controllers`, `/set_configuration` | full capability surface, quoted below |
| Keyword sweep of 111 of those pages | `transaction`, `rollback`, `audit`, `atomic`, `health`, `auto-restart`, `supervis`, `retry` | **0 hits** (the only `verif*` hits are networking troubleshooting) |
| Container inspection | `palrobotics/public-simulation-humble-public` (`sha256:aa5929b4…91d1715`) | **no** `pal` CLI, **no** `/opt/pal`, **no** `pal_module_manager` / `pal_module_srvs` debs, **no** module YAML, **no** systemd unit |
| Module definitions | public repos `tiago_pro_robot`, `pal_sea_arm`, `pal_sea_arm_moveit_config` | 11 module YAMLs; 9 of them consume `@end_effector@`; 14 substitution sites |
| Cake side of §3b | `shinro-cake`: Cake Specification v1.1, `crates/{cake-capsule,cake-loader,cake-admission,cake-runtime}`, `docs/{signature-policy,event-code-registry,gate1-encoding-decisions}.md` | every Cake cell in §3b carries a file path |
| Already-measured process set | `runs/ee-pal-pro-gripper/` (Phase 0) | the sim launch's long-lived processes: `gzserver`, `move_group`, `play_motion2`, `twist_mux`, `twist_marker`, `joystick_relay`, `add_analyzer`, `robot_state_publisher`, 2 × `gripper_grasper` services, plus one-shot spawners |

Because the manager is **not in the public image and not open source**, everything below is documented
behaviour plus the module files PAL publishes — not a black-box probe. Where a claim would need the real
robot, it is flagged **[unverified]**.

---

## 1. What it is

`pal_module_manager` is PAL OS's boot/application supervisor on the real robot: a systemd service that
loads YAML *modules* (one execution unit each: `run` / `launch` / `exec`), a *module set* (what starts at
boot) and optional *virtual groups* (named lists you can start/stop/restart as one unit). It resolves
`@robot_info@` placeholders at runtime from the values kept by the `robot_info_publisher` node.

The module files are ordinary ROS package content, registered from `CMakeLists.txt`:

```cmake
pal_register_modules(module/20_play_motion2.yaml)      # TIAGo Pro: 7 files
pal_register_module_sets(module/custom_module_set.yaml)
pal_register_virtual_groups(module/my_group.yaml)
```

`tiago_pro_robot/tiago_pro_bringup/module/20_play_motion2.yaml` (verbatim):

```yaml
play_motion2:
  launch: "tiago_pro_bringup tiago_pro_play_motion2.launch.py
           arm_type_left:=@arm_type_left@  arm_type_right:=@arm_type_right@
           end_effector_right:=@end_effector_right@  end_effector_left:=@end_effector_left@
           wrist_model_right:=@wrist_model_right@ … has_teleop_arms:=@has_teleop_arms@"
```

---

## 2. Capability inventory (what is actually covered)

| Capability | Evidence (PAL docs) | Note for us |
| --- | --- | --- |
| Three execution kinds | `run` (≈`ros2 run`), `launch` (≈`ros2 launch`), `exec` (shell) | a *module* is a process tree, not a process |
| Seven process states | LOADED, WAITING, RUNNING, FINISHED, TERMINATED, KILLED, **CRASHED** | lifecycle state, **not** swap-success state |
| Dependency-ordered start | `after:` (start once named modules are RUNNING), `waits:` (once they FINISHED), `dependencies:` (once diagnostics are OK/WARN) | ordering is **hand-declared per module**, not derived |
| Expected-finish flag | `finishes: True` (one-shot modules) | used by controller spawners |
| Graceful stop | SIGTERM, then SIGKILL after `termination_timeout` (default 5 s); KILLED state if it fights | the stop half of a transaction exists |
| Start/stop a **named list** | `pal module start / stop / restart <m1> <m2> … [--force]`; services `start_modules` / `stop_modules` | per-call, sequential; `--force` ignores the declared edges |
| Group management | `pal virtual_group start / stop / restart <group>`; services `start_virtual_group` / `stop_virtual_group` | a group is a **hand-written list**; no virtual group for end effectors exists in the public repos (0 files) |
| Runtime reload of module definitions | `configure_module_manager`: *"Reloads modules without restarting the module manager"* | reloads **module YAML**, not the `robot_info` values already substituted **[unverified]** |
| Boot enable/disable | `pal module enable / disable`, WebUI autostart flag | persists into the next manager start |
| Observability | per-module log file + `pal module log <m> cat`, journald, WebUI counts per state, `get_module_info` (name, status, log path, dependencies, defining files) | **per module**, no cross-module record |
| Diagnostics gating | `dependencies: ["Hardware/Controller Manager/Hardware Components Activity"]` — real example in `tiago_pro_controller_configuration/module/20_default_controllers.yaml` | the only "check" facility: a **pre-start** wait on `diagnostics_aggregator`, per module |
| No transaction / rollback / audit | 0 hits for all four words across 111 swept pages; no `restart_modules` service exists (restart is CLI stop+start) | the gap the demo fills |

**Nothing in the docs describes:** a commit point, a compensating action, a health assertion evaluated
*after* a set is up, auto-restart on `CRASHED`, or any record that a change happened. `CRASHED` is
terminal and merely displayed.

---

## 3. Coverage against Demo B

Demo B's requirements come from the five candidate success criteria plus the "derive the set" premise.

| # | Demo B requirement | Module Manager | Why |
| --- | --- | --- | --- |
| R0 | **Derive** the affected set from one declaration | ❌ **absent** | Edges are hand-declared per module (`after`/`waits`/`dependencies`); no module or group says "these 6 are the end-effector set". The EE value is *re-declared* in each module's launch string (14 sites) and again inside each launch file (394 `end_effector` hits across 47 files) |
| R1 | Unaffected processes keep their PIDs (criterion 1) | ✅ **covered, trivially** | One process tree per module; stopping `move_group` cannot touch `twist_mux`. *This is not a differentiator — do not lead with it* |
| R2 | After commit the new EE works: controllers active, links in TF, MoveIt plans (criterion 2) | ❌ **absent** | No success predicate beyond "the launch process is still alive". `dependencies:` is evaluated **before** start, against pre-existing diagnostics |
| R3 | Injected fault → automatic rollback, old EE works, failed check named (criterion 3) | ❌ **absent** | A failing module lands in `CRASHED` and stays there; nothing restores the previous value, nothing names the check; no auto-restart is documented |
| R4 | Time to MoveIt-ready vs a full relaunch (criterion 4) | ⚠️ **partial** | Restarting a module *list* is far cheaper than a relaunch — but that is not what PAL documents for an EE change (see §4), so the honest baseline is the documented procedure, not a module restart |
| R5 | The record exports as one file PAL can read (criterion 5) | ❌ **absent** | Logs are per module and per process; no who/what/checked/outcome artefact |
| R6 | Atomic over the set: either the whole new EE is up, or the old one is | ❌ **absent** | `start_modules`/`stop_modules` are independent calls; a failure between them leaves exactly the half-built robot we measured in Phase 0 (`ee-allegro-hand`: `gzserver`, `move_group`, `spawn_entity` ×2, `sh` spawner wrappers orphaned) |

**Score: 1 covered, 1 partial, 5 absent.** The roadmap's biggest risk is half-real: PAL *can* restart a
hand-named list of modules today, and that part is not worth demoing. The pitch has to sit on R0 + R2/R3/R5.

---

## 3b. Cake properties vs Module Manager, side by side

Both columns are sourced: the Cake column from `shinro-cake` (Spec v1.1 + code + docs, paths given), the
Module Manager column from PAL's own documentation pages (paths relative to
`https://docs.pal-robotics.com/sdk-dev/`) and the module YAMLs PAL publishes. No black-box inference
except where marked.

| Cake property | Cake — mechanism and source | PAL Module Manager — what the docs actually say | Gap |
| --- | --- | --- | --- |
| **Admission before run** | Spec v1.1 §12.4: nine deterministic resolution rules, each a typed refusal with a stable label — `plan-target-profile-mismatch`, `plan-capsule-not-in-store`, `plan-ambiguous-provider-selection`, … (`crates/cake-runtime/src/deployment.rs`; transcription `fixtures/gate1/plans/spec-12-4-rules.txt`) | `dependencies:` waits for **pre-existing** diagnostics to be OK/WARN *before* a module starts (`management/application-management.html`); the module format has no target profile and no notion of a required artifact set; and composition admits children then fails (our Phase 0 measurement: `gzserver` up, then the EE resolution raises) | nothing refuses a target **by name** before anything starts — the order is inverted |
| **Content identity + signature** | Capsule section `CAP_SIGNATURE` 0x1004 (`crates/cake-capsule/src/container.rs:80`); signature is over `artifact_sha256` with the signature section and its table entry excluded, per CAKE-ART-002; policy `allow / warn / require` (`crates/cake-admission/src/signature_policy.rs`, `docs/signature-policy.md`) | a module is `run` / `launch` / `exec` plus a launch string; the format carries **no digest, no signature, no key**. APT may sign *package delivery*, but nothing attests the thing being swapped — the target is a string in `robot_info` (`management/application-management.html`, `modules/*`) | nothing binds "the gripper we swapped in" to bytes anyone signed |
| **Sealed load** | Spec §10.4 sealed memfd loader (FR-017): `crates/cake-loader/src/seal.rs`, the crate's only `unsafe` (`memfd_create`, `fcntl`); load refusals classified in `crates/cake-runtime/src/module.rs` | processes are `ros2 launch` from files on disk under `/opt/pal/$PAL_DISTRO` or `/home/pal/deployed_ws`, re-read at every start (`management/application-management.html`, `management/startup-apps.html`); nothing prevents a file changing between check and start | no TOCTOU-safe image; the artifact is whatever is on disk at start time |
| **Update unit: transaction + rollback** | CAKE-UPD-008 / Spec §13.4: rollback "MUST be implemented as a new ordinary transaction selecting a previously admitted Plan/capsule/configuration set", running "the same validation, resource, lifecycle, journal and physical-recovery rules as any forward update"; event `EVT_TXN_ROLLBACK_COMMITTED` 0x03000011 (`docs/event-code-registry.md`, `docs/gate1-encoding-decisions.md`) | 17 `/module_manager_node/*` services, of which `start_modules` and `stop_modules` are **independent calls** — there is no `restart_modules`; `pal module restart` is a CLI stop+start; `CRASHED` is terminal and merely displayed, no auto-restart documented (`management/application-management.html`, `services/module_manager_node-*`) | no commit point, no compensating action; a failure mid-list leaves the half-built robot we measured |
| **Derivation of the set** | Plan bindings and lifecycle edges derived from descriptor contracts — `[[provides]]` / `[[requires]]` (`crates/cake-runtime/src/provisions.rs`, `bindings.rs`, `docs/gate1-encoding-decisions.md`) | per-module hand-declared `after` / `waits` / `dependencies`; **no virtual group for end effectors** in the public repos (0 files); the EE value is re-declared in 9 module YAMLs (14 sites) and again in 47 files / 394 refs behind them | the set is named by a human each time; nothing computes it from the declaration |
| **Record** | transaction/epoch journal + gate evidence files + machine-readable event codes (`docs/event-code-registry.md`, `docs/lekiwi-demo-record.md`) | per-module log file + journald + WebUI state counts; `get_module_info` returns one module's status/log path/dependencies — there is no cross-module record (`management/application-management.html`, `management/web-user-interface.html`); 0 hits for `audit` / `transaction` / `record` across 111 pages | no "what was swapped, what was checked, what happened" artefact |
| **Hot swap on a live system** | one supervised unit replaced with the rest up, mission resuming (roadmap starting-point table: LeKiwi's Pi, 7 Oct) | warm restart of a module list; the documented EE change is `robot_info` edit → **manager restart → full reboot** (Allegro: EtherCAT bus topology); `gzserver` is never a module (simulation is outside PAL OS modules) | no live swap of the description/SRDF layer, and no rollback if it fails |

**Reading the table.** Module Manager genuinely owns the *mechanics inside* row 4 (start/stop a named list,
SIGTERM→5 s→SIGKILL) and part of row 6 (per-module logs). The other five rows have no counterpart: not
weaker, absent. That is the whole honest claim — and it is what the four-line delta in §6 maps onto.

---

## 4. The end-effector surface it already centralizes — and where it stops

The module layer is a **partial** centralization, and this is the honest framing of Thomas's
"le paramètre est dans 10 paquets":

```text
   robot_info  (end_effector_left/right)              ← 1 declaration, but on the robot
        │  @…@ substitution at module start
        ▼
   11 module YAMLs  ── 9 consume @end_effector@ (14 sites)     ← already one place per module
        │  launch string
        ▼
   launch files ── 394 end_effector references in 47 files    ← re-decided per package
        │
        ├─ tiago_pro_description      → URDF links/joints (80/79 → 56/55)
        ├─ tiago_pro_controller_conf  → controller YAML + spawners
        ├─ tiago_pro_moveit_config    → SRDF + disable_collisions
        └─ tiago_pro_bringup          → play_motion2 / joy_teleop / motion-planner configs
        │
        ▼
   50 checked-in motion_planner_*.yaml  ← generated cross-product (4 EE × 4 EE × 2 arm × 2 arm × 2 teleop = 128)
```

So: the substitution is centralized **at module granularity** (14 sites, one per module parameter), but
the *knowledge of what an end effector implies* still lives in each package, and the fan-out is
re-expressed as a generated file cross-product (50 files from one `motion_planner.yaml.em`). Module
Manager resolves the placeholder; it does not know that the placeholder is a *capability* with an artifact
set attached.

**Module-level affected set for an EE swap (TIAGo Pro):**

| Module | Why it is in the set | Declared edges in the public YAML |
| --- | --- | --- |
| `robot_state_publisher` | publishes the URDF/TF with the new links | none |
| `default_controllers` | loads `<ee>_controller_configuration`, spawns the gripper controllers | `dependencies: ["Hardware/Controller Manager/Hardware Components Activity"]`, `finishes: True` |
| `move_group` | SRDF + `disable_collisions` come from `<ee>.srdf.xacro` | none |
| `play_motion2` | motion list per arm/EE pair | none |
| `joystick` | joy_teleop config per EE (`params/joy_teleop/end_effectors/*`) | none |
| `gripper_grasper` | 2 grasp services, gripper configs only | none |
| (`controller_manager` on the real robot) | the URDF *hardware plugin* changes (`allegro_hand_system`) | — |

Note the pattern: **one** of these modules declares any dependency at all, and that dependency is a
diagnostics name, not "I need the same end effector as you".

---

## 5. Where it is absent altogether: the demo substrate

- The public simulation image **has no Module Manager** (verified above). Demo B therefore runs under
  **Cake supervising the ROS 2 process set directly**; Module Manager's role in the session is as the
  *comparison point on the real robot*, not as a component we integrate with.
- `gzserver` **is not a module** in any PAL module list, and simulation is not part of PAL OS modules.
  So the "affected set" in the demo includes a process Module Manager would never manage.
- On the real robot, the documented end-effector change is: set `end_effector_<side>` in `robot_info` →
  restart Module Manager → **fully reboot** (Allegro: the EtherCAT bus topology changes; PAL doc, read
  21 Oct). That is the baseline criterion 4 must be measured against — not "a module restart".

---

## 6. What exactly we add (the defensible delta)

Four things, all of which fall out of R0/R2/R3/R5 and none of which is "we restart things":

1. **Derivation** — the EE block declares the artifact set; the affected module/process set is *computed*
   from that declaration (Cake: bindings and lifecycle edges derived from `[[provides]]`/`[[requires]]`).
   Today the same fact is re-decided in 47 files and re-expressed in 50 generated configs.
2. **Pre-flight refusal** — check the target against what the host can actually provide *before* anything
   stops. `allegro-hand` on Humble is refused by name (no controller config, no Gazebo path, deps gated
   `$PAL_DISTRO >= alum`), instead of starting Gazebo and abandoning it. Precedent in Cake:
   `plan plan-target-profile-mismatch` (Spec 12.4 rule 1).
3. **Verified commit + automatic rollback** — stop only the computed set, start the new one, then assert
   the *end-effector facts* (controllers active, links in TF, MoveIt plans). Any check fails → the
   previous block starts again, so the old gripper still works. `CRASHED` is not a rollback.
4. **One record** — what was swapped, which checks ran and their result, timing, and the outcome. One
   file, exportable. Per-module logs are not a record.

**What we must not claim** (each is contradicted by the docs above):

- ❌ "PAL can't restart modules" — it can, including a named list, with graceful stop and group restart.
- ❌ "PAL has no supervision / no health notion" — it has states, diagnostics gating per module, and a
  WebUI that counts CRASHED.
- ❌ "PAL has no way to reload configuration" — `configure_module_manager` reloads module YAML live.
- ❌ "the demo shows PID stability" — trivial for any per-module supervisor; it is a *check*, not the pitch.

**Falsifiers to watch for** (if the G0/G1 conversation surfaces any of these, the pitch narrows):

- `configure_module_manager` re-resolves `@robot_info@` for already-loaded modules → then PAL can swap the
  *value* without restarting the manager (still needs the affected modules restarted; R0/R2/R3/R5 stay).
- PAL already declares an end-effector virtual group in `/opt/pal/$PAL_DISTRO` (not in the public repos) →
  R0 becomes "declared by hand" vs "derived", a weaker but still real claim.
- A diagnostic exists that already asserts "new EE is up" → weakens R2, not R3/R5.

---

## 7. Open questions this raises (for Thomas / the real robot)

1. Does `configure_module_manager` reload `robot_info` substitutions, or only module definitions? *(one
   sentence from PAL settles it; changes §6's first falsifier)*
2. Does stopping a `launch`-based module kill the whole launch tree, or only the `ros2 launch` process?
   *(our Phase 0 debris shows `ros2 launch` never kills its children; a supervisor that only SIGTERMs the
   launcher would inherit the same orphan class)* **[unverified — needs a real robot]**
3. Is there an end-effector module set / virtual group in `/opt/pal/$PAL_DISTRO` that we cannot see?

---

## 8. What this changes in the roadmap

1. **Risk row "Module Manager already restarts exactly the affected modules" → confirmed half-true.**
   It restarts a *hand-named* list and nothing more. Rewrite the row's mitigation to "lead with derivation,
   verified commit and the record", not "lead with health checks" alone.
2. **Criterion 1 (PID stability) is not a differentiator** — demote it to a sanity check in the recording
   and add a criterion that *is* the argument: **the affected set is computed from the declaration and
   covers every module the swapped value reaches** (checked against the 9 EE-consuming modules).
3. **Criterion 4's baseline is the documented procedure** (edit `robot_info` → restart manager → reboot),
   not a module restart. State it that way in the G1 freeze or PAL will answer "we just restart the module".
4. **Demo A gets its sharpest exhibit from this file**: the module layer shows 14 substitution sites while
   the packages behind them hold 394 references; one block per end effector replaces the 14 *and* is the
   only place the artifact set exists.
5. **Add one line to the G0 answer**: the demo's substrate in simulation is Cake over the ROS 2 process set,
   because Module Manager is not in the public image — and that is also why the comparison is fair
   (same processes, different control layer).

---

## Evidence index

Fetched 29 Oct 2026 from `https://docs.pal-robotics.com/sdk-dev/`:

- `management/application-management.html` — module kinds, states, `after`/`waits`/`dependencies`/`finishes`/`termination_timeout`, module sets, virtual groups, the full `pal` CLI, the 17 `/module_manager_node/*` services
- `management/startup-apps.html` — registration via `pal_module_cmake`, lexicographic override, `--force`
- `management/web-user-interface.html` — module control centre: per-module Start/Stop/Restart, no bulk action
- `management/robot-reflection.html` — `robot_info` produced by hardware-detection plugins, with defaults
- `modules/{robot_state_publisher,default_controllers,move_group,play_motion2,joystick,twist_mux,controller_manager,change_controllers,configuration_manager}.html` — per-module boilerplate (start/stop/restart/enable/log), no additional semantics
- `services/module_manager_node-{start,stop,configure,get_info,…}_modules.html` — service list; **no `restart_modules`**
- `hardware/end-effectors/end-effectors-exchange.html` — physical swap procedure; validation is "motors green in the Diagnostics tab"
- `hardware/controllers/change-controller.html`, `actions/change_controllers.html` — PAL *does* have a runtime "change controllers in a single call" action; the thing that cannot be swapped live is the description/SRDF layer, not the controllers
- Public module YAMLs: `tiago_pro_robot/{tiago_pro_bringup,tiago_pro_controller_configuration,tiago_pro_description}/module/*.yaml`, `pal_sea_arm/*/module/*.yaml`, `pal_sea_arm_moveit_config/module/00_move_group.yaml`
