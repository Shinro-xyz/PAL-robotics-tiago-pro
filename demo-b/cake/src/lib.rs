//! Demo B: the TIAGo Pro end effector as an N-slot Cake Plan.
//!
//! # What this crate is
//!
//! One thing: a **Plan builder that takes a set of slots**, where the Cake
//! workspace's own demo builder
//! (`lekiwi_supervisor::demo::build`) is hardwired to one
//! (`lekiwi_supervisor::wire::SLOT_NAME`).
//!
//! Called from theirs, not copied: the configuration encoding
//! (`lekiwi_supervisor::drive::ConfigSpec`), the compiled descriptor
//! (`lekiwi_supervisor::pack::descriptor_bytes`), the rest of the capsule
//! manifest, the Plan model (`cake_plan::model`), the store (`cake_store::Store`)
//! and the target profile (`cake_target::TargetProfile`).
//!
//! Ours: the slot set itself, one capsule per slot (their payload cannot back two
//! slots in one resident — see `crate::capsule`), the per-slot configuration and
//! PERSISTENCE grant, and the payload bytes, which come from
//! [`crate::payload`] — a fork of the supervisor module with one documented
//! behavioural line (`payload/README.md`).
//!
//! # Why one slot per process
//!
//! The supervisor capsule is "one admitted capsule, one registered owned thread,
//! one supervised child" (`lekiwi-supervisor/capsule/src/supervisor.rs`). A
//! transaction over a *set* of processes is therefore a set of instances of that
//! one implementation, each with its own configuration blob and — because the
//! payload refuses a second live instance — its own capsule. No engine crate
//! change and no new slot kind: the shape the G0 answer signs as route B
//! (`pal-findings/G0-ANSWER-2026-10-28.md`), with the capsule count corrected by
//! measurement (`FINDING-n-slots-in-one-resident.md`).
//!
//! # What makes a swap a transaction here
//!
//! Two Plans — A and B — over the same slot set, where **the slots that must not
//! move carry byte-identical configuration**. The engine derives the affected
//! set itself: `cake_runtime`'s closure compares `config_digest` per slot
//! (CAKE-UPD-002) and leaves an unchanged slot alone. Nothing in this crate
//! lists "the affected set"; it lists the slots, and the difference between two
//! lists is the closure's answer. That is the property the demo shows.
//!
//! # The slot identity rule, which the closure depends on
//!
//! A slot's `slot_uuid` is derived from its **name**, not from its position and
//! not from its configuration ([`slot_uuid`]). A name that means the same thing
//! across two Plans must have the same identity in both, or the closure would
//! read a rename as remove-plus-add and the demo would prove the opposite of
//! what it claims.

pub mod capsule;
pub mod config;
pub mod key;
pub mod pal;
pub mod payload;
pub mod ros;
pub mod slots;

pub use slots::{build, slot_uuid, BuildOptions, SlotSet, SlotSpec, Staged};

/// The domain the per-slot `slot_uuid` is derived under. One constant, so the
/// identity of `rsp` cannot drift between two builders or two sessions.
pub const DOMAIN_SLOT: &str = "dev.shinro.tiago.slot";

/// The domain a slot's PERSISTENCE-class resource name is derived under.
pub const DOMAIN_SLOT_RESOURCE: &str = "dev.shinro.tiago.slot.resource";
