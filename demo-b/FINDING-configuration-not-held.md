# Finding — a transaction cannot introduce configuration it did not start with

**Date:** 16 Nov 2026 · **Owner:** Adil · **Status:** measured, and **documented upstream as deliberate**
**Found by:** `demo-b/cake` N.0, after the multi-instance fork unblocked the Plan
**Companion finding:** `FINDING-n-slots-in-one-resident.md` (the payload, now forked)
**Evidence:** `demo-b/evidence/` (resident and probe outputs, committed), `demo-b/cake/tests/fixture-swap.sh`
**Reported upstream:** [shinro-cake#47](https://github.com/Shinro-xyz/shinro-cake/issues/47) (both findings, 16 Nov 2026)

## The claim

Cake's composed transaction is real: with three slots live it starts, quiesces, brings up a new
generation, publishes and commits. But **the only change it can commit in this build is a slot's move to a
capsule the process already holds**. A candidate that changes a slot's *configuration* aborts, because the
resident loads configurations once at startup and the composition looks a candidate's configuration up in
that same map.

## Measured

One-slot Plans, same resident, same store:

| candidate | differs from the active Plan by | result |
| --- | --- | --- |
| the active Plan itself | nothing | **`transaction_phase COMPLETED`** |
| `stub-one-b` | **one environment value** in one slot's configuration | **`transaction_phase ABORTED`** |

And at three slots (`tests/fixture-swap.sh`): preview succeeds, `apply-plan` is accepted, the transaction
opens and aborts, every slot stays at generation 1 with its original child PID.

That last detail is worth stating plainly: **the abort is clean.** Nothing moved, nothing was left
half-generation, and the resident stayed healthy. The machinery works; the *content* is what it refuses.

## Root cause, with the code

1. **Configurations are loaded once, at start**, from the active Plan's slots —
   `crates/cake-resident/src/plan_entry.rs:592`:
   ```rust
   let mut configurations: BTreeMap<[u8; 16], Vec<u8>> = BTreeMap::new();
   for (slot_index, slot) in artifact.plan().slots.iter().enumerate() {
       let bytes = store.get(&slot.config_digest.bytes)?;
       configurations.insert(slot.slot_uuid, bytes);
   ```
2. **That map is what the live graph keeps** (`LiveGraph::adopt`, `composition.rs:801`, carrying
   `configurations: BTreeMap<[u8; 32], Vec<u8>>`).
3. **A transaction looks the candidate's configuration up in it** (`composition.rs:1624`):
   ```rust
   let Some(bytes) = self.configurations.get(&record.config_digest.bytes) else {
       return Err(CompositionRefusal::ConfigurationNotHeld);
   };
   ```
   A candidate's new configuration blob is in the *store* — our builder put it there, signed and hashed —
   but not in the *process*.

## This is deliberate, and upstream says so

`crates/cake-runtime/src/composition.rs:52-59`, verbatim:

> A slot can be moved to any capsule this process already holds an admitted mapping for. This repository
> implements no `AdmitCapsule` (Specification 17.2 operation 108 is answered unavailable by the dispatcher),
> so a candidate naming a capsule the started Plan never brought in is refused with
> `CapsuleNotAdmitted` before any module is called, **and the same holds for a configuration content this
> process does not hold. That bound is stated here rather than worked around.**

So this is not a defect to report as a bug: it is a **product boundary** the repository states openly.
`AdmitCapsule` is specified (17.2, op 108), the dispatcher answers it unavailable, and no code path stages
new material into a running resident.

## Why the microduck demo never hit this — and why its pattern does not transfer

Worth stating, because "but we ran several modules there" is the obvious objection. The microduck
deployment is three slots (`shinro-demo-microduck/bin/run-crash.sh:144-147`):

```bash
--slot "microduck:caps/microduck.cakecap:policy.cfg"
--slot "trajectory:caps/trajectory_<T>.cakecap:trajectory.cfg"
--slot "spare_<S>:caps/trajectory_<S>.cakecap:trajectory.cfg"
--bind "microduck:0=trajectory"
```

It works *inside* both bounds rather than against them:

| what microduck does | why the engine allows it |
| --- | --- |
| every variant is its **own capsule** (`trajectory_circle.cakecap`, `trajectory_eight.cakecap`, …) | no capsule is selected by two slots, so CAKE-INST-002 never bites |
| the alternative is **staged as a slot in the initial Plan** (`spare_<S>`) | the replacement capsule is already held when the swap runs, so `CapsuleNotAdmitted` never fires |
| both trajectory slots share **one config file** (`$TRAJ_CFG`) | the swap changes no configuration, so `ConfigurationNotHeld` never fires |
| the swap is `replace-slot` (slot uuid + capsule id) | exactly the one transaction shape this build commits |

So "several modules" there means several *distinct* capsules used once each — never two instances of one
payload, and never configuration introduced mid-run. The workspace's multi-instance fixtures
(`cake.rt.fixture.peer`, `multi_instance: true`) are test doubles written for that purpose; the supervisor
capsule was never one, which is why neither bound had been hit before.

**The pattern does not transfer to PAL**, and that is the sharp end of this finding. PAL's varying datum is
the *child command* (`end_effector_right:=no-end-effector`), which is configuration by design: there is no
capsule-shaped place to put it, and a module cannot read its own capsule identity at run time (no such
import in `cake_imports_v1`). Pre-staging both variants as slots does not help either, because a slot's
configuration is what starts its process — the inactive variant would launch a second
`robot_state_publisher`, not sit idle.

So the bound is not academic: the only upstream demo works because it was designed never to cross it, and
the PAL swap crosses it by construction.

## Why it stops Demo B as the roadmap describes it

Swapping an end effector is a **configuration** change, by construction: the module's configuration names
the child command, and the child command carries the value (`end_effector_right:=no-end-effector`). The
capsule is the same payload in both directions. So the one transaction shape this build supports — "move a
slot to a capsule I already hold" — is the *opposite* of what the demo needs.

Consequences, stated without softening:

- **"Cake derives the affected set, stops only that set, checks health, commits or rolls back" is
  demonstrable on the real resident** — the machinery is there and now measured on a three-slot Plan.
- **"…and the change it commits is a new end effector" is not**, until new configuration content can enter a
  running resident.

## The four ways forward

**(a) Implement `AdmitCapsule`'s configuration half upstream.** The narrowest true fix: before composing, the
resident stages each changed slot's configuration from the store (`Store::get` re-hashes, so the bytes are
the bytes the digest names) and each changed capsule through the same admission path the start uses. That is
a change in `crates/cake-resident` + `crates/cake-runtime`, not a demo workaround — and it is exactly the
work the G0 answer's "no engine change, 7–13 days" assumed away.

**(b) Fork the resident, as we forked the payload.** Same justification, much bigger surface
(`cake-runtime` is the engine, tens of thousands of lines, and every gate selector in that repository is
written against it). We would be shipping a patched engine into a customer demo. Not comparable to the
one-line payload fork.

**(c) Reshape the demo so the change *is* a capsule change.** The EE value would have to live in the capsule
identity rather than the configuration — and the candidate's capsule must also be held, so the startup Plan
would have to bring in both variants as extra slots. That runs into the engine's refusal of ADD/REMOVE
actions (`PlannedActionNotExecutable`), so it does not work either. **Checked, not assumed** — the closure
action vocabulary is `admin_ops`/`composition.rs::executable_action`.

**(d) Demo the transaction on what it can commit today** — a capsule replacement among held capsules — and
show the configuration swap as the dated next step. That is honest, and it is a weaker demo than promised.

**Recommendation:** (a), asked for upstream, with these two findings attached. It is the difference between
"we can show you the machinery" and "we can show you your end effector changing". The G0 answer's cost
estimate needs re-basing for it: this is not 7–13 days of composition-layer work on our side, it is 1–3 days
of *engine* work by the people who own the engine, plus ratification.

## What the plan builder proves, regardless

Everything on our side is correct and measured: three slots activate from a Plan we built, each with its own
signed capsule, its own configuration blob, its own granted directory and its own live child
(`plan active … resources=3 slots=3`, three distinct PIDs); an unchanged apply commits; a configuration
change aborts cleanly. The refusal is upstream's, by design, and named.

## The validation fork — what it was, and why it is not in this repository

To show the lane can be opened rather than merely assert it, the engine was materialised at one
pinned commit plus exactly one patch, and the same fixture run against both:

| | |
| --- | --- |
| base | `shinro-cake` at **`52d692a019aea0e56830e360f9c5c91fdb2f0bbe`**, working tree clean at pin time |
| one patch | `0001-stage-candidate-configs.patch` — **sha256 `86eb0961a5d5914a2367e3b5c8ba52f4da6d4daae7ae9db481181eafd349921a`** — 2 files, 107 insertions: `cake-runtime/src/composition.rs` (+94), `admin_ops.rs` (+15) |
| it changes | a candidate's configuration content is staged from the store before the transaction is composed, instead of being held from start |
| it does not change | the capsule half (`AdmitCapsule`, op 108) — capsule identity derives from the slot's *name*, so `CapsuleNotAdmitted` never fires here and the bound stays as upstream wrote it |
| result | the same fixture, same store, two residents: `ABORTED` (`composition-configuration-not-held`) on upstream, `COMPLETED` on the fork — **and `verdict PASS` on both trees with identical lane summaries**, so the patch opens that lane and moves nothing else |
| evidence | `demo-b/evidence/fork/` — `fixture-verdict-{upstream,fork}.txt`, `gate-{upstream,fork}.log`, `gate-summary-{upstream,fork}.txt` |

**The patch, the pinned tree and the two scripts that build them are deliberately not tracked**
(`demo-b/cake/engine-fork/` is in `.gitignore`): they are Cake internals, and no claim above needs
them. What a reader can check without them is the part that matters — the red→green pair, the two
lane summaries, and the fixtures that define both. Re-deriving the tree from the pin needs the
private checkout; `check-fork.sh` exits `1` with `DRIFT … + 0 patch(es)` when the patch is absent,
so nothing passes silently.

Not upstream, not ratified. Under the rewrite under discussion (one process per slot) the module
half of this finding stops existing; the configuration-staging half remains a real design question.
