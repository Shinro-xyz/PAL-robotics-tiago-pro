## Update: we built the fix in a fork and tested it — the bound is not where the report said

Follow-up with measurements. I forked the engine in our demo repo (**no change to this repository**;
`git status` here is still 0 entries) at `52d692a0` plus **one patch**, and ran the same fixture against
both residents — the copied upstream binary and the patched build.

### 1. The configuration half of this report is fixable, and the fix works

The patch is 2 files in `crates/cake-runtime`:

- `composition.rs`: `LiveGraph::stage_candidate_configurations(&mut self, plan, &Store)` — stages each
  candidate slot's configuration content into the map the transaction resolves against. `Store::get`
  re-hashes, so the bytes held are the bytes the digest names. A digest the store cannot serve is left
  **absent**, so the existing `ConfigurationNotHeld` still fires for it: no new refusal class, no
  fallback.
- `admin_ops.rs`: one call before the transaction is composed, in `apply_candidate` — which is also
  `ReplaceSlot`'s path, so both mutating operations get it.

Measured on the demo fixture (three slots, one configuration value differs):

| resident | `apply-plan` | stops at |
| --- | --- | --- |
| upstream (copied binary) | `ABORTED` | VALIDATED — `composition-configuration-not-held` |
| patched | `ABORTED` | **ACTIVATING** — `composition-incoming-generation-refused` |

`staged=1` (one digest newly read from the store) and VALIDATED passing means the configuration bound
below is genuinely opened by it.

### 2. But it is not sufficient, and the reason is not configuration

The patch only moves the wall. A second, independent bound sits in the module: a composed replacement
brings the incoming generation up **while the retiring one is still live** (the two-generation window),
so `create()` is called twice on one capsule — and the supervisor payload refuses that by design:

```rust
// crates/lekiwi-supervisor/capsule/src/supervisor.rs, create entry
// One declared owned thread means one live instance at a time; a second
// candidate is refused rather than silently sharing the first's thread.
if SUP.instance.load(Ordering::Acquire) != 0 {
    return status::UNAVAILABLE;
}
```

I had to check whether the demo could sidestep it, so I built the shape this issue's report assumed would
work — **capsule per variant**: two end-effector capsules, both admitted at start, the inactive one held
by a spare slot, `replace-slot` between them, and **every configuration byte-identical between the two
Plans** (measured: all four `config_digest` values identical; only the two end-effector capsule digests
exchanged). On the **unpatched** resident it answers:

```text
plan active … resources=4 slots=4
apply-plan B  →  transaction_phase ABORTED
DBG compose at Activating REFUSED: composition-incoming-generation-refused
```

Same refusal, same state. So the asymmetry is not "code is swappable and configuration is not". It is:

> **a slot whose module can hold only one live instance cannot be replaced at all** — the incoming
> generation needs a second instance of the capsule it is moving to, whatever the reason for the move.

microduck never meets this because its swapped modules (`trajectory_*`, `microduck_policy*`) are leaf
compute modules with no child and their own multi-instance support. PAL's swappable unit is a supervised
child, so it inherits the single-instance rule.

Worth noting for the record: I also checked whether the "idle spare" idea from my previous comment helps.
It does — the spare can be given an inert configuration — but it does not matter, because the swap still
needs a second instance of the target capsule. That part of my earlier comment was incomplete.

### 3. What makes this cheap to fix, if you agree with the semantics

Half of the ordering a supervisor needs already exists. Following one changed slot through the code:

| phase | what happens today |
| --- | --- |
| QUIESCING | drain barrier (`composition.rs:1437`) calls `prepare_quiesce`; the module's own thread runs `terminate_child` (stop signal, safe-stop, deadline, reap) and is joined — **the old child is already gone** |
| ACTIVATING | `create()` of the incoming generation — refused, because `SUP.instance` is still set |
| COMMITTING / COMMITTED | snapshot publication, policy rows |
| RETIRING | `reclaim_and_retire` → `deactivate` + `destroy()`; `destroy` is what clears `SUP.instance` |

`destroy()` (`supervisor.rs:1677`) does not stop anything — it closes the log and clears the
registration. It is deferred past the commit because that deferred retirement is exactly what makes an
abort non-destructive.

**Proposal: let `implementation.multi_instance` select the replacement ordering.**

- `multi_instance: true` → today's ordering, unchanged (create-first: no gap, keeps the undo window).
- `multi_instance: false` → **stop-then-start**: after the drain has closed the affected set's gates and
  waited for their guards (`CAKE-UPD-004`, `CAKE-UPD-010` untouched), `deactivate` + `destroy` the
  retiring generation, then `create` the incoming one, and skip its retirement in `RETIRING`.

The flag already means "this module admits one live instance"; it is the natural selector, and it needs
no new ABI field.

Four things that would have to be settled with it, stated so this is not read as a one-line change:

1. **Failure class.** Destroy-first loses the undo. A failure after the destroy leaves the slot *down*;
   recovery is a compensating re-create (capsule still mapped, start-time configuration still held), not
   an undo. `Aborted` and `Failed` already exist as distinct classes — which one a destroy-first refusal
   lands in has to be decided and named, and the record needs to say "slot X down".
2. **Stay inside the drained window.** Moving `destroy` to the start of the transaction would publish
   dangling snapshot addresses. It is only safe after the barrier has drained.
3. **One epoch, still at commit.** There is no incoming instance to point at during the gap; commit must
   remain the single publication, and the failure path must leave the affected slots gated rather than
   re-open them onto dead addresses.
4. `CAKE-UPD-009` fixes the retirement *after* commit, so this is a spec note as well as code.

Estimate: 150–250 lines plus tests in `cake-runtime` and the decisions document — 2–4 days for whoever
owns that crate, which is why it is a proposal and not a PR.

### 4. Why not make the module hold two generations instead

That would leave the engine untouched, but the two generations are **supervised children**: a swap would
run two `robot_state_publisher`/`move_group` sets against one robot at the same time. That is precisely
what the demo must never do, and it is the reason a supervised process wants stop-then-start in the first
place. I think the single-instance guard is correct and the engine ordering is the thing to change.

### 5. Evidence, if you want to check any of this

Everything is in our demo repo (`demo-b/`), reproducible offline:

- `demo-b/cake/engine-fork/FORK.md` — the pin, the patch, and `check-fork.sh`, which byte-compares a
  fresh `git archive <pin>` + patch against the fork tree (proven green on an *empty* patch first, so the
  checker is known good before there is a patch to hide behind).
- `demo-b/cake/engine-fork/0001-stage-candidate-configs.patch` — the patch above, 153 diff lines.
- `demo-b/FINDING-two-bounds-to-a-configuration-swap.md` — both measurements, the code path for each, the
  four options with their costs.
- `demo-b/evidence/fork/` — both fixture verdicts, both gate summaries.

On the gate: `tests/run-all.sh` gives **41 lanes, 34 PASS / 7 FAIL, and a byte-identical
`evidence/gate0/gate/summary.txt` between the unpatched export and the patched tree**, so no lane flips.
The seven failures are environmental on this machine and reproduce on the unmodified tree (an inherited
`/memfd:lp_dma_buf` descriptor from the harness tripping the `sealed_files == 0` assertion — which is why
the run script closes fds above 2 — plus `stop_signal.rs` `prepare_quiesce` SIGABRT, `git ls-files` being
empty inside a `git archive` export, and three selector lanes). I am not claiming a green gate here; I am
claiming the patch changes no lane, which is the claim I can support.

Happy to hand over the patch, or to run any variant of these checks against a branch here if that is more
convenient.
