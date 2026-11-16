//! The eight event codes the process-supervisor module mints, and the one place
//! they are decided (intake 005 FR-002; Specification 16.2; CAKE-OBS-003).
//!
//! This file is `#![no_std]`-clean and is compiled into both the module payload
//! and the `lekiwi-supervisor` crate beside it (`#[path]`), so the codes the
//! module emits and the codes the test checks against
//! `docs/event-code-registry.md` are one set of constants and not two.
//!
//! # Gate 1 decision (T050, extended T065): the codes, and where in domain 0x05 they sit
//!
//! Specification 16.2 divides `event_code` into a high domain byte and a 24 bit
//! id, names domain `0x05` "module/lifecycle/callback", and publishes no id
//! inside any domain. The Profile's module catalogue (3.1) lists no process
//! supervisor at all, so every id below is this repository's
//! (LK-PROFILE-001 permits Profile-specific module contracts that terminate at
//! the published Cake ABI).
//!
//! They are taken from the **top** of the domain downward, the allocation
//! `fixtures/modules/src/owned_thread.rs` already uses, so that a later
//! additive kernel event allocated from the bottom of domain 0x05 cannot
//! collide with a module code (CAKE-OBS-004). `0x05FFFFFF`, `0x05FFFFFE` and
//! `0x05FFFFFD` are already published to the lifecycle fixture and the T022
//! flood control, so this bead's six start at `0x05FFFFFC` and run downward
//! without a gap.
//!
//! # What these records carry, and what they never carry
//!
//! CAKE-OBS-003: "Flight records MUST contain no arbitrary strings or generic
//! application payload bytes." Every emission this module makes passes a null
//! payload view and puts its counters in the record's own argument words, so
//! the child's output never enters the ring: the ring carries counts and exit
//! facts, and the output itself goes to the bounded module-owned log file in
//! the module's declared PERSISTENCE-class data directory.

/// The registry every code below is published in. Named here so a reader of
/// this file finds the table, and so the supervisor crate's own test can hold
/// the two in step: `docs/event-code-registry.md`.
pub const DOC_REGISTRY: &str = "docs/event-code-registry.md";

/// No code of this module is awaiting publication. The two registry-owning
/// files `crates/cake-flight/tests/event_registry.rs` names carry the same
/// declaration; this one is here for the same reason and is asserted empty by
/// this crate's own test.
pub const PENDING_PUBLICATION: &[&str] = &[];

/// A child process was spawned. `arg0` is the restart ordinal (0 for the
/// first child of an activation), `arg1` the number of spawn attempts this
/// activation has made, including this one.
pub const EVT_SUPERVISOR_CHILD_STARTED: u32 = 0x05FF_FFFC;

/// A child process was reaped. `arg0` is the raw `waitpid(2)` status word, so
/// a child that ended in a signal is distinguishable from one that exited with
/// a code; `arg1` is the restart ordinal that child ran under.
pub const EVT_SUPERVISOR_CHILD_EXITED: u32 = 0x05FF_FFFB;

/// The child's output was accounted for. `arg0` is lines observed, `arg1` is
/// bytes observed, both cumulative over the activation. No output byte is ever
/// carried in the record (CAKE-OBS-003).
pub const EVT_SUPERVISOR_OUTPUT_ACCOUNTED: u32 = 0x05FF_FFFA;

/// The restart bound was reached and the module entered its terminal give-up
/// state. `arg0` is the restart ordinal that reached the bound, `arg1` the
/// configured bound. Emitted exactly once per activation.
pub const EVT_SUPERVISOR_RESTART_BOUND_REACHED: u32 = 0x05FF_FFF9;

/// The module's own health state changed. `arg0` is the new state numeral and
/// `arg1` the previous one, both from `cake_health_v1`'s state vocabulary.
pub const EVT_SUPERVISOR_HEALTH_CHANGED: u32 = 0x05FF_FFF8;

/// A spawn attempt failed before the child ever ran. `arg0` is the platform
/// error number the failing call reported, `arg1` the restart ordinal. A spawn
/// failure is this event plus a FAULTED health state, and never a crash of the
/// resident.
pub const EVT_SUPERVISOR_SPAWN_FAILED: u32 = 0x05FF_FFF7;

/// The post-exit safe-stop command ran to completion for one observed child
/// exit (T065). `arg0` is the raw `waitpid(2)` status word of the safe-stop
/// child itself, so a safe-stop killed at the authored deadline is
/// distinguishable from one that exited on its own; `arg1` is the number of
/// safe-stop runs this activation has completed, including this one. Emitted
/// once per observed exit and never on entering the give-up state.
pub const EVT_SUPERVISOR_SAFE_STOP_RAN: u32 = 0x05FF_FFF6;

/// The post-exit safe-stop command could not be spawned (T065). `arg0` is the
/// platform error number the failing call reported, `arg1` the number of
/// safe-stop spawn failures this activation has seen, including this one. A
/// safe-stop that cannot start is this event plus a FAULTED health state, and
/// never a crash of the resident.
pub const EVT_SUPERVISOR_SAFE_STOP_FAILED: u32 = 0x05FF_FFF5;

/// Every code this module mints, in descending code order, with the constant
/// name the registry row must carry.
pub const MINTED: &[(u32, &str)] = &[
    (EVT_SUPERVISOR_CHILD_STARTED, "EVT_SUPERVISOR_CHILD_STARTED"),
    (EVT_SUPERVISOR_CHILD_EXITED, "EVT_SUPERVISOR_CHILD_EXITED"),
    (
        EVT_SUPERVISOR_OUTPUT_ACCOUNTED,
        "EVT_SUPERVISOR_OUTPUT_ACCOUNTED",
    ),
    (
        EVT_SUPERVISOR_RESTART_BOUND_REACHED,
        "EVT_SUPERVISOR_RESTART_BOUND_REACHED",
    ),
    (
        EVT_SUPERVISOR_HEALTH_CHANGED,
        "EVT_SUPERVISOR_HEALTH_CHANGED",
    ),
    (EVT_SUPERVISOR_SPAWN_FAILED, "EVT_SUPERVISOR_SPAWN_FAILED"),
    (EVT_SUPERVISOR_SAFE_STOP_RAN, "EVT_SUPERVISOR_SAFE_STOP_RAN"),
    (
        EVT_SUPERVISOR_SAFE_STOP_FAILED,
        "EVT_SUPERVISOR_SAFE_STOP_FAILED",
    ),
];

/// **Gate 1 decision (T050).** The most module events one activation may emit
/// before the module stops emitting its own (LK-OBS-001, CAKE-OBS-002).
///
/// The flight ring's module-event quota is half its capacity
/// (`crates/cake-flight/src/ring.rs`), so a module that emitted without a bound
/// of its own could spend the whole module half of a small ring and leave
/// nothing for the other modules of the deployment. This module therefore
/// counts its own emissions and stops at this number, which is below the module
/// quota of the smallest ring the demo configures. The give-up event and the
/// health-changed event that accompanies it are emitted before the budget is
/// consulted, so the two records that say the module stopped supervising can
/// never be the ones the budget drops.
pub const MODULE_EVENT_BUDGET_PER_ACTIVATION: u32 = 24;
