//! The payload bytes this demo packages, embedded at compile time.
//!
//! `build.rs` compiles `payload/` — the fork of the supervisor module described
//! in `payload/README.md` — into this crate's `OUT_DIR`, and rustc reads the ELF
//! in here. Embedding rather than reading at run time is the workspace's own
//! T068 rule: a binary must carry the module it packages, not a path into the
//! build tree it came from, or the artifact only works on the machine that built
//! it.
//!
//! The path is the one `build.rs` emits; a missing file is a build failure here,
//! not a run-time surprise.

/// The module ELF, as built.
static PAYLOAD: &[u8] = include_bytes!(env!("CAKE_TIAGO_PAYLOAD"));

/// The payload bytes.
#[must_use]
pub fn elf_bytes() -> Vec<u8> {
    PAYLOAD.to_vec()
}

/// The path the payload was built at, for diagnostics only. Nothing reads it at
/// run time.
#[must_use]
pub fn build_path() -> &'static str {
    env!("CAKE_TIAGO_PAYLOAD")
}
