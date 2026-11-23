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
use std::fs;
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

    // **The committed module ELF, when the source is not here.** The payload's
    // source is Cake internals and is not tracked; the artefact it produces is,
    // so a checkout builds without the private engine tree. This machine has the
    // source, so it takes the branch below and behaves exactly as before — the two
    // paths must agree, and `artifacts/README.md` records how that is checked.
    if !payload.join("Cargo.toml").is_file() {
        let artifact = manifest.join("artifacts/libcake-module-supervisor-1.0.0.so");
        let expected =
            read_sha256(&manifest.join("artifacts/libcake-module-supervisor-1.0.0.sha256"));
        let actual = sha256(&artifact);
        assert_eq!(
            actual,
            expected,
            "the committed module ELF is not the one this repository names: {} hashes to {}\n\
             expected {}. A module whose digest moved is a capsule no resident should admit;\
             rebuild it from the private source rather than editing the hash.",
            artifact.display(),
            actual,
            expected
        );
        println!("cargo:rerun-if-changed={}", artifact.display());
        println!("cargo:rustc-env=CAKE_TIAGO_PAYLOAD={}", artifact.display());
        return;
    }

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

/// The hex digest a `sha256sum`-format file names, first field.
fn read_sha256(path: &Path) -> String {
    let text =
        fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    text.split_whitespace()
        .next()
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| panic!("{} names no digest", path.display()))
}

/// The SHA-256 of a file, lowercase hex.
///
/// Implemented here rather than pulled in: this crate has no build-dependencies
/// and one digest is not worth adding one. Same shape as the digest a resident
/// uses to identify a capsule, and `artifacts/README.md` records the check that
/// it agrees with `sha256sum` on the committed ELF.
fn sha256(path: &Path) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let mut message = bytes.clone();
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut h = state;
        for i in 0..64 {
            let s1 = h[4].rotate_right(6) ^ h[4].rotate_right(11) ^ h[4].rotate_right(25);
            let ch = (h[4] & h[5]) ^ ((!h[4]) & h[6]);
            let t1 = h[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = h[0].rotate_right(2) ^ h[0].rotate_right(13) ^ h[0].rotate_right(22);
            let maj = (h[0] & h[1]) ^ (h[0] & h[2]) ^ (h[1] & h[2]);
            let t2 = s0.wrapping_add(maj);

            h[7] = h[6];
            h[6] = h[5];
            h[5] = h[4];
            h[4] = h[3].wrapping_add(t1);
            h[3] = h[2];
            h[2] = h[1];
            h[1] = h[0];
            h[0] = t1.wrapping_add(t2);
        }
        for (slot, part) in state.iter_mut().zip(h) {
            *slot = slot.wrapping_add(part);
        }
    }

    state.iter().map(|word| format!("{word:08x}")).collect()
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
