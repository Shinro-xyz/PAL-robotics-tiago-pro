//! Demo B: the TIAGo Pro end effector as an N-slot Cake Plan.
//!
//! # What this crate is
//!
//! One thing: a **Plan builder that takes a set of slots**, where the Cake
//! workspace's own demo builder
//! (`lekiwi_supervisor::demo::build`) is hardwired to one
//! (`lekiwi_supervisor::wire::SLOT_NAME`). Everything else it uses is theirs and
//! is called, not copied: the supervisor capsule and its payload bytes
//! (`lekiwi_supervisor::pack`), the capsule signing path
//! (`lekiwi_supervisor::deploy::signed_demo_capsule`), the configuration
//! encoding (`lekiwi_supervisor::drive::ConfigSpec`), the Plan model
//! (`cake_plan::model`), the store (`cake_store::Store`) and the target profile
//! (`cake_target::TargetProfile`).
//!
//! # Why one slot per process
//!
//! The supervisor capsule is "one admitted capsule, one registered owned thread,
//! one supervised child" (`lekiwi-supervisor/capsule/src/supervisor.rs`). A
//! transaction over a *set* of processes is therefore a set of instances of that
//! one implementation, each with its own configuration blob — the shape the G0
//! answer signs as route B (`pal-findings/G0-ANSWER-2026-10-28.md`): no engine
//! crate changes, no new slot kind, one capsule digest shared by every slot.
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
pub mod payload;
pub mod slots;

pub use slots::{build, slot_uuid, BuildOptions, SlotSet, SlotSpec, Staged};

/// The domain the per-slot `slot_uuid` is derived under. One constant, so the
/// identity of `rsp` cannot drift between two builders or two sessions.
pub const DOMAIN_SLOT: &str = "dev.shinro.tiago.slot";

/// The domain a slot's PERSISTENCE-class resource name is derived under.
pub const DOMAIN_SLOT_RESOURCE: &str = "dev.shinro.tiago.slot.resource";
