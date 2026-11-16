# STATE — Demo B, what exists and where the wall is

Date: 16 Nov 2026 · Owner: Adil · One page, current as of the last commit.

```text
═══ 1. WHAT EXISTS, AND WHERE ═══════════════════════════════════════════════════

  ~/exchange/demo-b/cake/                        shinro-cake  (READ-ONLY — never written)
  ├─ generate.sh ─────────► CAKE_ROOT ────────►  crates/cake-{plan,store,runtime,
  │   writes Cargo.toml + .cargo/config.toml      admission,target,artifact,capsule,
  │   copies plan-resident, admin-probe           descriptor}
  │   (+ bin/sha256.txt)                          crates/lekiwi-supervisor
  │                                                 └─ build.rs assembles the
  ├─ Cargo.toml.tmpl ── path deps (read-only) ─►         capsule payload in OUR OUT_DIR
  │                                                 vendor/  ← every dep, committed
  ├─ build.rs ── nested `cargo build --offline` ─┐
  │              flags from payload/rustflags.txt│
  ├─ payload/  ←──── THE FORK, 2 lines ──────────┘
  │     supervisor.rs :  ctx.slot_handle   (was a mapping-local counter)
  │     lib.rs        :  one lint allow, so the copy stays byte-identical
  │
  ├─ src/slots.rs    N-slot Plan builder   (uuid ← slot name, config, grant)
  ├─ src/config.rs   per-slot blob, their own ConfigSpec schema
  ├─ src/capsule.rs  one capsule per slot: their descriptor, our multi_instance
  ├─ src/key.rs      their key grammar, our seed parse
  ├─ src/payload.rs  include_bytes! the built ELF  (T068 rule)
  ├─ src/bin/tiago-plan.rs   build │ diff
  └─ tests/{plan.rs, fixture-swap.sh}

═══ 2. WHAT RUNS, MEASURED ══════════════════════════════════════════════════════

  plan-resident  (copied binary · signature_policy=require · epoch 2 · 3 resources)
   │
   │  slot keeper        cap 83d40ccd…  cfg c450959e…  ──fork──► child 673135
   │  slot end-effector  cap 73dba96f…  cfg 6c38abfe…  ──fork──► child 673132
   │  slot witness       cap 013743b5…  cfg …          ──fork──► child 673133
   │
   │  one capsule per slot  ·  one config per slot  ·  one granted dir per slot
   │  every slot at generation 1, every child live, three distinct PIDs
   │
   ├─ apply-plan  A ──► A   (candidate identical) ·············· COMPLETED ✅
   └─ apply-plan  A ──► A'  (ONE env byte, one slot) ············ ABORTED   ✘
                                                               │
        nothing moved · no half-generation · resident healthy  │
        reason: composition-configuration-not-held ◄───────────┘

  shutdown: drained=3 live=3 quiesce_calls=3 barrier_violations=0

═══ 3. THE BOUNDARY, AND WHY MICRODUCK CROSSED IT AND WE DON'T ══════════════════

                          ┌──────────────────────────────────────────────┐
   a slot's behaviour     │  slot  =  ( capsule , configuration )        │
   is the pair:           └──────────────────────────────────────────────┘
                                  │                │
              what a committed    │                │   refused: not in the
              transaction MAY     │                │   process's startup map
              change, and only    ▼                ▼   (AdmitCapsule unimplemented)
              among capsules   ┌──────────┐   ┌───────────────┐
              already held     │ capsule  │   │ configuration │
                               └──────────┘   └───────────────┘
                                    ✅                ✘

   microduck   trajectory data COMPILED INTO the capsule
               spare_<S> staged at start → replacement already held
               both slots share ONE config              → nothing changes but code
                                                        ✔ replace-slot = COMPLETED

   PAL         the end effector IS the child command line
               (end_effector_right:=<value>)            → the config must change
               a spare slot would have to RUN → 2nd live robot_state_publisher
                                                        ✘ ConfigurationNotHeld

              microduck swaps code.  PAL swaps a parameter.
              Cake's transaction does code.  ← issue #47, part 2

═══ 4. STATUS ═══════════════════════════════════════════════════════════════════

  measured green   N-slot builder · per-slot capsule/config/grant · admission under
                   require · 3-slot activation · clean shutdown · preview reports the
                   closure · no-op apply commits · cargo test 9/9, offline, 12 s
  measured red     any candidate that changes configuration → ABORTED (by design)
  sent upstream    shinro-cake#47 (payload handle + config staging) + microduck comment
  blocked on       1–3 engine days for config staging, or route A, or a capsule-shaped
                   member for the PAL session meanwhile
  untouched        shinro-cake (git status: 0 entries)
```

## Reproducing the green half

```bash
cd demo-b/cake
./generate.sh                 # CAKE_ROOT=… to override detection
cargo test --offline          # 9 tests, no network
./tests/fixture-swap.sh --resident upstream   # exit 3: ABORTED at VALIDATED
```

## Part 1.5 — the validation fork (branch `demo-b/engine-fork-f47`)

The `#47` fix was built and tested here, not sent upstream blind. Outcome, measured:

| what | result |
| --- | --- |
| fork tree = upstream `52d692a0` + one patch | `engine-fork/check-fork.sh` green; `--materialise` rebuilds in 2.4 s |
| the patch | 2 files, 153 diff lines: `LiveGraph::stage_candidate_configurations` + one call site in `apply_candidate` (which also serves `ReplaceSlot`) |
| fork's own suite | `cargo test -p cake-runtime`: **177/177** green, including the new staging test |
| fork resident | `bin/plan-resident-fork`, sha256 `b13b7c40…`, built offline in 51 s, reproducible from the materialised tree |
| fixture, upstream | `exit 3`, `ABORTED` at **VALIDATED** — `composition-configuration-not-held` |
| fixture, fork | `exit 3`, `ABORTED` at **ACTIVATING** — `composition-incoming-generation-refused`, with `staged=1` and VALIDATED passing |
| canonical gate, both trees | `run-gate.sh` × 2, 39 lanes each, `summary.txt` **byte-identical**; 32 PASS, 7 fail on both for environmental reasons named in `evidence/fork/gate-*.log` |

**The finding this produced:** a configuration swap has **two** bounds. Staging opens the engine's
(`VALIDATED` passes, measured) and the swap then meets the module's: the two-generation window needs
`create()` twice on one capsule and the supervisor payload refuses a second live instance by design
(CAKE-ABI-014, `if SUP.instance != 0`). Write-up with the four routes and their costs:
`FINDING-two-bounds-to-a-configuration-swap.md`. The route that commits on this build is
capsule-per-variant (`replace-slot` among already-held capsules — microduck's own shape), and it needs
no engine change at all.

```bash
cd demo-b/cake
bash engine-fork/check-fork.sh               # fork == pin + 1 patch
bash engine-fork/check-fork.sh --materialise # rebuild the tree from the patch
./tests/fixture-swap.sh --resident fork      # exit 3 at ACTIVATING (the second bound)
bash engine-fork/run-gate.sh engine-fork/shinro-cake /tmp/gate.log  # 39 lanes, clean fd table
```

`tests/fixture-swap.sh` is expected to FAIL today on **both** residents, at different steps:
on the copied upstream resident the apply aborts at VALIDATED (`configuration-not-held`), and on
`plan-resident-fork` it aborts at ACTIVATING (`incoming-generation-refused`) after the staging step
measuredly ran. That second failure *is* `FINDING-two-bounds-to-a-configuration-swap.md`.

## The documents this page indexes

| File | What it answers |
| --- | --- |
| `FINDING-n-slots-in-one-resident.md` | why one capsule cannot back two slots, and the one-line fix |
| `FINDING-configuration-not-held.md` | why a configuration change cannot commit, and why microduck's shape does not transfer |
| `FINDING-two-bounds-to-a-configuration-swap.md` | **what the fix uncovers**: staging is necessary and not sufficient; the module's one-live-instance guard is the second bound |
| `cake/engine-fork/FORK.md` | the fork: pinned base, the one patch, how the tree is rebuilt and verified |
| `cake/engine-fork/0001-stage-candidate-configs.patch` | the fix itself, as applied and tested |
| `cake/engine-fork/run-gate.sh` | the canonical gate with a clean fd table (why that is needed is in the script) |
| `evidence/fork/` | both gate summaries and logs, both fixture verdicts |
| `evidence/` | the resident and probe outputs the earlier findings cite, committed |
| `ISSUE-cake-2026-11-16.md` | the report sent upstream as [shinro-cake#47](https://github.com/Shinro-xyz/shinro-cake/issues/47) |
| `../ledger.md` | the plan, its status log, and the open decisions |
| `../pal-findings/TIMING-swap-vs-relaunch.md` | criterion 4's numbers from the shell rehearsal |
