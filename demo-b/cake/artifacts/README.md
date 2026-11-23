# The module ELF — the one Cake artefact this repository carries

**Date:** 23 Nov 2026 · **Owner:** Adil

`libcake-module-supervisor-1.0.0.so` is the supervisor module the demo runs, built from
`shinro-cake/crates/lekiwi-supervisor/capsule/` with **one behavioural line changed** (an instance takes
its identity from the create context's `slot_handle` instead of a counter kept inside its own mapping;
see `demo-b/FINDING-n-slots-in-one-resident.md`). Its **source is not tracked** — `demo-b/cake/payload/`
is in `.gitignore`. This is the replacement that keeps a checkout buildable.

| | |
| --- | --- |
| bytes | 35,008 |
| **sha256** | `2d6466dfda40a7eb53fe05a462468c5888cd33c4bb783f5b426c5746a55c1043` |
| dynamic exports | **one**: `cake_module_entry_v1` (`payload/exports.map` demotes everything else) |
| toolchain | 1.97.1, the pin in `rust-toolchain.toml` |
| flags | `payload/rustflags.txt` (+ `rustflags-aarch64.txt` on aarch64), the committed set `build.rs` applies |
| built | `cargo build --release --offline` in the payload package, `target x86_64-unknown-linux-gnu` |

`build.rs` takes one of two paths and they must agree:

1. **`payload/` present** (this machine) — the nested build runs, as it always did.
2. **`payload/` absent** (a fresh checkout) — this ELF is used, after its sha256 is checked against
   `libcake-module-supervisor-1.0.0.sha256`. A digest that moved is refused with a message that says to
   rebuild rather than edit the hash. The digest is computed in `build.rs` without a dependency and
   agrees with `sha256sum` on this file.

## The equivalence check, run 23 Nov 2026

Both branches, same out-dir, `tiago-plan build --gate-fixture-key --set stub-a`:

| branch | plan digest | plan bytes |
| --- | --- | --- |
| source (`payload/` present) | `79bbe8389469328681e813cebefb2b9cbc3a0578097fc88b0b8eb614cb4a2f41` | `d5b5abb4e1df22ea8aa6e7ea174316694286f6e097435b4c17a6b366cd8d0b3b` |
| committed ELF (`payload/` absent) | *same* | *same* |

The capsules are byte-identical too (`d4ace95ad13226a3a0d7d3fc61e59c3f65923059ddbe390462ca8ac71a56777e`,
39,208 bytes each). A differing `--out-dir` alone moves the plan digest, because the plan records each
slot's artefact path; that is the only reason the first comparison differed, and it is worth knowing
before anyone reads a digest as content.

## What this buys, and what it costs

A clone builds `tiago-demo` and produces plans and capsules without the private engine tree, which no
earlier revision of this repository could do. What it costs: the fork can no longer be *reviewed* as a
one-line diff — it is described in prose and identified by hash. Rebuilding it needs the private source.
