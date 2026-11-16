//! The per-slot configuration blob: what one supervisor instance is told.
//!
//! The encoding is not ours — it is `lekiwi_supervisor::drive::ConfigSpec`,
//! the schema the supervisor capsule already decodes
//! (`dev.shinro.lekiwi.supervisor.config/2`). This module only decides what goes
//! in it for a TIAGo Pro slot.
//!
//! # The one field that does the transaction's work
//!
//! `argv` and `env` are the configuration's identity, and the configuration's
//! identity is its digest. So a slot whose child command is identical across two
//! Plans gets an identical digest and the closure leaves it alone; a slot whose
//! child is told a different end effector gets a different digest and is
//! recreated. Nothing here decides which slots change — that is
//! `cake_runtime`'s closure reading these blobs.
//!
//! # The identity is deployment-local, and that is not a defect to hide
//!
//! The blob also carries the child's `working_directory`, an **absolute host
//! path** the module `chdir`s to before `exec`. The schema refuses an empty one
//! (`wire::decode` returns `ConfigRefusal::Malformed`), so it cannot be left out,
//! and two builds of the same slot into **different output directories** therefore
//! carry different digests even though the slot means the same thing.
//!
//! What follows, stated so nobody is surprised by it:
//!
//! - Two Plans that are meant to be compared — the two sides of a swap — must be
//!   built into the **same** deployment root. `tests/fixture-swap.sh` does.
//! - "Unchanged" is a statement about one deployment, not about a slot's meaning
//!   in the abstract. `tests/plan.rs` pins both halves: same root agrees, a
//!   different root differs.
//!
//! The alternative — deriving a path from the deployment root at run time — would
//! need an import the ABI does not offer a module, so the dependency is written
//! down here rather than engineered around.

use cake_descriptor::source::{ConfigEncoding, ConfigSchema};
use cake_runtime::config::schema_id_of;
use cake_runtime::resources;
use lekiwi_supervisor::drive::ConfigSpec;
use lekiwi_supervisor::wire;

use crate::{slot_uuid, SlotSpec};

/// How long the supervisor waits between restart attempts, and how many it makes
/// before the terminal give-up state.
///
/// A restarted node in this demo is a node that crashed, so the backoff is short
/// and the bound is small: a node that dies three times is a fault the
/// transaction should report, not a loop it should keep feeding. One-shot slots
/// override the bound to 0 ([`SlotSpec::restart_bound`]).
pub const RESTART_BACKOFF_NS: u64 = 250_000_000;
pub const RESTART_BOUND: u32 = 3;

/// How long a child gets to die after the stop signal before the supervisor
/// escalates. The ROS nodes in this demo die on SIGTERM within a second when they
/// die at all; the margin is for the `ros2 launch`-shaped slots, whose teardown
/// also has to reap the children the launch file owns.
pub const TERMINATE_DEADLINE_NS: u64 = 20_000_000_000;

/// The cap on a slot's own log file, enforced by the supervisor.
pub const LOG_BYTE_BOUND: u64 = 1 << 20;

/// The configuration schema every slot's blob declares: the supervisor capsule's
/// own, because every slot in this Plan runs that capsule.
#[must_use]
pub fn schema() -> ConfigSchema {
    ConfigSchema {
        schema: wire::SCHEMA_NAME.to_string(),
        schema_version: wire::SCHEMA_VERSION,
        encoding: ConfigEncoding::Opaque,
    }
}

/// The schema identity a `PlanSlot` carries for every slot.
#[must_use]
pub fn schema_id() -> [u8; 16] {
    schema_id_of(&schema())
}

/// The PERSISTENCE-class resource name one slot's log is served through.
///
/// It is the one the **capsule descriptor** declares
/// (`lekiwi_supervisor::pack::RESOURCE_NAME`), not a name invented per slot: a
/// module asks the class-5 operation for the handle its descriptor's resource
/// names, so a grant under any other name is a grant the module cannot reach —
/// measured on 16 Nov, `module-status stage=create`, when this said
/// `<slot>-log`.
///
/// Sharing one name across slots is what Specification 14 expects: the grant is
/// keyed by (slot, name), and the directory a slot is served is derived from
/// its own slot identity plus this name
/// ([`relative_data_directory`]). The workspace's own two-slot fixture grants
/// the same name to two slots (`lekiwi-supervisor/src/pack.rs::plan`).
#[must_use]
pub fn resource_name() -> &'static str {
    lekiwi_supervisor::pack::RESOURCE_NAME
}

/// The resource handle the configuration carries for a slot's data directory.
///
/// One value for every slot, because the handle names the **resource**
/// (`supervisor-log`, the one the capsule's descriptor declares) and the
/// per-slot variation is in the directory the resource map derives from the
/// slot's own identity — see [`relative_data_directory`]. Taking a slot here
/// would promise a per-slot value this function does not compute.
#[must_use]
pub fn data_directory_handle() -> u64 {
    resources::resource_handle(resource_name())
}

/// The slot's log file name, relative to the granted directory.
#[must_use]
pub fn log_name(slot: &SlotSpec) -> String {
    format!("{}.log", slot.name)
}

/// Where the supervisor looks for the slot's data directory, relative to the
/// deployment's state root.
///
/// Derived from the slot's own identity, so two slots cannot collide and a
/// slot's directory means the same thing across two Plans — which is what makes
/// a slot the closure left alone keep the directory it already had.
#[must_use]
pub fn relative_data_directory(slot: &SlotSpec) -> std::path::PathBuf {
    resources::relative_directory(&slot_uuid(&slot.name), resource_name())
}

/// Encode one slot's configuration.
///
/// # Panics
/// When a string does not encode — an authoring error in the caller, the same
/// contract `ConfigSpec::encode` states.
#[must_use]
pub fn encode(slot: &SlotSpec, working_directory: &std::path::Path) -> Vec<u8> {
    ConfigSpec {
        schema_version: wire::SCHEMA_VERSION,
        // No control bit: every slot in a deployment gets the parent-death
        // signal, and no slot's data directory is pushed outside the grant.
        flags: 0,
        data_directory_handle: data_directory_handle(),
        restart_backoff_ns: RESTART_BACKOFF_NS,
        terminate_deadline_ns: slot.terminate_deadline_ns.unwrap_or(TERMINATE_DEADLINE_NS),
        log_byte_bound: LOG_BYTE_BOUND,
        restart_bound: slot.restart_bound.unwrap_or(RESTART_BOUND),
        stop_signal: slot.stop_signal,
        log_name: log_name(slot),
        working_directory: working_directory.to_string_lossy().into_owned(),
        argv: slot.argv.clone(),
        env: slot.env.clone(),
        safe_stop_argv: slot.safe_stop_argv.clone(),
    }
    .encode()
}
