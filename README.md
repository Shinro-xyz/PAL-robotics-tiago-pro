# exchange

A TIAGo Pro end effector is swapped in the running public simulation — not by relaunching the
stack, but as a **checked, reversible Cake transaction**: the affected processes are derived from
the configuration, they are replaced stop-then-start inside one resident, a health predicate
decides whether the swap may stick, and a failed swap is reverted and recorded.

This repository is the working set for that demo against PAL Robotics' roadmap (21 Oct 2026):
the measurements, the probes, the engine patch, the capture tooling, and the recordings.

## The demo, in two takes

Both are 1080p, silent, and were recorded from a private X display so the frame contains only
what the run produced: gazebo on the left, the Cake panel following the live record on the right.
**Every cell on the panel traces to a row in the run's `record.jsonl`, committed here**
(`cake-swap-18`, `cake-swap-26`), so nothing on screen has to be taken on trust.

**Two clocks.** Times in this page are the video's. The panel's header and its row stamps are the
*record's* clock, which starts about 30 s earlier — the stack booted before the recording did — so
a row stamped `02:02` can land on screen near 1:34. The panel clock is the span of the rows on
disk, not a wall clock; it is frozen between rows, and jumps when the next one arrives.

| | `demo-capture-1` — the swap works | `demo-capture-2` — the swap fails, and is reverted |
| --- | --- | --- |
| take | [`pal-findings/runs/demo-capture-1/demo-capture-1.mp4`](pal-findings/runs/demo-capture-1/demo-capture-1.mp4) · 105 s · 1.7 MB | [`pal-findings/runs/demo-capture-2/demo-capture-2.mp4`](pal-findings/runs/demo-capture-2/demo-capture-2.mp4) · 157 s · 2.4 MB |
| films | `cake-swap-18` (exit 5) | `cake-swap-26` (exit **6**) |
| look at | 0:20 gripper → **0:39 the world goes empty** (the entity is deleted and re-spawned) → 1:05 bare flange | 1:34 the fault is named (`target-stack ok:false`) and the revert re-spawns the model → 1:56 `revert-apply` → 1:58 `reverted ok:true` |

| before the swap | after the swap |
| --- | --- |
| ![right arm with a two-finger gripper](docs/img/swap-before.png) | ![the same arm with a bare flange](docs/img/swap-after.png) |
| 0:20 — `gripper link present:1` | 1:05 — `absent:0` |

*Same arm, same world, same session, cropped from the world pane of `demo-capture-1`.*

![the world goes empty while the entity is deleted and re-spawned](docs/img/swap.gif)

*0:35–0:46 of `demo-capture-1`, same pane, 8 fps. The robot is there; the world is empty for
**1.2 s** while `model_swap.py` deletes the entity and re-spawns it from the new description; it
comes back without the gripper. `gzserver` never moved (`gz-witness 172 → 172`) — only the model
did, which is the whole distinction the demo rests on.*

![the panel after a reverted fault run](docs/img/fault-panel.png)

*`demo-capture-2`, the panel after the revert — its own header reads `clock 02:25.6s`, the record's
clock, which runs ~28 s ahead of the video's 1:57: the injected check failed (`target-stack
ok:false`), the revert applied (`revert-apply ok:true`), and the previous end effector is back
(`reverted ok:true`). The record says it in rows, not in prose.*

### How to read the panel

| band | what it is |
| --- | --- |
| `RESIDENT` | the one Cake process: its pid, epoch, signature policy, the active Plan, and how many entries the admin flight recorder holds |
| `PROCESS TREE` | fork + exec, one supervisor payload per **slot**: the capsule digest, the **generation** the engine assigned it, the fork pid, and the PAL launch it runs |
| `EBR` | the end-effector replacement specifically: the two Plan values, the controller count, whether the gripper link is in the description, the swap's own clock, and the fault / revert lines when there are any |
| `VERDICTS` | `record.jsonl`, newest first — every check the driver ran, with its own deadline |

`gen 1→1` on one row and `gen 1→2` on seven others is the whole criterion 1 argument: the engine
re-created those seven and left `gz` alone.

## How the swap works

Eight processes, held as eight **slots** in one resident. A slot is a named child plus a
*capsule* (what to run), a *configuration* (its bytes are what the engine diffs) and a *grant*.
Both end-effector values are Plans over the same eight slots, so a value change is a
**configuration** difference and never a slot-set difference — the engine refuses Add and Remove.

| slot | child | role |
| --- | --- | --- |
| `gz` | PAL's gzserver launch | the world. Its config is byte-identical across the two Plans, so the closure never touches it |
| `rsp` | PAL's `robot_state_publisher` | publishes `/robot_description` carrying the new end effector |
| `mg` | PAL's `move_group` | the planner; must see the new model |
| `pm2` | PAL's `play_motion2` | named poses |
| `gs1`, `gs2` | PAL's grasper wrappers (right, left) | inert children on the no-end-effector Plan — a slot cannot be removed, so it is left idle |
| `model-swap` | `demo-b/model_swap.py` | one-shot: waits for the new description, `DeleteEntity`, `spawn_entity`, confirms in `GetWorldProperties` |
| `spawners` | `demo-b/spawner_step.py` | one-shot: runs PAL's `default_controllers.launch.py` with a deadline per controller and names the ones that never arrive |

**The closure is derived, not declared by us.** Diff the two Plans' config digests:

```text
  Plan A: pal-gripper                      Plan B: pal-noee
  ┌─────────────────────────────┐          ┌─────────────────────────────┐
  │ gz          (same bytes) ───┼──────────┼─── (same bytes)             │
  │ rsp         end_effector:=… │          │ rsp         end_effector:=… │
  │ mg          end_effector:=… │          │ mg          end_effector:=… │
  │ pm2         end_effector:=… │   diff   │ pm2         end_effector:=… │
  │ gs1         side:=right     │ ───────► │ gs1         side:=right     │
  │ gs2         side:=left      │          │ gs2         side:=left      │
  │ model-swap  end_effector:=… │          │ model-swap  end_effector:=… │
  │ spawners    EXPECTED_…=…    │          │ spawners    EXPECTED_…=…    │
  └─────────────────────────────┘          └─────────────────────────────┘
        closure  →  unchanged = [gz]        changed = [rsp mg pm2 gs1 gs2 model-swap spawners]
```

**The engine gives every changed slot its next child in one wave, not in order.** Measured on the
two-slot fixture: all incoming children are forked inside 0.1 ms, in Plan slot order, and the
retiring child is always gone first (`+3.3…+4.6 ms` and `+23.6…+25.2 ms` between the two, no
overlap in 8/8 runs). So ordering has to live somewhere the engine does not provide — it lives in
verdict files, and in a gate process that `exec`s the PAL launch, so that what the module
supervises *is* PAL's launch and not a wrapper:

```text
  apply-plan (one transaction: 55–77 ms engine, 82–157 ms end to end including docker)
      │
      │  every incoming child forked in one wave — so nothing below is the engine's doing
      ▼
  rsp ──────────────► publishes /robot_description with the new end-effector marker
      │
  model-swap ───────► waits for that marker (the old rsp is already dead: nothing to race)
      │               DeleteEntity ▸ spawn_entity ▸ confirm in GetWorldProperties
      │               ── verdict: model-swap ──
      ▼
  spawners ─────────► waits for model-swap's verdict
      │               PAL's default_controllers.launch.py, deadline per controller,
      │               names the ones that never arrived
      │               ── verdict: spawners ──
      ▼
  mg, pm2, gs1, gs2 ► gated_launch waits for the spawners verdict, then exec's PAL's launch
                      (a MoveIt or play_motion started before its controllers exist is the stall)

  health gates, ours, read from state and never from logs:
      gz pid unchanged · expected controllers active · the gripper link gone from the
      description · MoveIt answers IK and a plan · every row above, with its own deadline
```

The numbers, each with what produced it — the fixture runs stubs, so its numbers are about the
engine, and the demo's are about the robot:

| what | value | where it was measured |
| --- | --- | --- |
| engine answer, apply request → answer | 55–77 ms | `demo-b/cake/tests/fixture-overlap.sh` (stub children, no ROS) |
| retiring child → incoming child | +3.3…+4.6 ms · +23.6…+25.2 ms | same, 8 runs |
| two children of one slot alive at once | **0 in 8** | same |
| incoming children forked | one wave, 0.0–0.1 ms, in Plan slot order | same |
| apply, end to end including docker | 82–157 ms in 18 of 24 recorded applies; 293–414 ms in the other 6 | every `apply-plan` row in `pal-findings/runs/` |
| **the swap's clock**: apply request → last `Configured and activated` | **19.0 s** min-of-3 (19.0 · 19.2 · 20.6); 18.7 s on the filmed run | `pal-findings/COMPARISON-three-arms.md`, `cake-swap-18` |
| the same set restarted by hand | 37.5 s min-of-3 | same document |
| a cold relaunch of the whole simulation | **10.3 s** min-of-3 | same document |
| controllers active after | 5/5 (no end effector) · 7 after the revert (gripper) | `record.jsonl` → `controllers`, `revert-apply` |

**Speed is not the claim.** A cold relaunch is faster, and it renumbers everything: new pids, a new
world, a new `robot_state_publisher`. The claim is what survives — and that a swap which does not
pass its gates comes back.

Two bounds shape every deadline here. One fixture apply in eight took **4.1 s** instead of 60 ms,
all of it between the last retirement and the first create, and it has recurred twice since on this
host — cause not attributed, `[unverified]` (`demo-b/FINDING-transaction-ordering.md`). And a
spawner can sit on `waiting for service /controller_manager/list_controllers` with no error and no
exit: 2 of 8 swaps before the readiness predicate was added, and it is a discovery race rather than
a slow controller (`demo-b/FINDING-first-swap-run.md`, F1). So readiness is read from state with
deadlines in **seconds**, never from an exit code.

## What is proven, and what is not

| # | criterion (roadmap) | state | evidence |
| --- | --- | --- | --- |
| 1 | out-of-set processes keep their pids | **measured** | `gz` witness 172→172, generation 1→1 while seven slots went 1→2 |
| 2 | new controllers active, links in TF, MoveIt plans the new model | **2 of 3** — controllers and the description are measured; TF is read only in the hand rehearsal | `controllers`, `description`, `plan-check` rows; `pal-findings/test-swap.sh:200` |
| 3 | an injected fault rolls back, the previous end effector works, the record names the check | **measured for one fault mode** — a bad controller only; recovery is not yet reliable, see the open defect below | `demo-capture-2`, `runs/cake-swap-26` |
| 4 | swap time beside a relaunch, on one clock | **measured**, min-of-3, three arms | `pal-findings/COMPARISON-three-arms.md` |
| 5 | the record exports as one file PAL can read | **partial** — `record.jsonl` plus a tar per run; no single export file yet | `demo-b/run-swap.sh export_evidence()` |

Open defects, named rather than smoothed over: `demo-b/FINDING-revert-stall-2026-11-23.md` (**5 of
16 fault runs** apply the revert and then no child writes a verdict — the engine reports the slot
ACTIVE; 420 s to admit it), the
teardown leak F2 (four kinds of process outliving the resident — every good run exits 5 because of
it), and N.7's ROS-side declarations (today the affected set comes from the Plan diff, not from
`provides`/`requires`).

## Demo A and Demo B

| | what it shows | state |
| --- | --- | --- |
| **Demo A** | what a new end effector really costs: one declaration block per end effector, plus the proof it covers PAL's files — five blocks answer **74** declaration files, the two public end effectors' 47 files map field by field with **0 unmapped**, and six gaps are named | complete — [`demo-a/EXHIBIT.md`](demo-a/EXHIBIT.md) |
| **Demo B** | that cost paid as one reversible transaction, in the running simulation | built, criteria 1 and 4 measured; 2 and 3 partial (above) |

Allegro cannot run here: its packages live outside the public repositories, and the end-effector
menu offers a value nothing can resolve (Demo A's gap 3). So the pair in the videos is gripper → no
end effector — the fallback the roadmap names.

## Map

| Path | What it is |
| --- | --- |
| `PAL Robotics demo roadmap.pdf` | the roadmap this work is measured against (21 Oct 2026) |
| `ledger.md` | the standing plan and its status, part by part — the long form of this page |
| `demo-b/` | the swap: slot set, three helpers, the driver (`run-swap.sh`), the findings |
| `demo-b/capture/` | `panel.py` + `run-demo.sh`: how the videos above were produced, and how to re-record one |
| `demo-a/` | Demo A: the counted Allegro change set, the end-effector block, the mapping and gaps |
| `pal-findings/` | Phase 0/1 findings, evidence and probes; `runs/` holds one directory per run, including both captures |
| `tiago-pro-sim/` | the navigation-launch workaround for the public image (bug report + patch + runners) |
| `lab-notes/` | dated working notes, one per session; durable conclusions get promoted into `pal-findings/` |
| `parked/` | side work that is not this deliverable (a Pi extension for Cake); ignored on purpose |
| `AGENTS.md` | working rules: commit protocol, evidence labels, writing conventions |

Every claim in this repository is labelled **measured**, **documented**, **derived** or
**unverified** — `AGENTS.md` defines the four, and the findings say which one they are. That is
deliberate: the interesting part of this demo is not that a robot changed its hand, it is that
every statement about it can be checked.

## Reproducing

```bash
./demo-b/run-swap.sh                    # exit 0: the swap held; 5: only the teardown leak; 1: it did not
./demo-b/run-swap.sh --fault            # exit 6: the injected check failed and the revert was measured
./demo-b/capture/run-demo.sh            # record a take; see demo-b/capture/README.md
```

Probes re-exec into a throwaway container from `palrobotics/public-simulation-humble-public`; see
`pal-findings/runs/README.txt` for the image digest, the exact command and the per-run field list.
