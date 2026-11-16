#!/usr/bin/env bash
# verify-descriptor.sh — prove that the authoring form of the supervisor's
# descriptor (`descriptors/supervisor.cmdl`) and the value this demo actually
# embeds in every capsule are the same bytes.
#
# Why this exists: `src/capsule.rs` builds the descriptor in Rust
# (`lekiwi_supervisor::pack::descriptor()` with `multi_instance = true`), so the
# `.cmdl` beside it is documentation unless something checks it. This does:
# `cake-pack` compiles the text form, `tiago-plan descriptor` writes the built
# form, and `cmp` is the verdict. They are equal or this exits 1 and says which
# two digests disagreed.
#
# Needs `cake-pack`, which is not vendored here (it ships inside a Cake release
# bundle). Point at one with CAKE_PACK=/path/to/cake-pack, or have it on PATH.
#
# usage: bash demo-b/cake/verify-descriptor.sh
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$HERE"
CMDL="$CRATE/descriptors/supervisor.cmdl"
PLAN_BIN="$CRATE/target/debug/tiago-plan"

CAKE_PACK="${CAKE_PACK:-$(command -v cake-pack || true)}"
[ -n "$CAKE_PACK" ] && [ -x "$CAKE_PACK" ] || {
    echo "verify-descriptor: no cake-pack (set CAKE_PACK=/path/to/cake-pack)" >&2
    exit 2
}
[ -x "$PLAN_BIN" ] || {
    echo "verify-descriptor: $PLAN_BIN is missing — cargo build --offline first" >&2
    exit 2
}
[ -f "$CMDL" ] || { echo "verify-descriptor: $CMDL is missing" >&2; exit 2; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# The compiled authoring form. The identity file it writes beside the output is
# the compiled implementation id; the demo's capsules carry the id its descriptor
# names, so the value is reported and not compared.
"$CAKE_PACK" descriptor --cmdl "$CMDL" --out "$WORK/from-cmdl.cakedsc" \
    --identity "$WORK/identity.zig" > "$WORK/pack.out" 2>&1 || {
    cat "$WORK/pack.out" >&2
    echo "verify-descriptor: the .cmdl does not compile" >&2
    exit 1
}

# The value the builder embeds.
"$PLAN_BIN" descriptor --out "$WORK/from-builder.cakedsc" > "$WORK/builder.out" 2>&1 || {
    cat "$WORK/builder.out" >&2
    echo "verify-descriptor: tiago-plan could not write its descriptor" >&2
    exit 1
}

if cmp -s "$WORK/from-cmdl.cakedsc" "$WORK/from-builder.cakedsc"; then
    printf 'verify-descriptor: OK — supervisor.cmdl == the embedded descriptor (%s, %s bytes)\n' \
        "$(sha256sum "$WORK/from-cmdl.cakedsc" | cut -d' ' -f1)" \
        "$(wc -c < "$WORK/from-cmdl.cakedsc")"
    exit 0
fi

echo "verify-descriptor: DRIFT — the .cmdl and the embedded descriptor differ:" >&2
sha256sum "$WORK/from-cmdl.cakedsc" "$WORK/from-builder.cakedsc" >&2
cmp "$WORK/from-cmdl.cakedsc" "$WORK/from-builder.cakedsc" >&2 || true
exit 1
