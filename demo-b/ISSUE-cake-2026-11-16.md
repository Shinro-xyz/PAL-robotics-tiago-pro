# Cake issue report — two bounds on replacing configuration in a running resident

**From:** Adil Faisal <adilfaisal01@proton.me>
**To:** Guillaume (Cake maintainer)
**Date:** 16 Nov 2026
**Subject:** Two findings from the PAL demo — the supervisor capsule can't be instantiated twice, and a
running resident can't ingest new configuration
**Sent:** [Shinro-xyz/shinro-cake#47](https://github.com/Shinro-xyz/shinro-cake/issues/47), 16 Nov 2026.
**Context:** building Demo B (swap an end effector as a Cake transaction, per the G0 answer of 28 Oct) against
`shinro-cake` @ the 11 Nov build, `plan-resident`/`admin-probe` from `target/release`, toolchain 1.97.1.
Nothing in your tree was modified to produce either finding.

---

## Summary

Both findings are about the same verb: **replace**. The composed transaction works — I have a three-slot Plan
activating, quiescing, publishing and committing on the real resident through the real admin socket — but
the only replacement it can *commit* is a slot moving to a capsule the process already holds. An
end-effector swap is a **configuration** change, and configuration that a resident did not start with is
refused by design.

| # | What | Blocks | Size of fix |
| --- | --- | --- | --- |
| 1 | The supervisor payload mints its instance handle from a counter inside its own mapping, so two instances in one process report the same handle | `N` supervisor slots in one resident (route B, G0 answer) | one line in the payload (patch below) |
| 2 | A candidate's configuration is looked up in the map loaded at start; `AdmitCapsule` is unimplemented | any transaction that changes configuration — i.e. the demo's whole subject | engine work; this is the one I need a decision on |

I have forks of #1 working locally (two lines, documented) so I can keep building; #2 is yours to decide and
I am **not** working around it quietly, because the workaround would change what the demo claims.

---

## Issue 1 — the supervisor capsule cannot be instantiated twice in one resident

### Reproduction

A Plan with two slots selecting one capsule is refused at validation:

```text
plan-resident: refused: plan non-multi-instance-selected-twice: 2 slots select one capsule whose
descriptor does not declare multi-instance support
```

which is correct: `crates/lekiwi-supervisor/src/pack.rs:110` declares `multi_instance: false`. Packaging one
capsule **per slot** (same payload, distinct `build_id`) gets past that check and then fails inside activation:

```text
plan-resident: plan candidate failure bindings_published=0 creates=2 destroys=2 double_destroys=0
               ports_read=2 reason=port-refused stage=publish_pointers
```

One slot: `plan active … slots=1`. Two or three slots: the line above, every time.

### Root cause

`crates/lekiwi-supervisor/capsule/src/supervisor.rs:1492`, in `create`:

```rust
let ordinal = SUP.handles_minted.fetch_add(1, Ordering::AcqRel) + 1;
let handle = (INSTANCE_HANDLE_TAG << INSTANCE_HANDLE_TAG_SHIFT) | ordinal;
```

Each capsule copy is its own mapping (`cake_loader::SealedModule::seal_and_load` creates a fresh `memfd` and
`dlopen`s it), so the counter restarts at 1 and **every instance of this payload mints the same handle**. The
engine takes that value as the instance's identity (`candidate.rs:265`, which only rejects 0) and keys
published ports by it — `cake-epoch/src/domain.rs:437`:

```rust
let existing = self.port_of(instance);
if existing == port_addr { return Ok(()); }
if existing != 0 { return refuse(PortRefusal::AlreadyPublished); }
```

Second instance, same handle, different port address ⇒ `AlreadyPublished` ⇒ `PortRefused` ⇒ the generation is
withdrawn and destroyed. The payload's own `if SUP.instance != 0 { return status::UNAVAILABLE; }` guard does
not fire, because the mappings are separate — the collision is on the **handle value**, not on memory.

### Proposed fix

The create context already carries a handle that is unique per slot
(`cake_create_context_v1::slot_handle`, `cake-abi/src/types.rs:226`; minted at `graph.rs:566`). Mint from it:

```diff
-    let ordinal = SUP.handles_minted.fetch_add(1, Ordering::AcqRel) + 1;
+    let ordinal = ctx.slot_handle;
     let handle = (INSTANCE_HANDLE_TAG << INSTANCE_HANDLE_TAG_SHIFT) | ordinal;
```

Engine slot handles are small monotonic values (`bindings.rs::mint` starts at 1), so they cannot reach the tag
bits at shift 48. With this, `multi_instance: true` becomes true of the payload and CAKE-INST-002's question
is answered honestly.

**Question for you:** is the ordinal-from-a-mapping-local-counter deliberate (i.e. the payload assumes one
instance per process by design), or is it just that no deployment ever needed two? If it is deliberate, route
B needs a different capsule, not a different Plan.

My local fork is in `demo-b/cake/payload/` in the PAL working set: exactly the line above plus one
`#![allow(unsafe_op_in_unsafe_fn)]` so that the copy stays byte-identical apart from it. Delete the directory
the day this lands.

---

## Issue 2 — a transaction cannot introduce configuration the resident did not start with

### Reproduction

Same resident, same store, one-slot Plans. Two candidates:

| candidate differs from the active Plan by | result |
| --- | --- |
| nothing | `transaction_phase COMPLETED` |
| **one environment value in one slot's configuration** | `transaction_phase ABORTED`, nothing moved, resident healthy |

`PreviewUpdate` reports the closure correctly; `ApplyPlan` is accepted; the transaction opens and aborts. At
three slots the same, with every slot left at generation 1 and its original child PID — the abort itself is
clean, which is what made me look at the refusal rather than the machinery.

### Root cause, and it is your stated bound

`crates/cake-runtime/src/composition.rs:52-59` says it exactly:

> A slot can be moved to any capsule this process already holds an admitted mapping for. This repository
> implements no `AdmitCapsule` (Specification 17.2 operation 108 is answered unavailable by the dispatcher),
> so a candidate naming a capsule the started Plan never brought in is refused with `CapsuleNotAdmitted`
> before any module is called, and the same holds for a configuration content this process does not hold.
> That bound is stated here rather than worked around.

The mechanism: `plan_entry.rs:592` loads each active slot's configuration from the store **once, at start**,
into a `BTreeMap<[u8;16], Vec<u8>>`; `LiveGraph` keeps that map (`composition.rs:801`); and the incoming
generation looks its configuration up in it (`composition.rs:1636`):

```rust
let Some(bytes) = self.configurations.get(&record.config_digest.bytes) else {
    return Err(CompositionRefusal::ConfigurationNotHeld);
};
```

The candidate's configuration blob **is** in the store — hashed, admitted, addressed by the digest the
candidate names — it is simply not in the process.

### Why it stops the demo

Swapping an end effector is a configuration change by construction: the value lives in the module's
configuration because that is where the child command lives (`end_effector_right:=no-end-effector`). The
capsule is the same payload in both directions. So the one shape this build commits — "move a slot to a
capsule I already hold" — is the opposite of the demo's shape.

I checked the obvious reshape instead of assuming it: putting the value in the capsule identity and swapping
capsules needs both variants held *and* the startup Plan to bring them in as extra slots, which the closure
then reports as ADD/REMOVE, and `executable_action` refuses those. So there is no path through the current
surface.

### Proposed fix

Stage the candidate's material before composing, in `apply_candidate`, from the store the resident already
holds:

1. For every slot in the closure, `store.get(&record.config_digest.bytes)` — `Store::get` re-hashes, so the
   bytes are the bytes the digest names — and insert into the composition's configurations map.
2. For every changed capsule digest, admit and map it through the same path the start uses
   (`AdmittedModule::load` + `cake_admission::admit_with_policy` under the configured policy), so a candidate
   cannot smuggle in a module the policy would refuse.
3. Keep the refusal for material the store does not hold — that refusal is right; it is the *only* one
   reachable today that should not be.

This is what `AdmitCapsule` is for, and it is the piece the G0 answer's "no engine change, 7–13 days"
assumed. My read is 1–3 days for someone who owns the engine, plus whatever ratification it needs; I would
rather hear your estimate than have mine in a customer document.

---

## Why the microduck demo never hit either bound

I checked this before filing, because "we already run several modules there" is the fair objection. The
microduck deployment is three slots (`shinro-demo-microduck/bin/run-crash.sh:144-147`):

```bash
--slot "microduck:caps/microduck.cakecap:policy.cfg"
--slot "trajectory:caps/trajectory_<T>.cakecap:trajectory.cfg"
--slot "spare_<S>:caps/trajectory_<S>.cakecap:trajectory.cfg"
--bind "microduck:0=trajectory"
```

Three *distinct* capsules, used once each; the alternative is staged as `spare_<S>` at start so the
replacement is already held; both trajectory slots share one configuration file, so the swap changes no
configuration. It is designed inside both bounds, which is why it never met them — and it is a good argument
that the bounds are consistent rather than accidental.

It does not transfer to PAL: our varying datum is the child command, which is configuration by design, and a
slot's configuration is what starts its process — so pre-staging both end-effector variants would launch two
`robot_state_publisher`s rather than leave one idle. If you think there is a shape here I have missed, that
is the most useful thing you could tell me.

## What works, so it is not all bad news

For the record, on the 11 Nov build, with the Issue-1 patch, all of this measured green:

- an N-slot Plan built by an outside crate (path deps into your tree, vendored `vendor/`, nothing written to
  `shinro-cake`) activates: `plan active bindings=0 resources=3 slots=3`, three distinct capsule identities,
  three configurations, three granted directories, three live children;
- clean shutdown with `drain barrier_violations=0 quiesce_calls=3 drained=3 live=3`;
- `PreviewUpdate` reporting the affected closure for a candidate;
- an apply of an unchanged Plan committing (`COMPLETED`);
- admission under `signature_policy = require` with a key we generated and a capsule we packaged.

The transaction engine is doing what it says. It is the surface around it that is one verb short.

---

*Reproduction is a crate in the PAL working set, `demo-b/cake`, driven by `tests/fixture-swap.sh`; the run
outputs for both findings are under `work/bisect-*`, `work/probe2/` and `work/manual/`. Happy to hand over
the whole directory or turn either finding into a failing test in your tree — say which you prefer.*
