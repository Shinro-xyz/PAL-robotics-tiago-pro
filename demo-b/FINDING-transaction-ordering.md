# Finding — the transaction is stop-then-start at the child, and two-live only at the module

**Date:** 18 Nov 2026 · **Owner:** Adil · **Status:** **measured** on the host, stub children,
fork resident · **Answers:** ledger O.1 · **Amends:** the 18 Nov ledger entry that predicted the
opposite before it was run

## The claim

A live PAL swap replaces six slots in one transaction. Whether two generations of one slot are ever
**running at the same time** decides the whole design of the swap's ordering, because two live
generations means two `robot_state_publisher`s on `/robot_description`, two TF broadcasters and two
`move_group`s against one robot.

**They are not.** The transaction stops a slot's child before it starts that slot's next child, every
time. What is held twice for the length of the transaction is the module **instance** — its mapping,
its statics, its handle — and nothing that is running.

## Where the order comes from (derived, code-read)

`CommitComposition::compose` maps each transaction state to one call
(`crates/cake-runtime/src/composition.rs:2456-2490`):

| state | call | what it does to a changed slot |
| --- | --- | --- |
| `Validated` | `validate_candidate` | nothing runs |
| **`Quiescing`** | `drain_barrier` → `run_barrier` over live members (`composition.rs:1421-1512`) | calls the module's `prepare_quiesce` |
| **`Activating`** | `bring_up_incoming` (`composition.rs:1600-1760`) | forks the **incoming** child |
| `Committing` | `publish` | — |
| `Committed` | `apply_policy` | — |
| `Retiring` | `reclaim_and_retire` | `deactivate`/`destroy` the retiring **instance** |

And the supervisor payload makes `prepare_quiesce` a *child-death* barrier
(`payload/src/supervisor.rs`):

- `prepare_quiesce` (`:1740`) raises the drain request, then **waits until `stopped[i]` is set**;
- the module's thread observes the request inside `pump_output` (`:933-948`) and calls
  `terminate_child` (`:878-920`) — the configured stop signal, a bounded wait against
  `terminate_deadline_ns`, then SIGKILL — then `reap_child` (`:1283`);
- only after the thread body returns does `finish` (`:1378-1403`) store `stopped[i] = 1`, which is the
  last store it makes.

So `prepare_quiesce` cannot return while a child is alive, and `bring_up_incoming` runs strictly after
it. **The two children of one slot are never alive at the same time.**

The one configuration flag that would change this is `FLAG_THREAD_STOP_WITHOUT_KILL`
(`pump_output`, `:934-940`), under which the module leaves the child running on purpose. No slot in the
demo's Plans sets it.

## The measurement (`tests/fixture-overlap.sh`, 8 consecutive runs)

Two slots of four are recreated in one transaction; the fixture's children stamp their own fork and
exit times.

| number | value | what it says |
| --- | --- | --- |
| `stop-before-start`, slot `alpha` | **+3.3 … +4.6 ms** | the retiring child was gone, then the incoming one existed |
| `stop-before-start`, slot `zeta` | **+23.6 … +25.2 ms** | same property; the wider gap is that child's SIGTERM→exit latency |
| two-child overlap | **never observed**, in 8/8 | the prediction this finding corrects |
| start wave (first→last incoming fork) | **0.0 … 0.1 ms** | all incoming children are created in one loop, so they start as a wave |
| fork order | **Plan slot order** (`zeta` before `alpha`) | the creates loop walks `self.slots` (`composition.rs:1620-1629`); alphabetical would have been `alpha` first |
| `apply-plan`, request to answer | **55 … 77 ms** typical | the whole transaction, on stubs |

## What it changes

**Good news, and it narrows O.2.** The double-publisher hazard does not exist for a supervisor-backed
slot, so the ordering design does not have to sequence two live generations apart. It has to answer a
different and simpler question: *when the retiring generation is gone and every incoming child is
forked within the same millisecond, which children must wait, and on what?*

- `model-swap` must wait for the **new** `rsp` to publish (the old one is dead by then, not racing).
- `spawners` must wait for the model swap to have happened.
- `mg` and `pm2` must wait for the description they were configured with.
- `gs1`/`gs2` need no overlap tolerance: their gripper children cannot both exist.

**A correction to the 18 Nov ledger entry** written before this ran: it read the creates loop alone and
concluded the two generations coexist "for the whole window", with two `robot_state_publisher`s live at
once. That is true of the module instance and false of the child. The creates loop is real; it is just
the *second* half of a transaction whose first half already stopped the child.

## Open question it opened — the ~4 s stall

One apply in eight took **4087 ms** instead of ~60 ms, and in that run both slots' gaps were ~4.0 s,
i.e. the whole delay sits between the last retire and the first create. It is inside the transaction,
not in the children and not in the fixture's polling (`apply_ms` is measured around the request, before
any stamp is read). A second run showed the same shape at 4161/3794/3815 ms.

An earlier attempt to attribute it with `strace -f` was abandoned: the supervisor's poll loops turn a
traced run into a ptrace stop/resume storm, so the instrument cost minutes and told us nothing about
the untraced case.

What is known: it is not the store staging (both slots stall equally, and staging is per-digest), it is
not the child's stop latency (the child is already reaped at the low end of the gap), and it does not
correlate with slot count or direction within these runs. `[unverified]` — candidates named but not
tested: the epoch domain's owned-thread unregister in `finish`, a journal fsync at a phase boundary, and
host-level I/O. **Consequence for the demo, regardless of the cause:** any readiness deadline in the
slot table must be seconds, not tens of milliseconds, and `rswap-2`'s stall now has a second, milder
relative on the same host.

**19 Nov — third occurrence, and the ordering property held through it.** The O.1 fixture re-run
(the criterion-3 change set's regression pass) hit the stall again: `apply_ms=3912`, both slots'
`stop-before-start` **+3839.7 / +3859.7 ms**, start wave 0.0 ms, and still `no two live children at any
point`. So the stall is reproducible at roughly 1 run in 3–10 on this host, and it stays on the
*inside* of the transaction: the property the swap's ordering rests on is unaffected, only the
clock is. Treat the frequency as `[unverified]` — the sample is small and the host is shared.

## Reproducing

```bash
cd demo-b/cake
./tests/fixture-overlap.sh                  # fork resident; prints the stamps and the numbers
./tests/fixture-overlap.sh --resident upstream   # exit 3: no configuration staging, nothing moves
```
