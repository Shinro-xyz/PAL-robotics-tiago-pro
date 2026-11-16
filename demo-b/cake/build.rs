//! Builds the forked supervisor payload and hands its path to the crate.
//!
//! This is a much smaller version of `lekiwi-supervisor/build.rs`, and the
//! difference is deliberate: theirs also builds two control ELFs (a second
//! export, a load-time constructor) so its admission selectors have something to
//! refuse. The demo needs no controls, so it builds the payload and nothing else.
//!
//! What is kept identical, because the payload's admissibility depends on it:
//!
//! - **The flags come from a committed file** (`payload/rustflags.txt`),
//!   never assembled here, so the ELF a test loads is the ELF a file describes.
//!   They are `-C panic=abort`, `-nostartfiles`, a version script exporting one
//!   symbol, `-z noexecstack` and `-z now` — CAKE-LOAD-001 and CAKE-ABI-006.
//! - **The payload is built as its own package**, outside this workspace
//!   (`payload/Cargo.toml` declares an empty `[workspace]`), so the freestanding
//!   flags apply to nothing but the payload. Cargo would otherwise apply
//!   `build.rustflags` to build scripts too, and `-nostartfiles` would break this
//!   one's own link.
//! - **`CARGO_ENCODED_RUSTFLAGS` is set for the nested build and every variable
//!   that could silently override it is removed**, the same list
//!   `lekiwi-supervisor/build.rs` removes as `POISONED`.
//! - **Nothing leaves `OUT_DIR`** and nothing touches the network:
//!   `cargo test --offline` is self-contained.
//!
//! The path is passed to the crate through `cargo:rustc-env`, and
//! `src/payload.rs` `include_bytes!`s it at compile time — the T068 lesson: a
//! compiled binary must carry the module, not a path into a build tree.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Variables that would change how the nested build compiles the payload. All
/// but `CARGO_ENCODED_RUSTFLAGS` are removed rather than overridden.
const POISONED: [&str; 8] = [
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "CARGO_BUILD_RUSTFLAGS",
    "CARGO_TARGET_DIR",
    "CARGO_BUILD_TARGET",
    "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER",
    "CARGO_MAKEFLAGS",
];

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let payload = manifest.join("payload");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it"));
    let target_dir = out_dir.join("payload-build");

    for watched in [
        payload.join("src"),
        payload.join("Cargo.toml"),
        payload.join("exports.map"),
        payload.join("rustflags.txt"),
        payload.join("rustflags-aarch64.txt"),
    ] {
        println!("cargo:rerun-if-changed={}", watched.display());
    }

    let mut flags = read_rustflags(&payload.join("rustflags.txt"));
    // The AArch64-only flags, appended exactly as upstream appends them: the
    // outline-atomics default links a `compiler_builtins` object carrying two
    // constructor entries that CAKE-LOAD-001 refuses.
    let target = env::var("TARGET").expect("cargo sets it for build scripts");
    let host = env::var("HOST").expect("cargo sets it for build scripts");
    if target.split('-').next() == Some("aarch64") {
        flags.extend(read_rustflags(&payload.join("rustflags-aarch64.txt")));
    }

    // **The resolved target, forwarded when it is not the host.** Their build
    // script learned this the hard way (T067): a nested build with no `--target`
    // builds for the HOST, so a cross build would embed an x86-64 payload in an
    // aarch64 binary and produce a capsule that cannot load on the target. The
    // forward is conditional for the same reason theirs is: passing a host triple
    // puts cargo in cross mode and moves the module's bytes on a path with no
    // reason to move.
    let forwarded = target != host;

    let cargo = env::var("CARGO").expect("cargo sets it");
    let mut cmd = Command::new(cargo);
    cmd.current_dir(&payload)
        .arg("build")
        .arg("--release")
        .arg("--offline")
        .arg("--target-dir")
        .arg(&target_dir)
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"));
    if forwarded {
        cmd.arg("--target").arg(&target);
    }
    for name in POISONED {
        if name != "CARGO_ENCODED_RUSTFLAGS" {
            cmd.env_remove(name);
        }
    }
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("cannot run cargo for the forked payload: {e}"));
    assert!(
        status.success(),
        "the forked supervisor payload did not build; see payload/README.md for the two-line \
         difference from upstream"
    );

    // `--target` moves cargo's output one directory down, so the path is derived
    // from the same condition the build was given rather than written twice.
    let profile_root = if forwarded {
        target_dir.join(&target)
    } else {
        target_dir.clone()
    };
    let so = profile_root
        .join("release")
        .join("liblekiwi_supervisor_capsule.so");
    assert!(
        so.is_file(),
        "the payload build produced no module ELF at {}",
        so.display()
    );
    println!("cargo:rustc-env=CAKE_TIAGO_PAYLOAD={}", so.display());
}

/// One rustc argument per line, `#` comments and blank lines ignored, joined by
/// the separator `CARGO_ENCODED_RUSTFLAGS` expects.
fn read_rustflags(path: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    text.lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect()
}
