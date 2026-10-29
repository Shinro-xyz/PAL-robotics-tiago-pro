# G0 answer — can a Cake transaction cover a set of supervised ROS 2 processes?

> **Note (28 Oct 2026):** the estimate below (6–10 days) is superseded by `G0-ANSWER-2026-10-28.md`, which adds
> the missing work item — launch decomposition into one slot per node — and re-bases the total to **7–13
> days**. The code-level reading in this document still stands.

**Date:** 26 Oct 2026 · **Roadmap action:** #5 (G0 answer, engineer-days) · **Owner:** Adil
**Read from:** `~/github-projects/shinro-cake` @ `9295f41`, and `palrobotics/public-simulation-humble-public`
`sha256:aa5929b4…91d1715`

---

## Verdict

**A transaction over a set: yes, and it is built.** The affected closure, the twelve-state transaction with its
two durable write-ahead points, the drain barrier, rollback and the flight record all take a set of slots as
their subject.

**A transaction over ROS processes: not yet, and the gap is one sentence.** A slot is a capsule
(`cake-plan/src/model.rs:72-81`, `PlanSlot.capsule_digest`). A ROS 2 node has no Cake ABI, so it can only
enter Cake as *one supervised child inside the supervisor capsule* — and the supervisor's child is explicitly
not a transaction member: the T056 row records "the observer module … is replaced live … while the
supervisor's own child keeps running, and **the supervisor is never the replacement target**"
(`README.md:797`).

So today a transaction can restart the *supervisor* and its child comes along as configuration. It cannot
name an individual ROS node as affected, health-check it as a module, or roll it back to a previous process
generation. That naming is exactly what Demo B's criterion 1 needs.

## What exists, and where

| Capability | Evidence |
| --- | --- |
| Set-valued closure: 8 planned actions, membership by declared `ChangePolicy`, not graph reachability | `cake-runtime/src/closure.rs:1-30`, `:581` (`plan_actions(previous, candidate)`) |
| Code **or configuration** change forces a new generation, hence `Recreate` | `closure.rs:216-232` (CAKE-UPD-002) |
| What each transaction state performs (drain, activate incoming, publish, rebind, reclaim) | `composition.rs:1-45` |
| Drain barrier + reverse-activation teardown | `teardown.rs:1-20` (CAKE-UPD-009/010) |
| Rollback, journal, two durable write-ahead points | `cake-runtime/src/rollback.rs`, `transaction.rs:1-60` |
| Health as a pull export: UNKNOWN / HEALTHY / DEGRADED / FAULTED | `cake-abi/src/types.rs:369-376`, `supervisor.rs:1696` |
| Foreign process supervision: spawn, account, restart with backoff, per-child stop signal, post-exit safe-stop, terminal give-up | `lekiwi-supervisor/capsule/src/supervisor.rs:1-45`, `wire.rs:29-63` |
| Live replacement proven over the real admin socket | `README.md:797` (T056), `evidence/gate3/supervisor/replace.txt` |

The engine is not the risk. Everything Demo B does *after* the members are named already exists.

## What is missing — four items

**1. One slot per ROS process.** The supervisor is "one admitted capsule, one registered owned thread, one
supervised child" (`supervisor.rs:1-3`), and the demo Plan builder is hardwired to a single slot name
(`wire.rs:102`, `SLOT_NAME = "supervisor.lekiwi"`). A set of N ROS nodes therefore means N supervisor slots,
each with its own configuration blob. This needs no engine change — a config change already forces `Recreate`
(`closure.rs:216-232`) — but the Plan builder must generalise to N slots and N child commands, and each child
costs one owned thread by design (CAKE-ABI-014).

**2. A health signal that means something for a ROS process.** `recompute_health` (`supervisor.rs:386-396`)
reports **HEALTHY as soon as a spawn succeeded**: FAULTED on spawn failure, DEGRADED on terminal give-up,
HEALTHY on any spawn, UNKNOWN before the first. A process that is up but whose controllers never activated
reports HEALTHY. PAL's criterion 2 — controllers active, links in TF, MoveIt plans — is invisible to it. This
is the real new work, and it is the only item that is genuinely a new primitive.

**3. Declared edges for the ROS side.** The supervisor declares no requirement (`supervisor.rs:11-14`), so it
publishes and consumes nothing and the closure sees no ROS-side edges. "Affected set derived from
declarations" therefore rests on descriptors that name ROS-side `[[provides]]`/`[[requires]]` — and
CAKE-DESC-001 forbids commands in a descriptor (`cake-descriptor/src/cmdl.rs:1-12`), so the child command
stays in module configuration while the contract stays in the descriptor. This is Demo A's payload, not an
engine gap.

**4. The ROS 2 side itself.** Repo-wide search for `ros2`, `rclcpp`, `rclpy`, `gazebo`, `move_group`,
`controller_manager` across `crates/`, `docs/` and `Cargo.toml`: **0 files each**. What the demo needs is
narrow — a checker that answers "are the expected controllers active, are the expected frames in TF, does
MoveIt accept a plan" as one exit code. A general ROS 2 bridge (typed pub/sub, graph discovery) is a different
and much larger thing, and should be named as out of scope rather than implied by "bridge".

## Two routes

**A. Process slot (engine change).** A slot payload kind whose payload is a command + stop signal + health
probe, participating in the closure and the twelve states. Cleanest claim — a ROS node becomes a first-class
transaction member — and the largest change, because it touches the Plan record, admission, and every state
that assumes a capsule.

**B. One supervisor slot per node (composition only).** Each ROS node is a slot through its own supervisor
capsule and its own config. Per-slot targeting is preserved, rollback is a `Recreate`, and no engine crate
changes. Costs: one owned thread and one capsule per node, N configuration blobs in the Plan, and closure
edges that are declared by hand.

**Recommendation: B for the demo.** It uses only machinery that is already proven (multi-slot Plans, `Recreate`,
rollback, flight record) and it keeps the engine untouched during a five-week window. Route A is the right
answer for a product, and B's evidence is what would justify building it.

## Estimate

Basis: comparable beads in this repository — the supervisor capsule (T050) is ~3.2k lines of freestanding
payload + wire + abi + sys with a 389-line deciding selector; the composed commit (T049) is 2,618 lines;
T051/T056 add the demo Plan builder and live-replacement evidence.

| # | Item | Days | Basis |
| --- | --- | --- | --- |
| 1 | N-slot Plan builder, per-slot child config, thread accounting check | 1–2 | generalises an existing builder `demo.rs`; no engine change |
| 2 | Functional-health probe: a capsule whose `health()` execs a checker and maps the verdict, + the ROS checker CLI | 3–5 | a new capsule against the existing ABI; the checker is process invocation and parsing, not a bridge |
| 3 | Descriptors with ROS-side provides/requires, and the closure check that uses them | 1–2 | overlaps Demo A's mapping, which is already planned |
| 4 | Route the probe's verdict into the record so rollback names the failed check | 0.5–1 | flight/journal exist; this is wiring and one event code |
| | **Total, demo-scoped** | **6–10** | |

**Excluded, and named so the number is not read as larger:** counting the Allegro change set (roadmap #8a),
any ROS 2 bridge, `launch` composition inside a slot (a ROS node started by a launch file with its own
children is item 2's problem again, per node), and anything that needs the Pi or a GPU.

## The assumption that can blow the estimate

Item 2's cost doubles if a ROS node's shutdown is not cooperative. `terminate_child`
(`supervisor.rs:816-830`) sends a catchable signal first and escalates at a deadline — fine for a well-behaved
child, and **unverified for `ros2 launch`**, which is itself a supervisor of children. This is the same class
of failure measured in PAL's own stack in Phase 0: an aborted `ros2 launch` leaves `gzserver`, `move_group` and
four spawners orphaned with nothing recording it. Rollback is only as good as the stop, so a slot whose
teardown leaves a `move_group` behind fails criterion 1 (outside processes keep their PIDs) silently.

**Test this first, before any of the four items:** start `tiago_pro_gazebo.launch.py`, then signal the launch
process the way the supervisor would, and read `ps` afterwards. That single test decides whether item 2 is 3
days or 6.

## What Demo B's criteria would rest on

| Criterion | Rests on |
| --- | --- |
| 1 — outside processes keep running, same PIDs | Item 1 (per-node slots) + the shutdown test above |
| 2 — new controllers active, links in TF, MoveIt plans | Item 2 (functional health) — no module health export can see this today |
| 3 — injected fault → rollback names the failed check | Item 4, over the existing rollback and flight record |

## Search method

For the negative results, so they can be re-run rather than believed:

```text
grep -rli "ros2\|rclcpp\|ros2" crates docs Cargo.toml          -> 0 files
grep -rli "ros2\|rclcpp\|rclpy\|gazebo\|move_group\|controller_manager"  -> 0 files each
grep -rn "pub struct PlanSlot" -A40 crates/cake-plan/src/model.rs  -> capsule_digest, no command kind
grep -rn "spawn\|Command::new\|Child" crates/cake-runtime/src/*.rs -> only cross-check/test harnesses
grep -rn "MAX_SLOTS\|MAX_INSTANCES\|thread_capacity" crates        -> no such cap
```

Read in full for this answer: `closure.rs` (header + action semantics), `composition.rs` (header table),
`teardown.rs` (header), `transaction.rs` (header), `cake-plan/src/model.rs`, `cake-descriptor/src/cmdl.rs`
(header), `lekiwi-supervisor/capsule/src/{supervisor,wire}.rs` (headers + lifecycle entry points),
`cake-abi/src/types.rs` (health), plus `README.md` rows for T050/T051/T056/T065 and
`evidence/gate3/supervisor/replace.txt`.
