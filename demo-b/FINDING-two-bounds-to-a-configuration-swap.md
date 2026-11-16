# Finding — a configuration swap has **two** bounds, not one

**Date:** 16 Nov 2026 · **Owner:** Adil · **Status:** measured on the fork resident
**Method:** the validation fork (`demo-b/cake/engine-fork/`, `FORK.md`) — upstream `52d692a0` plus one
patch that stages candidate configurations from the store.
**Supersedes:** the implicit single-bound model of `FINDING-configuration-not-held.md`. That document's
first bound is real and its numbers stand; this one shows what the fix uncovers behind it.

## The claim

Staging a candidate's configuration from the content-addressed store (the fix `#47` asks for) is
**necessary and not sufficient** for an end-effector swap on the supervisor capsule:

| after the patch, apply `stub-a` → `stub-b` | result |
| --- | --- |
| VALIDATED (`validate_candidate`) | **passes** — the staged configuration is found and resolves |
| ACTIVATING (`bring_up_incoming` → `Candidate::create`) | **refuses**: `composition-incoming-generation-refused` |
| transaction outcome | `transaction_phase ABORTED`, nothing moved, resident healthy |

So the configuration bound is genuinely opened. The swap then meets a second, independent bound in the
**module**, not in the engine.

## Measured

Instrumented run of `bin/plan-resident-fork` against the fixture's own store (three slots, Plan A active,
Plan B differing by one slot's configuration):

```text
DBG stage: slots=3 staged=1
    digests=[15fcd85da8d781fc…, c2f58f2d967eb193…, 3d56ad0d0b441799…]
DBG compose at Activating REFUSED: composition-incoming-generation-refused
transaction_phase ABORTED
```

`staged=1` is the whole point: exactly one configuration was new to the process and it was read out of the
store and re-hashed on the way in. VALIDATED — the step that raised `ConfigurationNotHeld` on the copied
resident — no longer refuses. The refusal moved two states later.

## The second bound, with the code

The composed transaction brings the incoming generation **up while the retiring one is still live**
(CAKE-UPD-009's two-generation window; `composition.rs`, "the window in which the graph holds two
generations"). `Candidate::create` therefore calls the module's `create()` on the *same* capsule that is
already serving generation 1. The supervisor payload refuses that, on purpose
(`crates/lekiwi-supervisor/capsule/src/supervisor.rs`, create entry):

```rust
// One declared owned thread means one live instance at a time; a second
// candidate is refused rather than silently sharing the first's thread.
if SUP.instance.load(Ordering::Acquire) != 0 {
    return status::UNAVAILABLE;
}
```

`status::UNAVAILABLE` → `RuntimeRefusal` → `CompositionRefusal::IncomingGenerationRefused`
(`candidate.rs:260-263`, `composition.rs` bring-up loop). That is **CAKE-ABI-014** working as intended:
one declared owned thread means one live instance per mapping, and a module must not silently share a
thread between two candidates.

## Why microduck never met it

microduck's `replace-slot` moves a slot to a **different capsule** (`trajectory_circle` →
`trajectory_eight`, `microduck_policy_stand` → `microduck_policy`). A different capsule is a different
mapping, hence a different `static SUP` and a different owned thread — two live instances of *nothing*.
The two-generation window is empty of conflict because the two generations are different modules.

Our PAL slots change **configuration on one capsule**: same mapping, same `static SUP`, hence the refusal.

So the asymmetry is sharper than "code is swappable and configuration is not":

> Cake can replace a **module** live, and can now be made to accept a **vetted configuration change** —
> but a single-instance module cannot be replaced *in place*, because the transaction needs two live
> generations and the module declares one thread.

## What each candidate route costs now

| route | what it needs | who owns it | verdict |
| --- | --- | --- | --- |
| **(1) staging only** (this patch) | done; opens VALIDATED | ours, tested | **not sufficient** — measured above |
| **(2) staging + a multi-generation payload** | per-instance state keyed by handle (config copy, argv, phase, child) instead of the module's globals, plus a thread per instance | payload owner (us, forked), needs CAKE-ABI-014 review: N declared threads for N generations | smallest change that makes *any* live replacement of this module possible |
| ~~(3) EE as code, capsule per variant~~ | one capsule per (slot, EE value), value compiled into the payload, both admitted at start as a spare slot, constant config, `replace-slot` between them | us, no engine change | **RULED OUT — measured**, see below |
| **(4) stop-then-start ordering in the engine** | destroy the retiring generation *before* creating the incoming one, for a slot whose module declares a single instance | engine owner | breaks the two-generation window and the rollback window with it; a Specification 7 ordering change, not a small one |

### Route (3) was measured, and it fails for the same reason

A capsule-per-variant fixture exists (`tiago-plan build --set variants-a|variants-b`): four slots, the
end-effector capsule admitted at start **both ways**, the spare holding the inactive variant,
**every configuration byte-identical between the two Plans** (measured: all four `config_digest` values
identical; only `ee` and `ee-spare` capsule digests exchanged). Applying B to the **unpatched** copied
resident:

```text
plan active … resources=4 slots=4
apply-plan B  →  transaction_phase ABORTED
DBG compose at Activating REFUSED: composition-incoming-generation-refused
```

So the second bound is not about *what changes* (capsule or configuration) but about *who does the
changing*: the incoming generation of a supervisor-backed slot needs a second live instance of that
capsule, the spare already holds the one live instance, and the module refuses a second
(`if SUP.instance != 0 { UNAVAILABLE }`). microduck escapes only because its swapped modules are leaf
compute modules with no child and their own multi-instance support.

**Consequence, stated plainly:** on this build a slot whose child is supervised **cannot be replaced at
all** — not by a configuration change and not by a capsule change. The transaction machinery is fully
demonstrable (closure, quiesce, drain, commit/abort, rollback); the *content* of a live replacement of a
supervised child is not. Both remaining routes are changes to someone else's layer: (2) the module's
instance model, (4) the engine's ordering, and (4) additionally contradicts the spec ordering that
CAKE-UPD-009 fixes.

## What "destroy, then admit" would demand

**Half of it already exists, and in the right order.** The composed transaction's first work on a
changed slot is the drain barrier (`QUIESCING`), which calls the module's `prepare_quiesce`
(`composition.rs:1437`, `LiveSlot::prepare_quiesce` → `Candidate::prepare_quiesce`). In the supervisor
payload that request reaches the module's own thread, which calls `terminate_child` — stop signal,
safe-stop command, deadline, reap — and then the thread is joined (`payload/src/supervisor.rs:870-884`,
`1616-1659`). So **by the time the incoming generation is created, the old child has already been torn
down gracefully.** The ordering a PAL operator would want is the ordering the engine already runs.

What is missing is one line of state release, and where it sits:

| step | today |
| --- | --- |
| child stopped, thread joined, `deactivate` OK | QUIESCING — before the new generation |
| `create()` of the incoming generation | ACTIVATING — **refuses**, `SUP.instance` is still set |
| `destroy()` — the call that clears `SUP.instance` and `CONFIG` | RETIRING — **after** the commit |

`destroy()` (`supervisor.rs:1677`) only closes the log and clears the registration; the child was
already gone. It is deferred because the retiring generation must stay *intact* until the commit — that
is what makes an abort non-destructive. So the demand is: **for a single-instance module, release the
retiring generation between `deactivate` and `create`**, i.e. move `destroy` earlier for those slots and
skip it in `RETIRING`.

### What that costs — the four things the engine has to pay

1. **The undo window closes, and must be renamed.** Up to `COMMITTING` a refusal today leaves the active
   epoch unchanged and the retiring generation alive. Destroy-first means a failure after the destroy
   leaves the slot **down** with no old generation to return to. Recovery becomes a *compensating*
   re-create (the capsule is still mapped and the start-time configuration is still held, so it is
   possible), not an undo. The record must therefore keep "aborted" and "failed with slot X down"
   distinguishable — the vocabulary exists (`TxState::Aborted` vs `Failed`, and
   `CompositionRefusal::aborts_before_commit`), but which class a destroy-first refusal lands in has to
   be decided and named.
2. **The gap must stay invisible to consumers — and it already can.** CAKE-UPD-004 says an affected
   consumer must not execute across the replacement, and the drain barrier already closes the gates of
   the affected set and waits for their guards to drain *before* anything is destroyed. Destroy-first
   is therefore safe only if it stays **after** the drain, which is exactly where the ordering puts it.
   An implementation that short-circuited the drain would publish dangling snapshot addresses; that is
   the failure mode to test against, and it is why this is a barrier-adjacent change and not a move of
   `destroy` to "the start of the transaction".
3. **One epoch per transaction still.** `publish` at `COMMITTING` mints the new snapshot; in the gap there
   is no incoming instance to point at. Commit must still be the one publication, and the failure path
   must leave the affected slots **gated** (not re-opened onto dead addresses) — a state the record
   currently has no field for.
4. **A policy selector, so multi-instance modules keep today's ordering.** This one is free: the
   descriptor already carries `implementation.multi_instance`. A module that can hold two generations
   has no gap and no lost undo and should keep create-first. `multi_instance: false` is precisely the
   declaration "replace me by stopping me first" — the flag already gates the "two slots on one capsule"
   check, and this is the second, natural thing for it to mean. No new ABI field.

### Why the alternative (a multi-instance payload) is semantically wrong here

Making the module hold two generations would let today's create-first ordering work untouched — but the
two generations are *supervised children*, so a swap would run **two `robot_state_publisher`/
`move_group` sets against one robot at the same time**. The rehearsal's own constraint (never two model
sources live) forbids it, and so does the point of the demo: the old end effector must be *gone* before
the new one exists. The single-instance guard is not an obstacle to be engineered around — it is the
module telling the truth about a supervised child.

So the ask to the engine owner is: **`multi_instance: false` selects stop-then-start ordering for a
slot's replacement** — with the retirement moved inside the drained window, the failure class named, and
the record carrying "slot down". Our side keeps the staging patch (a stop-first replacement still has to
resolve the incoming configuration), and the demo then shows exactly the semantics the shell rehearsal
measured: stop, gap, start, with a record and an affected set the engine derived.

## What this changes for `#47`

The issue now has three parts with different owners and different costs, and they must not be merged into
one ask:

- **part 2 (configuration staging)** — ours, patched, tested, and *insufficient alone*. Still worth
  merging: it is required by any route that changes a slot's parameter, and it removes a bound the docs
  state as permanent.
- **part 3 (replacement ordering for single-instance modules)** — the engine's: `multi_instance: false`
  selects stop-then-start. This is the part that actually unblocks a supervised-child swap, and the
  previous framing ("a module may hold N generations") named the wrong fix — the payload holding two
  generations would run two node sets against one robot, which the demo must never do.
- **part 4 (capsule per variant)** — *not* a fix: measured to fail at part 3's bound like everything else
  (`variants-a`/`variants-b` in the fixture). It stays in the document because it was proposed and had to
  be settled rather than argued.

Reporting the first as "the fix" would have been wrong; this document exists so that it is not.
