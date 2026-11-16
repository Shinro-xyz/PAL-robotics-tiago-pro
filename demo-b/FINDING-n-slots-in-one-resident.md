# Finding — the supervisor payload cannot run twice in one resident

**Date:** 16 Nov 2026 · **Owner:** Adil · **Status:** measured, root-caused, blocks route B as written
**Found by:** `demo-b/cake` N.0 (the no-ROS fixture), before any ROS process was involved
**Evidence:** `demo-b/evidence/bisect-stub-{one,two,a}.out`, `demo-b/cake/tests/fixture-swap.sh`
**Reported upstream:** [shinro-cake#47](https://github.com/Shinro-xyz/shinro-cake/issues/47) (both findings, 16 Nov 2026)

## The claim

**Route B's premise — "N supervisor slots in one resident, no engine change" — does not hold with the
existing supervisor capsule.** A resident activates one instance of it and refuses the second, whatever the
packaging. The reason is one line in the payload, not the Plan, the descriptor or the store.

## Measured

| Plan | slots | result |
| --- | --- | --- |
| `stub-one` | 1 | `plan active … resources=1 slots=1` |
| `stub-two` | 2 | `plan candidate failure creates=2 destroys=2 ports_read=2 reason=port-refused stage=publish_pointers` |
| `stub-a` | 3 | `plan candidate failure creates=3 destroys=3 ports_read=3 reason=port-refused stage=publish_pointers` |

All three were created (`creates=2/3`), the child processes started, and then the generation was torn down
at **port publication**. One slot is fine; the second always fails.

Two packaging variants were tried first, and both are worth recording because they are the obvious guesses:

1. **One capsule, N slots** → refused earlier, by the Plan check:
   `refused: plan non-multi-instance-selected-twice: 3 slots select one capsule whose descriptor does not
   declare multi-instance support` (`crates/cake-runtime/src/graph.rs:158`, CAKE-INST-002).
2. **N capsules, N slots** (same payload and descriptor, a distinct `build_id` per slot) → passes the Plan
   check, all modules create, and then fails at publication. This is the run in the table.

## Root cause, with the code

1. **A module mints its own instance handle**, from a counter inside its own mapping —
   `lekiwi-supervisor/capsule/src/supervisor.rs:1492`:
   ```rust
   let ordinal = SUP.handles_minted.fetch_add(1, Ordering::AcqRel) + 1;
   let handle = (INSTANCE_HANDLE_TAG << INSTANCE_HANDLE_TAG_SHIFT) | ordinal;
   *out = handle;
   ```
   Each capsule copy is its own mapping (`cake_loader::SealedModule::seal_and_load` creates a fresh `memfd`
   per instance and `dlopen`s it), so **every instance of this payload mints the same handle**: tag | 1.
2. **The engine takes that handle as the instance identity** — `Candidate::create` stores what `create()`
   wrote (`crates/cake-runtime/src/candidate.rs:265`), and only refuses handle 0.
3. **Activation publishes one port per candidate, keyed by that handle** —
   `crates/cake-runtime/src/activation.rs:760` → `Candidate::activate_published` →
   `cake-epoch/src/domain.rs:437`. The domain scans for a free entry, then this:
   ```rust
   let existing = self.port_of(instance);
   if existing == port_addr { return Ok(()); }
   if existing != 0 { return refuse(PortRefusal::AlreadyPublished); }
   ```
   Instance 2 reports the same handle as instance 1 with a different port address ⇒ `AlreadyPublished` ⇒
   `RuntimeRefusal::PortRefused` ⇒ the whole generation is withdrawn and destroyed.

So `multi_instance: false` in the workspace descriptor (`pack.rs:110`) is not conservative policy: it is
**true of the payload**, and the payload enforces it in two independent places (the create-time
`SUP.instance != 0` guard, and this handle collision).

## Why per-slot capsules do not save it

Distinct capsules get distinct mappings and distinct `SUP` singletons — but the *handle value* they mint is
the same, and the engine's port table is keyed by that value. The collision is on identity, not on memory.

## What this costs route B, and the options

The G0 answer priced route B as "no engine change, Plan builder + health probe" (7–13 d). That is still
right about the engine — but it assumed the capsule could be instantiated N times, and the capsule cannot.
Four ways out, in order of what they cost the demo's honesty:

**(a) One line in the capsule, in their repo, ratified.** Mint the handle from `ctx.slot_handle` — an
engine-assigned handle that is unique per slot and already in the create context
(`crates/cake-abi/src/types.rs:226`) — instead of an internal ordinal. Then two instances are distinct, the
port table accepts both, and `multi_instance: true` becomes honest. This is a capsule change requiring
galimba's ratification; it is the change the G0 answer did not foresee.

**(b) A patched copy of the payload in this repo.** Fork `lekiwi-supervisor/capsule/` under `demo-b/` with
that one line changed, built by our own build script. Keeps everything in `exchange`, needs no ratification,
and must then be labelled as *our payload*, not theirs — the demo would be showing a signed capsule of a
module we modified.

**(c) Route A** — a process slot in the engine. The product answer the G0 answer already named, at five
weeks rather than 7–13 days.

**(d) One supervisor slot whose child is the whole ROS tree.** Cheapest, and it throws away the demo's
subject: no per-slot custody, no derived-affected-set over a set, no rollback of one member.

**Recommendation:** (a), asked for in one message with this document attached — it is a one-line change in a
file they own, justified by their own ABI (`slot_handle` exists in the create context for exactly this
reason), and it unblocks the demo that was promised. (b) is the fallback if a ratified change cannot land
inside the window; (d) is not a demo of what was promised.

## What is *not* wrong

- The Plan builder, the per-slot configuration and the per-slot PERSISTENCE grant all work: one-slot Plans
  activate, start their child, write the child's log into the granted directory, and shut down cleanly.
- The store, admission and signature policy work: capsules are admitted under `require` with our key, and a
  tampered public half is refused (see `slots.rs`'s binding check).
- Nothing here touches `shinro-cake`'s tree; the whole experiment ran from `demo-b/cake`.
