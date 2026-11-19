# Finding — the engine refuses a Plan and does not say why

**Date:** 19 Nov 2026 · **Owner:** Adil · **Status:** **measured** (host fixture with two store roots, then in the container: the
`engine-refusal` / `refusal-nothing-moved` rows in `runs/cake-swap-{24,27,29}/record.jsonl`) ·
**Answers:** the criterion-3 gap, from the engine's side

## The claim

Cake **does** refuse a Plan it cannot honour, before a single child is touched — `transaction_phase
ABORTED`, no generation advanced, the active Plan record unchanged, every PID the same. What it does
**not** do is say what was wrong. The admin response carries a phase; the flight ring carries
`EVT_TXN_TRANSITION`, which is a *state*, not a cause. There is no `refusal`/`reason` line of the kind
`RequestRollback` returns (`refusal_code 113` = `TargetNotDurable`).

So "the record names the failed check" is true of **our** record and not of **the engine's**. That is
the same shape as every other finding in this set: the transaction machinery is there, the semantics
around it are ours.

## How it was measured

Two candidates, both on the fork resident with stub children (no ROS, no container):

| candidate | what the engine answered |
| --- | --- |
| a Plan of the **same slots built into a different store root** — a configuration this resident was never given (the #47 bound, `cake/engine-fork/`) | `status ok` · `transaction_phase ABORTED` · generations `step:1 witness:1` before **and** after · `plan_digest` still Plan A's |
| a Plan with a **different slot set** (`oneshot-a` → `stub-two`, i.e. Add/Remove, which `executable_action` refuses by design) | `status ok` · `transaction_phase ABORTED` · nothing moved (same shape) |

Neither printed a `refusal`/`reason` line, and the resident's own stdout said nothing at all about the
aborted apply. The flight ring for the first candidate, in order:

```text
event=0x03000008  EVT_TXN_CLOSURE_COMPUTED    arg0=2 (members) arg1=2 (quiesce-required)
event=0x03000009  EVT_TXN_CLOSURE_MEMBER      subject=<slot handle>   ×2
event=0x03000006  EVT_TXN_TRANSITION          arg0=1 arg1=11
event=0x0b00000b                              arg0=106 (ApplyPlan) arg1=0
```

`0x03000006` is the committed transition table saying the transaction entered *a* state
(`docs/event-code-registry.md`); which state, and why it stopped there, is not in the event. The cause
was named in an earlier session only by an **instrumented** fork build that printed
`DBG compose at Activating REFUSED: composition-incoming-generation-refused`
(`FINDING-two-bounds-to-a-configuration-swap.md`) — i.e. by a debug line that the shipped binary does
not have.

## What it changes

- **`run-swap.sh` records the silence as a row, not a claim.** `engine-refusal` asserts
  `transaction_phase=ABORTED` and says in its own detail that the cause is not named;
  `refusal-nothing-moved` asserts the property that *is* worth showing (generations, active plan and
  `gzserver` PID all unchanged), because "nothing moved" is what Module Manager cannot promise when a
  list of modules fails halfway.
- **The criterion-3 sentence stays as it is.** The failed check is named by our helpers' verdicts
  (`missing=criterion_three_absent_controller`) and by the driver's record row — not by Cake, and not
  by a refusal code.
- **A small upstream ask**, in the same thread as #47 and the drain-bound note: an aborted apply should
  carry the typed refusal the engine already knows internally — the stage it stopped at and the rule it
  failed — in the admin response and in one ring event, the way `RequestRollback` already does with
  `refusal_code`. Without it, a control layer above Cake must reconstruct the cause from its own
  predicates, which is exactly the shape this demo had to adopt.

## What it does not say

- It does not say the engine failed to refuse. It refused, promptly, with nothing moved, in both cases.
- It does not say the ring is useless: the closure rows (`0x03000008`/`0x09`) are what makes the
  affected set auditable, and they were used for criteria 1–2. The gap is narrow and specific: the
  *reason* for a refusal.
- `[unverified]`: whether a spec-12.4 admission refusal at **apply** time (rather than at start) is
  reported with its label. Both refusals above happen in the transaction, after admission; the startup
  path *is* named (`plan plan-target-profile-mismatch` on the microduck binary).

## Reproducing

```bash
# the host fixture, no ROS, ~10 s: two store roots, one resident, one refused apply
bash /tmp/refusal-probe.sh          # scratch probe written 19 Nov; same shape is in run-swap.sh §1c
# the container run, where the row lands in the record
./demo-b/run-swap.sh                 # rows: engine-refusal, refusal-nothing-moved
```
