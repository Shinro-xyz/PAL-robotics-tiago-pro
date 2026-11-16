# Design — a two-instance supervisor module (route 3 + 2, "our own terms")

**Date:** 16 Nov 2026 · **Owner:** Adil · **Status:** **implemented and measured**. The module holds two instances per mapping; the capsule swap
**completes on the unpatched upstream resident**, and the configuration-change fixture now reaches
`all properties held` on the fork resident
**Companion:** `FINDING-two-bounds-to-a-configuration-swap.md` (why this is the route that needs no engine change)

## Result

| check | result |
| --- | --- |
| `shared-capsule` (two slots, **one** capsule) starting | `plan active … resources=4 slots=4` — two live instances of one mapping |
| `variants-a → variants-b`, **unpatched upstream resident** | `transaction_phase COMPLETED`; `ee` and `ee-spare` to generation 2, `keeper` and `witness` untouched |
| `variants-b → variants-a` | `COMPLETED`, same shape |
| both directions on the fork resident | `COMPLETED`, same shape |
| config-change fixture (`stub-a → stub-b → stub-c`, fork resident) | **`all properties held`**, exit 0 — the closure moved exactly the slots it predicted, the control slot never moved, clean shutdown |
| the same fixture on the upstream resident | exit 3 (no configuration staging — unchanged, as documented) |
| `cargo test --offline` | 9/9 |

Two defects the acceptance test found, both fixed: the minted instance handle was derived from
`ctx.slot_handle`, which is **per slot** — so the retiring and incoming generations of one slot minted the
same handle and the epoch domain refused the second publication (`port-refused stage=publish_pointers`);
it now widens the slot's ordinal by a per-mapping mint counter. And the first attempt shifted the engine's
own handle *tag* into overflow, colliding handles across slots.

Known limitation, stated rather than discovered later: the two coexisting generations of one slot share
that slot's granted directory and configuration, hence one log path, for the duration of the swap window.
The module writes whole lines with one `write()`, so the interleaving is line-granular and bounded by the
transaction.

## Where the refactor was

Implemented in `payload/src/supervisor.rs`. The 706-line work-in-progress patch that carried the first
half of it has been deleted: the code it described now exists, and a stale patch beside it is a second
source of truth. `tests/fixture-variants.sh` is the acceptance test, and `verify-descriptor.sh` proves the
`.cmdl` and the embedded descriptor are the same bytes.

| milestone | state |
| --- | --- |
| red baseline (two slots, one capsule) | **measured**: `reason=module-status stage=create`, `creates=2 destroys=2 double_destroys=0` |
| `MAX_INSTANCES`, `Sup::index_of`, `Sup::free_index`, array-ised statics, `const fn new()`, per-instance config buffers | **done** (in the patch) |
| entry points derive `i` from `handle`; `create` takes `free_index()` | **done** (in the patch) |
| function signatures threaded (18 so far) | **partly** |
| call sites passing the index | **partly** — this is where automated passes started breaking syntax and were stopped |
| compile errors | 158 → 0 |

The work was mechanical once the design was fixed: the compiler enumerated every site, and the two
defects that mattered (the per-slot handle mint, and `reset` clearing the mapping-level table pointer)
were found by running the fixture, not by reading. `tests/fixture-variants.sh` is the assertion that keeps
them found.

## The question this answers

Can the demo hold **both** end-effector capsules from boot and swap the active slot between them at
runtime — on today's resident, with no engine change, without ever running two end-effector node sets
against one robot?

## What is already proven

| claim | evidence |
| --- | --- |
| The **engine** supports two slots on one capsule (multi-instance) | `crates/cake-runtime/tests/instances.rs` — "two slots, one capsule", distinct handles, distinct configurations; it is a passing test in the `runtime` lane |
| Our descriptor already declares `multi_instance: true` | `demo-b/cake/src/capsule.rs` |
| Our builder can express the Plan | `tiago-plan build --set shared-capsule` — `ee-a` and `ee-b` share capsule digest `4a7f8707…`, configs differ (`e1a49a87…` / `0d409637…`) |
| **The module** refuses a second instance | measured, below |

Red baseline — the shared-capsule Plan at start, on `bin/plan-resident-fork`:

```text
plan candidate failure bindings_published=0 creates=2 destroys=2
    double_destroys=0 ports_read=2 reason=module-status stage=create
plan-resident: ready pid=…
```

The Plan is accepted, `create()` is called twice, the second answers `UNAVAILABLE`
(`if SUP.instance != 0`), and the resident cleans up exactly (`destroys=2`, no double destroy) and starts
degraded. **That line is the acceptance test's "before".**

## The refactor: one mapping, N instances

The payload's state is a single `static SUP: Sup` plus single `CONFIG` / `CONFIG_BYTES` / `ARGV` /
`ENVP` / `SAFE_ARGV` buffers — one instance per mapping by construction. Two classes of field:

**Per-mapping (stays single):** `table_addr`, `kernel_context` — the same for every instance of one
mapping, resolved once at `create()`.

**Per-instance (becomes `[T; N]`, N = 2):** `phase`, `instance`, `thread`, `thread_handle`,
`register_status`, `register_answered`, `registered_ever`, `stopped`, `active_latch`, `gate_polls`,
`stop_requests`, `spawn_attempts`, `spawns`, `spawn_failures`, `restarts`, `exits`, `gave_up`,
`spawns_after_give_up`, `child_pid`, `last_status_word`, `reaped`, `reaped_status`,
`terminate_signals`, `kill_signals`, `children_left_running`, `safe_stop_runs`, `safe_stop_failures`,
`safe_stop_deadline_kills`, `lines`, `output_bytes`, `logged_bytes`, `dropped_bytes`, `log_fd`,
`log_open_failures`, `health`, `health_changes`, `events_emitted`, `events_dropped` — and the five
`Shared<>` buffers.

Four mechanics make it a mechanical change rather than a redesign:

1. **Index from the handle.** `create()` allocates a free slot in a `[Option<cake_instance_t>; N]`,
   mints the handle from `ctx.slot_handle` (the existing fork), and stores the pair. Every exported
   entry point already receives `handle`; one `fn idx(handle) -> Option<usize>` at the top of each is
   the whole of the call-site change (133 `SUP.` sites, 21 buffer sites).
2. **The thread carries its index.** `thread_main(arg)` currently ignores `arg`; it becomes the index,
   so the thread reads and writes its own slice and nothing else.
3. **Configuration buffers are per instance.** `CONFIG[i]`, `ARGV[i]`, … — the hazard this prevents is
   concrete: with one shared `CONFIG`, a second `create()` would overwrite the first instance's copied
   bytes, and the first child would later be stopped with **the wrong signal and the wrong safe-stop
   command**. That is the reason the guard exists, and the reason this is a code change and not a flag.
4. **The register handshake is per instance.** `owned_thread_register` resolves a port cell once, at
   registration; with two instances registering from one mapping the `register_status` /
   `register_answered` pair must be indexed too, or the first registration's answer is consumed twice.

## What the demo looks like with it

```text
Plan A:  ee        → capsule(ee-gripper)  config ACTIVE      ee-spare → capsule(ee-noee)  config IDLE
Plan B:  ee        → capsule(ee-noee)    config ACTIVE      ee-spare → capsule(ee-gripper) config IDLE
```

- Every configuration byte is identical between A and B; only two capsule digests exchange.
- `apply-plan B` is one transaction: the engine derives the affected set, gates the affected slots,
  drains, brings up the incoming generations (now legal — two instances of one mapping), publishes at
  one epoch, and retires the old ones.
- At every instant **one** end-effector node set is running the real child; the other slot's child is
  inert. That is a convention of the config generator, and the demo says so.

## Acceptance test (what "done" means)

1. `shared-capsule` set starts: `plan active … slots=4`, 2 instances on one capsule, two distinct child
   PIDs, `double_destroys=0` in the start record.
2. `variants-a` → `variants-b` applies **COMPLETED** on the fork resident (needs the staging patch for
   the *other* slots; the EE capsule move itself needs none).
3. Both directions, twice, with the control slot (`keeper`) never moving and no orphaned children
   (`pgrep` set identical before/after, plus the swap's own drain counts).
4. `cargo test -p cake-runtime` still green in the fork, and the gate's lane summary unchanged against
   the unpatched export (the payload is not part of that tree, so no lane should move).

## Cost, and the risk statement

- ~180 call sites in a 1756-line `no_std`, allocation-free module; bounded N=2 keeps every buffer a
  compile-time constant. Estimate **1–2 engineer-days** including the acceptance run.
- The module supervises robot processes. The failure modes of a wrong index are: two children where one
  was expected, a child stopped with another instance's signal, or a leaked child after `destroy`. Each
  is covered by an acceptance assertion above, and none of them can be caught by the engine — which is
  why this route trades an engine guarantee for a module guarantee, and the demo must say which it is
  showing.

## Why still worth doing

No engine change, no upstream conversation, no spec note — the whole swap becomes ours, and it reads
exactly like microduck's story: both variants admitted and signed at boot, one transaction moves the
role. The alternative (stop-then-start in the engine, `FINDING-two-bounds…` §"destroy then admit") keeps
the module simple and puts the guarantee where an operator would prefer it, but it is someone else's
2–4 days plus ratification.
