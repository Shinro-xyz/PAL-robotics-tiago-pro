//! The capsule, packaged here rather than in the Cake workspace, **one per
//! slot**.
//!
//! # What is theirs and what is ours
//!
//! Theirs, called and not copied: the compiled descriptor
//! (`lekiwi_supervisor::pack::descriptor_bytes`), the manifest's other fields
//! (`pack::manifest`), the signing primitive (`cake_capsule::build`). Ours: the
//! payload bytes — a **fork of their module** with one behavioural line changed,
//! documented in `payload/README.md` — the manifest's `build_id`, which must
//! differ per slot, and the fact that we package at all.
//!
//! # Why one capsule per slot, and not one shared by all
//!
//! The workspace's descriptor declares the supervisor single-instance
//! (`lekiwi-supervisor/src/pack.rs:110`, `multi_instance: false`), and that
//! declaration is *honest* — the payload enforces it:
//!
//! ```text
//! capsule/src/supervisor.rs:1386
//!     if SUP.instance.load(Ordering::Acquire) != 0 {
//!         return status::UNAVAILABLE;   // one live instance at a time
//! ```
//!
//! `cake_runtime` loads **one module per capsule** and lets several slots select
//! it, so two slots on one capsule would share one mapping, one `static SUP`, and
//! the second `create` would be refused. Measured on 16 Nov 2026, both ways
//! round: a Plan with three slots on one capsule is refused before it starts
//! (`plan non-multi-instance-selected-twice`, graph.rs:158, CAKE-INST-002), and a
//! Plan that talked the descriptor into `multi_instance: true` got one `create`
//! and then `module-status stage=create` — the payload's own `UNAVAILABLE`.
//!
//! **The fork fixes the identity, and this demo still gives each slot its own
//! capsule.** The payload now mints its handle from the engine's per-slot handle,
//! so two instances of it would be distinct — but a per-slot capsule costs one
//! ~31 KB copy (measured) and keeps the store, the manifest and the record
//! showing which slot a module belongs to. Both properties are tested: the
//! fixture swap asserts distinct capsule digests per slot and stable ones per
//! slot across Plans.
//!
//! # The identity rule
//!
//! `build_id` is derived from the **slot name**, not from a position in a list.
//! A capsule's identity is part of what the closure compares (CAKE-UPD-002: code
//! or configuration change ⇒ new generation), so "`rsp` in Plan A is `rsp` in
//! Plan B" has to hold at the capsule level too — otherwise every slot would look
//! changed on every apply and the demo would show nothing.

use cake_capsule::CapsuleParts;
use cake_target::TargetProfile;

use lekiwi_supervisor::pack;

use crate::key::Key;

/// The domain a slot's capsule `build_id` is derived under.
const DOMAIN_BUILD: &str = "dev.shinro.tiago.slot-build";

/// The `build_id` one slot's capsule carries.
///
/// Opaque by Specification 11.1 — `cake_capsule` reads it as sixteen bytes and no
/// admission rule looks inside it — so deriving it from the slot's name is the
/// whole of its job: stable for a slot across Plans, distinct between slots.
#[must_use]
pub fn build_id(slot: &str) -> [u8; 16] {
    let digest = cake_artifact::sha256(format!("{DOMAIN_BUILD}/{slot}").as_bytes());
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

/// The descriptor this demo compiles into every capsule.
///
/// Theirs field for field, with `multi_instance: true` — which is now a true
/// statement about the payload, because our fork mints a unique handle per
/// instance. Upstream's `false` stays correct for upstream's payload.
#[must_use]
pub fn descriptor() -> cake_descriptor::source::SourceDescriptor {
    let mut descriptor = pack::descriptor();
    descriptor.implementation.multi_instance = true;
    descriptor
}

/// The compiled descriptor bytes.
///
/// # Panics
/// When the descriptor does not compile — an authoring error in this file.
#[must_use]
pub fn descriptor_bytes() -> Vec<u8> {
    descriptor()
        .compile()
        .expect("the demo supervisor descriptor must compile")
}

/// The manifest one slot's capsule carries: theirs, with our `build_id`.
#[must_use]
pub fn manifest(profile: &TargetProfile, slot: &str) -> cake_capsule::Manifest {
    let mut manifest = pack::manifest(profile);
    manifest.build_id = build_id(slot);
    manifest
}

/// The signed capsule for one slot: their payload, their descriptor, its own
/// identity.
#[must_use]
pub fn signed_capsule(profile: &TargetProfile, slot: &str, key: &Key) -> Vec<u8> {
    cake_capsule::build(&CapsuleParts {
        manifest: manifest(profile, slot),
        descriptor_bytes: descriptor_bytes(),
        elf_bytes: crate::payload::elf_bytes(),
        signing_seed: Some(key.seed()),
    })
}
