# The payload, forked — and exactly how far

This directory is a **copy** of
`shinro-cake/crates/lekiwi-supervisor/capsule/`, taken 16 Nov 2026, with two
documented changes. It is not upstream, it is not ratified, and the demo says so
wherever it names the module.

## Why a fork at all

The upstream payload cannot be instantiated twice in one resident, and Demo B
needs a set of supervised ROS processes under one transaction. See
`../FINDING-n-slots-in-one-resident.md` for the measurement and the code path.
The short version:

- `supervisor::create` mints its instance handle from
  `SUP.handles_minted.fetch_add(1)`, a counter **inside this mapping**.
- Each capsule copy is its own mapping (`memfd` + `dlopen` per instance), so the
  counter restarts at 1 and **every instance mints the same handle**.
- The engine takes that handle as the instance's identity and keys published
  ports by it (`cake-epoch/src/domain.rs`), so the second instance's publication
  is refused as `AlreadyPublished` and the whole generation is torn down:
  `reason=port-refused stage=publish_pointers`.

The engine already hands each slot a unique handle in the create context
(`cake_create_context_v1::slot_handle`, `cake-abi/src/types.rs:226`). The fork
uses it.

## The complete diff against upstream

Two changes, and they are the whole of it — verify with `diff -r` against a
fresh checkout of `crates/lekiwi-supervisor/capsule/`:

**1. `src/supervisor.rs`, in `create` — the behavioural change.**

```diff
-    let ordinal = SUP.handles_minted.fetch_add(1, Ordering::AcqRel) + 1;
+    let _ = SUP.handles_minted.fetch_add(1, Ordering::AcqRel);
+    let ordinal = ctx.slot_handle;
     let handle = (INSTANCE_HANDLE_TAG << INSTANCE_HANDLE_TAG_SHIFT) | ordinal;
```

The tag bits are kept, so the handle still says which module minted it; only the
ordinal's source moves. The engine's slot handles are small monotonic values
(`bindings.rs::mint` starts at 1), so they cannot reach the tag bits at shift 48.

**2. `src/lib.rs` — one lint allow, no behaviour.**

```diff
+#![allow(unsafe_op_in_unsafe_fn)]
```

Upstream is edition 2021, where that lint is allow-by-default and the crate
compiles untouched. The allow exists so this copy stays byte-identical apart from
change 1: rewriting ten `unsafe fn` bodies into edition-2024 style would turn a
one-line fork into an unreviewable one.

## What is *not* changed, and why that matters

The ABI it implements, the configuration schema it decodes
(`dev.shinro.lekiwi.supervisor.config/2`), the process supervision it performs
(fork, `PDEATHSIG`, restart bound, terminate deadline, safe-stop, accounting), the
freestanding flags in `rustflags.txt` and the one exported symbol in
`exports.map` are upstream's, byte for byte. So the demo's claims about *what
Cake does around the module* — the Plan, the closure, the epoch, the rollback,
the record — are claims about unmodified Cake. Only the module's idea of its own
identity is ours.

## The upstream ask this represents

One line, in a file they own, justified by their own ABI: mint the handle from
`ctx.slot_handle`. If that lands upstream, this directory is deleted and
`../Cargo.toml.tmpl` goes back to `lekiwi_supervisor::pack::elf_bytes()` — a
one-line change in `../src/capsule.rs` (see its own module docs).

## Building

`../build.rs` compiles this package the way upstream's build script does: a
nested `cargo build --release --offline` with `CARGO_ENCODED_RUSTFLAGS` read from
`rustflags.txt`, artifacts under this crate's `OUT_DIR`, nothing written here and
nothing fetched. The package declares its own `[workspace]`, so it is never
folded into the demo crate's workspace and the freestanding flags cannot leak
into the rest of the build.
