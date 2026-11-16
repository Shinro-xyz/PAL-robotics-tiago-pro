# FORK — the engine, at one pinned commit plus one patch

Date: 16 Nov 2026 · Owner: Adil · Branch: `demo-b/engine-fork-f47`
Answers: [`demo-b/FINDING-configuration-not-held.md`](../../FINDING-configuration-not-held.md),
[`shinro-cake#47`](https://github.com/Shinro-xyz/shinro-cake/issues/47)

## What this directory is

A **validation fork**, not a substitute engine. Its deliverable is a test result:

> the same fixture, the same store, two residents, two verdicts —
> `ABORTED` (`composition-configuration-not-held`) on upstream, `COMPLETED` on the fork —
> plus the canonical gate (`tests/run-all.sh`, FR-001) reaching `verdict PASS` on **both**
> trees with identical lane summaries.

That second half is the specification claim: the patch opens the configuration lane and
preserves every other Cake invariant, as a diff of two deterministic lane reports rather than an
assertion.

## The pinned base

| field | value |
| --- | --- |
| repository | `shinro-cake` (`/mnt/E/github-projects/shinro-repos/shinro-cake`) |
| commit | `52d692a019aea0e56830e360f9c5c91fdb2f0bbe` |
| working tree at pin time | clean (`git status --porcelain` → 0 entries) |
| toolchain | `rustc`/`cargo` **1.97.1**, `zig` **0.16.0**, `cargo-zigbuild` **0.23.0**, `rustfmt` |
| tracked files | 2523 (23 MB without `.git`, `vendor/` excluded from this count's build cost) |

Every later check measures against that sha, never against "today's tree".

## The fork rule

`shinro-cake/` in this directory is **upstream at the pinned commit plus exactly one patch file,
nothing else.** `shinro-cake`'s own checkout is never written to — not by a build, not by a test,
not by this directory.

That tree is **not tracked and normally not present**: it is derived data, 120 MB, and one command
rebuilds it byte-identically from the two small files beside it (2.4 s, measured):

```bash
bash demo-b/cake/engine-fork/check-fork.sh --materialise   # pin + patch -> shinro-cake/
bash demo-b/cake/engine-fork/check-fork.sh                 # verify it is still exactly that
```

What the demo runs is the **built binary**, `../bin/plan-resident-fork` (sha256 in `../bin/sha256.txt`),
so removing the tree takes nothing away from a run.

## Why a fork at all

Upstream states the bound openly (`crates/cake-runtime/src/composition.rs:52-59`: no `AdmitCapsule`,
"that bound is stated here rather than worked around"), so the fix is not a bug repair — it is a
proposal whose cost upstream has to price. A tested patch with a red→green pair and a green gate is
a different ask from a finding document.

**Not in this patch:** the capsule half (`AdmitCapsule`, op 108). The demo's slot set shares capsule
digests across Plans A and B by construction (a capsule's identity derives from the slot's **name** —
`demo-b/cake/src/slots.rs:26`), so `CapsuleNotAdmitted` never fires and the capsule bound stays
exactly as upstream wrote it.

## Steps

| step | artifact | check |
| --- | --- | --- |
| F.1 | this file | sha exists upstream; upstream `git status` 0 entries |
| F.2 | `shinro-cake/`, `check-fork.sh` | checker passes on an empty patch |
| F.3 | `0001-stage-candidate-configs.patch` | `cargo test --offline` green in the fork; ≤ 4 files, ≤ ~180 lines |
| F.4 | `../bin/plan-resident-fork` | recorded in `../bin/sha256.txt` next to the upstream binary |
| F.5 | `../tests/fixture-swap.sh` × 2 residents | red on upstream, green on fork, both asserted |
| F.6 | `../../evidence/fork/gate-*` | `verdict PASS` both trees; summary diff empty |
| F.7 | the #47 comment | patch byte-identical to this repo's copy |

## Result (16 Nov, measured)

| step | outcome |
| --- | --- |
| F.1 | pin `52d692a019aea0e56830e360f9c5c91fdb2f0bbe`, upstream checkout clean at pin time |
| F.2 | `check-fork.sh` green on an **empty** patch first, green again after the patch; `--materialise` rebuilds the tree in 2.4 s |
| F.3 | 2 files, 153 diff lines (103 changed); `cargo test -p cake-runtime` **177/177** green, including the new staging unit test |
| F.4 | `plan-resident-fork` built offline in 51 s, sha256 `b13b7c40becd906911bf15306bc66c2c52f93a70045ea4450f552918ac914592`; byte-identical on a rebuild from a materialised tree |
| F.5 | **red on upstream, and still red on the fork — at a different step.** Upstream abort: VALIDATED, `composition-configuration-not-held`. Fork abort: ACTIVATING, `composition-incoming-generation-refused`, with the staging step measured (`staged=1`) and VALIDATED passing |
| F.6 | two gate runs, upstream export vs this tree; see `../work/gate-*.log` and `../work/gate-*/evidence/gate0/gate/summary.txt` |
| F.7 | **not sent** — the ask changed shape when F.5 measured a second bound (see the finding) |

**Verdict on the question this directory exists to answer:** the configuration-staging fix is
*necessary and not sufficient*. It opens the engine's configuration bound (measured) and the swap then
stops at the module's one-live-instance-per-capsule guard (measured, with the payload source cited).
`../FINDING-two-bounds-to-a-configuration-swap.md` carries the two bounds and the four routes, and the
route that commits on this build is the capsule-per-variant one — no engine change required.
