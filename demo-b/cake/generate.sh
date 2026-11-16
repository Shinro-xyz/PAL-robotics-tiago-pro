#!/usr/bin/env bash
# Write the two build files this crate needs, with the Cake checkout's absolute
# path substituted in.
#
# Why generated and not committed: Cargo's `[dependencies] path = …` and the
# vendored-source `directory = …` both take a literal path, and this demo lives
# in `~/exchange` while the Cake workspace lives wherever it was cloned. A
# committed Cargo.toml would either hardcode one machine's layout or carry a
# relative path that only works if the two repositories are siblings. So the
# tracked files are `Cargo.toml.tmpl` and `cargo-config.toml.tmpl`, and this
# script fills in the one variable.
#
# Nothing here writes to the Cake checkout. Every path is read-only.
#
# usage: ./generate.sh [--cake-root PATH]
# env:   CAKE_ROOT  the Cake workspace root (takes precedence over detection)
set -eu

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

root="${CAKE_ROOT:-}"
if [ "${1:-}" = "--cake-root" ]; then
    root="${2:?--cake-root needs a path}"
elif [ "${1:-}" = "-h" ] || [ "${1:-}" = "--help" ]; then
    sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    exit 0
fi

# Detection order, and why this order: an explicit choice first, then the layout
# this box actually uses, then the sibling layout a fresh clone would have, then
# a loud last resort. A wrong guess fails at the check below rather than at
# some later cargo error naming a missing crate.
if [ -z "$root" ]; then
    for candidate in \
        "$(cd "$HERE/../.." && pwd)/shinro-cake" \
        "$HOME/github-projects/shinro-cake" \
        "/mnt/E/github-projects/shinro-repos/shinro-cake"
    do
        if [ -d "$candidate/crates/cake-plan" ]; then root="$candidate"; break; fi
    done
fi

if [ -z "$root" ] || [ ! -d "$root/crates/cake-plan" ]; then
    cat >&2 <<'MSG'
cannot find the Cake workspace: no --cake-root, no CAKE_ROOT, and none of the
known layouts has crates/cake-plan. Set it explicitly:

    CAKE_ROOT=/path/to/shinro-cake ./generate.sh
MSG
    exit 1
fi

root="$(cd "$root" && pwd)"
vendor="$root/vendor"
if [ ! -d "$vendor/sha2" ]; then
    echo "ERROR: $vendor is not a vendored source tree (no sha2/) — the Cake checkout looks incomplete" >&2
    exit 1
fi

# The two files, from the two templates. `|` as the sed delimiter because paths
# contain `/`; the paths themselves are the only substitutions.
sed "s|@CAKE_ROOT@|$root|g" "$HERE/Cargo.toml.tmpl" > "$HERE/Cargo.toml"
mkdir -p "$HERE/.cargo"
sed "s|@CAKE_ROOT@|$root|g" "$HERE/cargo-config.toml.tmpl" > "$HERE/.cargo/config.toml"

# The binaries the demo runs: copied once, never built here, identity recorded so
# a refusal later is attributable to the copy or the capsule, not to both.
mkdir -p "$HERE/bin"
for bin in plan-resident admin-probe; do
    src="$root/target/release/$bin"
    if [ ! -f "$src" ]; then
        echo "ERROR: $src is missing — build it in the Cake checkout first:" >&2
        echo "       (cd $root && cargo build --release --bin $bin)" >&2
        exit 1
    fi
    cp -f "$src" "$HERE/bin/$bin"
    chmod +x "$HERE/bin/$bin"
done
( cd "$HERE/bin" && sha256sum plan-resident admin-probe > sha256.txt )

echo "cake root:   $root"
echo "wrote:       $HERE/Cargo.toml"
echo "wrote:       $HERE/.cargo/config.toml"
echo "copied:      $HERE/bin/{plan-resident,admin-probe} (+ sha256.txt)"
echo
echo "next: cargo test --offline   (in $HERE)"
