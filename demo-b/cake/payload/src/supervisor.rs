//! The LeKiwi process-supervisor module (T050; intake 005 FR-001, FR-002).
//!
//! One admitted capsule, one registered owned thread, one supervised child.
//! What the module holds to, clause by clause:
//!
//! - **Freestanding.** `#![no_std]`, `-C panic=abort`, `-nostartfiles`, no Rust
//!   standard library, no unwinder, no load-time constructor (CAKE-LOAD-001).
//!   The one shared library it needs is `libc.so.6`, which the active target
//!   profile's `allowed_dependencies` names, so Specification 10.3's
//!   Dependencies row admits the payload as a subset rather than in spite of
//!   it. Every entry point it calls is hand declared in [`crate::sys`].
//! - **One owned thread, declared before it does anything.** The thread is
//!   created in `activate` and registers itself through the Specification 21
//!   import table before it can hold a Cake resource or spawn anything
//!   (CAKE-ABI-014, CAKE-LIFE-002). `activate` does not move the instance to
//!   ACTIVE until the thread has reported that it reached its activation gate,
//!   so a thread that skipped the gate fails the callback rather than working
//!   under an instance that is not ACTIVE (Specification 6.4, Owned thread
//!   row).
//! - **No epoch guard, and that is not an omission.** This module declares no
//!   requirement, so it never dereferences a replaceable provider generation
//!   and CAKE-EPOCH-001 has nothing to bracket here. The import table's guard
//!   entries are still validated at create, because a table without them is not
//!   the table this module was compiled against.
//! - **No clock of its own.** Every bound the module enforces (the restart
//!   backoff, the termination deadline, the quiesce deadline) is a comparison
//!   of two readings of Cake's `monotonic_ns` import (CAKE-ABI-013). There is
//!   no wall clock anywhere in this payload, and no duration is reported as a
//!   figure.
//! - **No string in the ring.** Every emission passes a null payload view and
//!   carries counts and exit facts in the record's own argument words
//!   (CAKE-OBS-003); the child's output goes to the bounded module-owned log
//!   file inside the module's declared PERSISTENCE-class data directory, which
//!   is obtained through the class 5 resource operation and nowhere else
//!   (CAKE-INST-004, CAKE-RES-002). The module opens no other file.
//! - **The child cannot outlive the resident.** See [`crate::sys`] for the
//!   mechanism and why it is `fork` plus `prctl` rather than `posix_spawn`.
//! - **A bounded restart policy with a terminal state.** After the configured
//!   number of restarts the module emits one give-up event, reports DEGRADED
//!   and spawns nothing further. The only resumes are a resident restart or a
//!   Plan re-apply; there is no administrative operation that clears it, and
//!   this module implements none.
//!
//! # Gate 1 decisions this module makes
//!
//! Each is labelled at the point in code that decides it and recorded in
//! `docs/gate1-encoding-decisions.md`.
//!
//! 1. The child-creation and child-death mechanism ([`crate::sys`]).
//! 2. The configuration schema ([`crate::wire`]).
//! 3. The six event codes and the emission budget ([`crate::events`]).
//! 4. [`INSTANCE_HANDLE_TAG`], the instance handles this module mints.
//! 5. [`WAIT_BUDGET`] and [`POLL_TIMEOUT_MS`], the two bounds that are not
//!    monotonic comparisons, and why each is needed beside one.
//! 6. [`PATH_CAPACITY`] and [`READ_CHUNK`], the two fixed buffers a payload
//!    without an allocator needs.
//! 7. [`DATA_DIRECTORY_RIGHTS`], the rights word the class 5 request carries.
//! 8. [`CONTROL_EXTRA_RESTARTS`], how far past the bound the give-up control
//!    runs.
//! 9. The health-state precedence in [`Sup::recompute_health`].

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};

use crate::abi::{
    cake_instance_t, cake_status_t, header, health_state, status, CakeBindingSnapshotV1,
    CakeCreateContextV1, CakeEventV1, CakeHealthV1, CakeId128V1, CakeImportsV1, CakeModuleEntryV1,
    CakeModuleExportsV1, CakeProvisionSetV1, CakeRegionViewV1, CakeUuidV1, ABI_MAJOR, ABI_MINOR,
    ENTRY_STRUCT_SIZE, EXPORTS_STRUCT_SIZE,
};
use crate::events;
use crate::sys;
use crate::wire::{self, Config, ConfigRefusal, Span};

/// The implementation identity this module publishes. Derived from the
/// authored implementation name the same way the fixture modules derive
/// theirs: sixteen bytes chosen here, not a hash, because Gate 0 assigns no
/// derivation to `implementation_id` in the entry table (CAKE-ID-002 is not in
/// this task's authority list).
pub const IMPLEMENTATION_ID: CakeId128V1 = CakeId128V1 {
    bytes: *b"lekiwi.supervis1",
};

/// The `descriptor_sha256` this module publishes in its entry table.
///
/// Stated rather than derived, and this repository holds it to nothing: the
/// production load path (`cake_runtime::module::AdmittedModule::check_tables`)
/// checks the entry table's size, ABI level, reserved words and callback
/// nullity and does **not** compare this field against the compiled descriptor
/// the capsule carries. A module ELF is built before the descriptor that
/// describes it is compiled, so it could not carry that digest without a second
/// build pass. The same literal shape the lifecycle fixtures use
/// (`fixtures/modules/src/owned_thread.rs`) is used here for the same reason.
pub const DESCRIPTOR_SHA256: [u8; 32] = *b"cake gate3 T050 lekiwi supervisr";

/// The build identity this module publishes.
pub const BUILD_ID: CakeUuidV1 = CakeUuidV1 {
    bytes: [
        0x0C, 0xA5, 0x50, 0x50, 0x40, 0x00, 0x80, 0x00, 0x00, 0x00, 0x73, 0x75, 0x70, 0x65, 0x72,
        0x76,
    ],
};

/// **Gate 1 decision (T050).** The tag every instance handle this module mints
/// carries in its top 16 bits, so a handle from another source is refused
/// rather than resolved. Specification 2.4 makes handle 0 invalid and says
/// nothing else about the value; the shape is the one
/// `cake_runtime::create::SLOT_HANDLE_TAG` already uses.
pub const INSTANCE_HANDLE_TAG: u64 = 0x5350;
/// The bit [`INSTANCE_HANDLE_TAG`] occupies.
pub const INSTANCE_HANDLE_TAG_SHIFT: u32 = 48;

/// **Gate 1 decision (T050).** The bound on every wait this module performs, in
/// iterations of a yield loop.
///
/// Every wait also carries a monotonic deadline where the Specification gives
/// it one, and the iteration budget is not redundant beside it: a table
/// publishing no clock answers 0 to every monotonic reading, and a deadline
/// alone would then never be reached. Exhausting either bound is always a
/// status, never a hang.
pub const WAIT_BUDGET: u32 = 20_000_000;

/// **Gate 1 decision (T050).** How long one `poll(2)` on the child's output
/// pipe may block before the supervising thread looks at its stop request
/// again, in milliseconds.
///
/// This is a scheduling hint and not a time source: the module never reads it
/// back, never accumulates it and never reports it. It exists so the thread
/// neither spins a core nor becomes unresponsive to a drain request while the
/// child is quiet. The number is small enough that a `prepare_quiesce` is
/// answered promptly and large enough that a chatty child does not wake the
/// thread once per byte.
pub const POLL_TIMEOUT_MS: sys::c_int = 20;

/// **Gate 1 decision (T050).** The most bytes a data-directory path plus the
/// configured log file name may occupy. A payload without an allocator needs a
/// fixed buffer; a path that does not fit leaves the log unopened, which is
/// counted rather than ignored.
pub const PATH_CAPACITY: usize = 1024;

/// **Gate 1 decision (T050).** How many bytes one `read(2)` of the child's
/// output pipe takes at a time.
pub const READ_CHUNK: usize = 512;

/// **Gate 1 decision (T050).** The rights word the class 5 resource request
/// carries.
///
/// Specification 14.2 names the v1 rights vocabulary and publishes no numeric
/// encoding for it, so no bit of this word has a meaning this module could
/// mean. It asks with 0 rather than inventing a bit, and it reads nothing back
/// out of the word; `cake_runtime::create::recording_resource_map` ignores the
/// argument for the same reason.
pub const DATA_DIRECTORY_RIGHTS: u32 = 0;

/// **Gate 1 decision (T050).** How many restarts past the bound the give-up
/// control ([`wire::FLAG_IGNORE_RESTART_BOUND`]) performs before it stops
/// anyway. Two, so that "spawns after give up" can be a measured nonzero and
/// the control still terminates on its own.
pub const CONTROL_EXTRA_RESTARTS: u32 = 2;

const PHASE_NONE: u32 = 0;
const PHASE_CREATED: u32 = 1;
const PHASE_PUBLISHED: u32 = 2;
const PHASE_BOUND: u32 = 3;
const PHASE_INITIALIZED: u32 = 4;
const PHASE_ACTIVE: u32 = 5;
const PHASE_QUIESCENT: u32 = 6;
const PHASE_DEACTIVATED: u32 = 7;

/// Bytes this module owns for the instance lifetime and writes only from the
/// lifecycle thread while no thread of this module exists, or from the owned
/// thread while the lifecycle thread is waiting on it.
struct Shared<T>(UnsafeCell<T>);

// SAFETY: every field guarded this way is written in `create` (single
// threaded, before the module's thread exists) or on the owned thread before
// the first store that publishes it, and is read afterwards. The atomics in
// `Sup` are what order the two.
unsafe impl<T> Sync for Shared<T> {}

impl<T> Shared<T> {
    const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// # Safety
    /// No other reference to the contents exists for the duration.
    #[allow(clippy::mut_from_ref)]
    unsafe fn get(&self) -> &mut T {
        &mut *self.0.get()
    }
}

/// Everything the owned thread and the lifecycle callbacks share. A
/// freestanding module has no allocator, no lock and no thread-local storage of
/// its own, so this is a fixed record of atomics.
struct Sup {
    table_addr: AtomicU64,
    kernel_context: AtomicU64,
    instance: AtomicU64,
    handles_minted: AtomicU64,
    phase: AtomicU32,

    thread: AtomicU64,
    thread_handle: AtomicU64,
    register_status: AtomicI32,
    register_answered: AtomicU32,
    registered_ever: AtomicU32,
    stopped: AtomicU32,
    active_latch: AtomicU32,
    gate_polls: AtomicU32,
    stop_requests: AtomicU32,

    spawn_attempts: AtomicU32,
    spawns: AtomicU32,
    spawn_failures: AtomicU32,
    restarts: AtomicU32,
    exits: AtomicU32,
    gave_up: AtomicU32,
    spawns_after_give_up: AtomicU32,
    child_pid: AtomicI32,
    last_status_word: AtomicI32,
    reaped: AtomicU32,
    reaped_status: AtomicI32,
    terminate_signals: AtomicU32,
    kill_signals: AtomicU32,
    children_left_running: AtomicU32,
    safe_stop_runs: AtomicU32,
    safe_stop_failures: AtomicU32,
    safe_stop_deadline_kills: AtomicU32,

    lines: AtomicU64,
    output_bytes: AtomicU64,
    logged_bytes: AtomicU64,
    dropped_bytes: AtomicU64,
    log_fd: AtomicI32,
    log_open_failures: AtomicU32,

    health: AtomicU32,
    health_changes: AtomicU32,
    events_emitted: AtomicU32,
    events_dropped: AtomicU32,
}

static SUP: Sup = Sup {
    table_addr: AtomicU64::new(0),
    kernel_context: AtomicU64::new(0),
    instance: AtomicU64::new(0),
    handles_minted: AtomicU64::new(0),
    phase: AtomicU32::new(PHASE_NONE),
    thread: AtomicU64::new(0),
    thread_handle: AtomicU64::new(0),
    register_status: AtomicI32::new(0),
    register_answered: AtomicU32::new(0),
    registered_ever: AtomicU32::new(0),
    stopped: AtomicU32::new(0),
    active_latch: AtomicU32::new(0),
    gate_polls: AtomicU32::new(0),
    stop_requests: AtomicU32::new(0),
    spawn_attempts: AtomicU32::new(0),
    spawns: AtomicU32::new(0),
    spawn_failures: AtomicU32::new(0),
    restarts: AtomicU32::new(0),
    exits: AtomicU32::new(0),
    gave_up: AtomicU32::new(0),
    spawns_after_give_up: AtomicU32::new(0),
    child_pid: AtomicI32::new(0),
    last_status_word: AtomicI32::new(0),
    reaped: AtomicU32::new(0),
    reaped_status: AtomicI32::new(0),
    terminate_signals: AtomicU32::new(0),
    kill_signals: AtomicU32::new(0),
    children_left_running: AtomicU32::new(0),
    safe_stop_runs: AtomicU32::new(0),
    safe_stop_failures: AtomicU32::new(0),
    safe_stop_deadline_kills: AtomicU32::new(0),
    lines: AtomicU64::new(0),
    output_bytes: AtomicU64::new(0),
    logged_bytes: AtomicU64::new(0),
    dropped_bytes: AtomicU64::new(0),
    log_fd: AtomicI32::new(-1),
    log_open_failures: AtomicU32::new(0),
    health: AtomicU32::new(health_state::UNKNOWN),
    health_changes: AtomicU32::new(0),
    events_emitted: AtomicU32::new(0),
    events_dropped: AtomicU32::new(0),
};

/// The instance's own copy of its immutable configuration bytes. CAKE-INST-003
/// forbids retaining Cake's `config_bytes` past `create`, and every string this
/// module later hands `execve(2)` must stay valid for the thread's lifetime, so
/// `create` copies the blob here once and everything points into this copy.
static CONFIG_BYTES: Shared<[u8; wire::CONFIG_COPY_CAPACITY]> =
    Shared::new([0u8; wire::CONFIG_COPY_CAPACITY]);
static CONFIG: Shared<Option<Config>> = Shared::new(None);
static ARGV: Shared<[*const u8; wire::MAX_ARGV + 1]> =
    Shared::new([core::ptr::null(); wire::MAX_ARGV + 1]);
static ENVP: Shared<[*const u8; wire::MAX_ENV + 1]> =
    Shared::new([core::ptr::null(); wire::MAX_ENV + 1]);
/// The safe-stop command's argument vector, built in `create` out of the same
/// configuration copy. Null in its first slot when the configuration carries no
/// safe-stop command, which is what `has_safe_stop` reports.
static SAFE_ARGV: Shared<[*const u8; wire::MAX_SAFE_STOP_ARGV + 1]> =
    Shared::new([core::ptr::null(); wire::MAX_SAFE_STOP_ARGV + 1]);
static LOG_PATH: Shared<[u8; PATH_CAPACITY]> = Shared::new([0u8; PATH_CAPACITY]);
/// The resident's own process id, read once on the lifecycle thread and
/// compared by the forked child before it execs. It closes the window in which
/// the resident dies between the fork and the `prctl` call.
static RESIDENT_PID: AtomicI32 = AtomicI32::new(0);

impl Sup {
    fn reset(&self) {
        self.table_addr.store(0, Ordering::Relaxed);
        self.kernel_context.store(0, Ordering::Relaxed);
        self.phase.store(PHASE_NONE, Ordering::Relaxed);
        self.thread.store(0, Ordering::Relaxed);
        self.thread_handle.store(0, Ordering::Relaxed);
        self.register_status.store(0, Ordering::Relaxed);
        self.register_answered.store(0, Ordering::Relaxed);
        self.registered_ever.store(0, Ordering::Relaxed);
        self.stopped.store(0, Ordering::Relaxed);
        self.active_latch.store(0, Ordering::Relaxed);
        self.gate_polls.store(0, Ordering::Relaxed);
        self.stop_requests.store(0, Ordering::Relaxed);
        self.spawn_attempts.store(0, Ordering::Relaxed);
        self.spawns.store(0, Ordering::Relaxed);
        self.spawn_failures.store(0, Ordering::Relaxed);
        self.restarts.store(0, Ordering::Relaxed);
        self.exits.store(0, Ordering::Relaxed);
        self.gave_up.store(0, Ordering::Relaxed);
        self.spawns_after_give_up.store(0, Ordering::Relaxed);
        self.child_pid.store(0, Ordering::Relaxed);
        self.last_status_word.store(0, Ordering::Relaxed);
        self.reaped.store(0, Ordering::Relaxed);
        self.reaped_status.store(0, Ordering::Relaxed);
        self.terminate_signals.store(0, Ordering::Relaxed);
        self.kill_signals.store(0, Ordering::Relaxed);
        self.children_left_running.store(0, Ordering::Relaxed);
        self.lines.store(0, Ordering::Relaxed);
        self.output_bytes.store(0, Ordering::Relaxed);
        self.logged_bytes.store(0, Ordering::Relaxed);
        self.dropped_bytes.store(0, Ordering::Relaxed);
        self.log_fd.store(-1, Ordering::Relaxed);
        self.log_open_failures.store(0, Ordering::Relaxed);
        self.health.store(health_state::UNKNOWN, Ordering::Relaxed);
        self.health_changes.store(0, Ordering::Relaxed);
        self.events_emitted.store(0, Ordering::Relaxed);
        self.events_dropped.store(0, Ordering::Relaxed);
    }

    /// The configuration this instance was created with.
    fn config(&self) -> Option<Config> {
        // SAFETY: written once in `create` before any thread of this module
        // exists, and only read afterwards.
        unsafe { *CONFIG.get() }
    }

    fn table(&self) -> Option<&'static CakeImportsV1> {
        let addr = self.table_addr.load(Ordering::Acquire);
        if addr == 0 {
            return None;
        }
        // SAFETY: the address came from a validated create context whose table
        // Cake owns for the whole instance lifetime.
        Some(unsafe { &*(addr as *const CakeImportsV1) })
    }

    fn stop_requested(&self) -> bool {
        self.stop_requests.load(Ordering::Acquire) > 0
    }

    /// **Gate 1 decision (T050): the health-state precedence.**
    ///
    /// Specification 16.4 names four states and says nothing about how a module
    /// with more than one reason to be unwell picks between them, so the order
    /// is this repository's. A spawn failure is a persistent fault of the thing
    /// the module exists to run, so FAULTED outranks the DEGRADED that the
    /// terminal give-up state reports; give-up outranks the HEALTHY a running
    /// child reports; and a module that has not spawned anything yet reports
    /// UNKNOWN rather than claiming health it has not observed.
    ///
    /// Reported through the `health` export only. `report_health` is
    /// NOT_SUPPORTED in the resident's import table and this module never calls
    /// it (Specification 17.1 is a pull, not a push).
    fn recompute_health(&self) -> u32 {
        if self.spawn_failures.load(Ordering::Acquire) > 0 {
            health_state::FAULTED
        } else if self.gave_up.load(Ordering::Acquire) > 0 {
            health_state::DEGRADED
        } else if self.spawns.load(Ordering::Acquire) > 0 {
            health_state::HEALTHY
        } else {
            health_state::UNKNOWN
        }
    }
}

/// Wait until `ready` holds, bounded by [`WAIT_BUDGET`] iterations. False means
/// the budget was exhausted, which every caller turns into a status.
fn wait_bounded(mut ready: impl FnMut() -> bool) -> bool {
    let mut left = WAIT_BUDGET;
    while left > 0 {
        if ready() {
            return true;
        }
        sys::yield_now();
        left -= 1;
    }
    ready()
}

/// Cake's monotonic reading, or 0 when the table publishes no clock. A caller
/// treats 0 as "no time source" and leans on its iteration budget instead.
fn now_ns(table: &CakeImportsV1) -> u64 {
    match table.monotonic_ns {
        // SAFETY: the table outlives this instance.
        Some(now) => unsafe { now(table.kernel_context) },
        None => 0,
    }
}

/// Emit one bounded observation with a null payload view (CAKE-OBS-003).
///
/// `exempt` is true only for the two records that say the module stopped
/// supervising, so a module that has spent its own emission budget can still
/// report the terminal state it entered (LK-OBS-001, CAKE-OBS-002).
fn emit(
    table: &CakeImportsV1,
    instance: cake_instance_t,
    code: u32,
    arg0: u64,
    arg1: u64,
    exempt: bool,
) {
    if !exempt
        && SUP.events_emitted.load(Ordering::Acquire) >= events::MODULE_EVENT_BUDGET_PER_ACTIVATION
    {
        SUP.events_dropped.fetch_add(1, Ordering::AcqRel);
        return;
    }
    let Some(emit_event) = table.emit_event else {
        return;
    };
    let event = CakeEventV1 {
        event_code: code,
        severity: 0,
        flags: 0,
        sequence: u64::from(SUP.spawns.load(Ordering::Relaxed)),
        // CAKE-ABI-013: Cake owns monotonic time, the module never invents it.
        monotonic_ns: now_ns(table),
        subject_handle: instance,
        arg0,
        arg1,
    };
    // SAFETY: `event` outlives the call; the payload view is null, so no
    // borrowed buffer and no string ever reaches the ring.
    unsafe {
        emit_event(
            table.kernel_context,
            instance,
            core::ptr::from_ref(&event),
            core::ptr::null(),
        );
    }
    if !exempt {
        SUP.events_emitted.fetch_add(1, Ordering::AcqRel);
    }
}

/// Recompute the health state; when it moved, record the change and say so.
fn note_health(table: &CakeImportsV1, instance: cake_instance_t, exempt: bool) {
    let next = SUP.recompute_health();
    let previous = SUP.health.swap(next, Ordering::AcqRel);
    if previous != next {
        SUP.health_changes.fetch_add(1, Ordering::AcqRel);
        emit(
            table,
            instance,
            events::EVT_SUPERVISOR_HEALTH_CHANGED,
            u64::from(next),
            u64::from(previous),
            exempt,
        );
    }
}

// --- the log file -------------------------------------------------------------

/// Copy `span` out of the configuration copy into `out` at `at`, returning the
/// next free offset, or `None` when it does not fit.
fn append_span(out: &mut [u8; PATH_CAPACITY], at: usize, span: Span) -> Option<usize> {
    if at + span.len() >= PATH_CAPACITY {
        return None;
    }
    // SAFETY: the configuration copy is written once in `create` and read only
    // afterwards; `span` was produced by decoding those very bytes.
    let bytes = unsafe { &CONFIG_BYTES.get()[span.start..span.end] };
    out[at..at + bytes.len()].copy_from_slice(bytes);
    Some(at + bytes.len())
}

/// Open the module-owned log file inside the directory the class 5 resource
/// operation hands back for this slot's declared PERSISTENCE grant
/// (Specification 14.1 class 5, CAKE-INST-004, CAKE-RES-002).
///
/// The caller supplies the region: on entry `base_addr` is this module's own
/// buffer and `byte_size` its capacity, and on success Cake has copied the
/// directory path plus one terminator into it and set `byte_size` to the path
/// length (`crates/cake-runtime/src/create.rs`). Nothing Cake owns is mapped,
/// so nothing is unmapped; `resource_unmap` is called anyway, because a module
/// that pairs a map with an unmap is what CAKE-RES-002's handle-based shape
/// invites.
///
/// Every failure leaves the log unopened and is counted; the module never
/// writes anywhere else because it could not open the place it was given.
fn open_log(table: &CakeImportsV1, cfg: &Config) -> bool {
    // SAFETY: the path buffer is this thread's alone from here until the log is
    // opened, and the log is opened once per activation.
    let path = unsafe { LOG_PATH.get() };
    *path = [0u8; PATH_CAPACITY];
    let mut at = 0usize;

    if cfg.has(wire::FLAG_LOG_OUTSIDE_DATA_DIRECTORY) {
        // The control: the log is placed beside the child's working directory
        // instead of inside the granted data directory, so that the scan for
        // "log writes outside the declared data directory" can find one.
        let Some(next) = append_span(path, at, cfg.working_directory) else {
            SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
            return false;
        };
        at = next;
    } else {
        let Some(map) = table.resource_map else {
            SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
            return false;
        };
        let mut view = CakeRegionViewV1 {
            handle: cfg.data_directory_handle,
            base_addr: path.as_mut_ptr() as u64,
            byte_size: PATH_CAPACITY as u64,
            generation: 0,
            flags: 0,
            reserved: 0,
        };
        // SAFETY: the buffer named in the view is this module's own and holds
        // `PATH_CAPACITY` bytes, which is the obligation the entry places on a
        // caller.
        let rc = unsafe {
            map(
                table.kernel_context,
                cfg.data_directory_handle,
                DATA_DIRECTORY_RIGHTS,
                core::ptr::from_mut(&mut view),
            )
        };
        if rc != status::OK || view.base_addr == 0 {
            SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
            return false;
        }
        if view.byte_size == 0 || view.byte_size >= PATH_CAPACITY as u64 {
            SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
            return false;
        }
        at = view.byte_size as usize;
        if path[at] != 0 {
            SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
            return false;
        }
        if let Some(unmap) = table.resource_unmap {
            // SAFETY: the record is this frame's own and was filled by the
            // matching map above.
            unsafe { unmap(table.kernel_context, core::ptr::from_mut(&mut view)) };
        }
    }

    if at + 1 >= PATH_CAPACITY {
        SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
        return false;
    }
    path[at] = b'/';
    at += 1;
    let Some(next) = append_span(path, at, cfg.log_name) else {
        SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
        return false;
    };
    at = next;
    path[at] = 0;

    // SAFETY: a NUL-terminated path in this module's own buffer.
    let fd = unsafe {
        sys::open(
            path.as_ptr(),
            sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC,
            sys::LOG_FILE_MODE,
        )
    };
    if fd < 0 {
        SUP.log_open_failures.fetch_add(1, Ordering::AcqRel);
        return false;
    }
    SUP.log_fd.store(fd, Ordering::Release);
    true
}

/// Account for one chunk of the child's output: count its lines and bytes
/// always, and write it to the log only while the log is under its configured
/// byte bound. Output past the bound is counted as dropped and the file never
/// grows past the bound (FR-001, the failure envelope).
fn account(chunk: &[u8], cfg: &Config) {
    let mut lines = 0u64;
    for byte in chunk {
        if *byte == b'\n' {
            lines += 1;
        }
    }
    SUP.lines.fetch_add(lines, Ordering::AcqRel);
    SUP.output_bytes
        .fetch_add(chunk.len() as u64, Ordering::AcqRel);

    let fd = SUP.log_fd.load(Ordering::Acquire);
    if fd < 0 {
        SUP.dropped_bytes
            .fetch_add(chunk.len() as u64, Ordering::AcqRel);
        return;
    }
    let logged = SUP.logged_bytes.load(Ordering::Acquire);
    let room = cfg.log_byte_bound.saturating_sub(logged);
    if room == 0 {
        SUP.dropped_bytes
            .fetch_add(chunk.len() as u64, Ordering::AcqRel);
        return;
    }
    let take = if (chunk.len() as u64) <= room {
        chunk.len()
    } else {
        room as usize
    };
    // SAFETY: `take` bytes of a slice this frame owns.
    let written = unsafe { sys::write(fd, chunk.as_ptr(), take) };
    if written > 0 {
        SUP.logged_bytes.fetch_add(written as u64, Ordering::AcqRel);
    }
    if take < chunk.len() {
        SUP.dropped_bytes
            .fetch_add((chunk.len() - take) as u64, Ordering::AcqRel);
    }
}

// --- spawning -----------------------------------------------------------------

/// What one spawn attempt produced.
enum Spawned {
    /// The child is running under this process id, and its output arrives on
    /// this read descriptor.
    Child { pid: sys::pid_t, out: sys::c_int },
    /// The attempt failed before the child ever ran, with this error number.
    Failed(sys::c_int),
}

/// Fork one child, install the parent-death signal in it, redirect its output
/// into a pipe, move it to the configured working directory and exec the
/// configured command.
///
/// See [`crate::sys`] for why this is `fork` and `execve` rather than
/// `posix_spawn`, and for the list of what the child calls between them.
fn spawn_child(cfg: &Config) -> Spawned {
    // SAFETY: built in `create` out of the module's own configuration copy and
    // NUL terminated.
    let argv = unsafe { ARGV.get() };
    spawn_with(cfg, argv.as_ptr())
}

/// Fork one child running `argv`, under exactly the policy [`spawn_child`]
/// documents. The supervised child and the post-exit safe-stop command share
/// this one body so that the death signal, the working directory, the
/// environment and the output pipe are the same facts for both.
fn spawn_with(cfg: &Config, argv: *const *const u8) -> Spawned {
    let mut out_fds = [-1 as sys::c_int; 2];
    // SAFETY: a two element array this frame owns.
    if unsafe { sys::pipe(out_fds.as_mut_ptr()) } != 0 {
        // SAFETY: reading this thread's own error number.
        return Spawned::Failed(unsafe { sys::errno() });
    }
    let mut status_fds = [-1 as sys::c_int; 2];
    // SAFETY: as above. O_CLOEXEC is what makes a successful exec close the
    // write end and give the parent end of file.
    if unsafe { sys::pipe2(status_fds.as_mut_ptr(), sys::O_CLOEXEC) } != 0 {
        // SAFETY: reading this thread's own error number.
        let e = unsafe { sys::errno() };
        unsafe {
            sys::close(out_fds[0]);
            sys::close(out_fds[1]);
        }
        return Spawned::Failed(e);
    }

    // SAFETY: the environment array was built in `create` out of the module's
    // own copy of its immutable configuration and is NUL terminated; `argv` is
    // one of the two arrays built there, chosen by the caller.
    let envp = unsafe { ENVP.get() };
    // SAFETY: the configuration copy outlives every child.
    let bytes = unsafe { CONFIG_BYTES.get() };
    let cwd = bytes[cfg.working_directory.start..].as_ptr();
    let install_death_signal = !cfg.has(wire::FLAG_NO_DEATH_SIGNAL);
    let resident = RESIDENT_PID.load(Ordering::Acquire);

    // SAFETY: `fork` is safe to call from any thread; everything the child
    // does below is async-signal-safe, which is the obligation that makes a
    // fork from a multi-threaded process well defined.
    let pid = unsafe { sys::fork() };
    if pid < 0 {
        // SAFETY: reading this thread's own error number.
        let e = unsafe { sys::errno() };
        unsafe {
            sys::close(out_fds[0]);
            sys::close(out_fds[1]);
            sys::close(status_fds[0]);
            sys::close(status_fds[1]);
        }
        return Spawned::Failed(e);
    }
    if pid == 0 {
        // The child. Only async-signal-safe calls from here to `execve`.
        // SAFETY: every call below is a thin system-call wrapper.
        unsafe {
            if install_death_signal {
                sys::prctl(sys::PR_SET_PDEATHSIG, sys::SIGKILL as sys::c_ulong);
                // The window the death signal alone cannot close: if the
                // resident died between the fork and the line above, the signal
                // was already delivered and missed. A child whose parent is no
                // longer the resident leaves rather than running unsupervised.
                if sys::getppid() != resident {
                    sys::_exit(sys::CHILD_EXEC_FAILED_STATUS);
                }
            }
            sys::close(out_fds[0]);
            sys::close(status_fds[0]);
            sys::dup2(out_fds[1], 1);
            sys::dup2(out_fds[1], 2);
            if out_fds[1] > 2 {
                sys::close(out_fds[1]);
            }
            if sys::chdir(cwd) != 0 {
                let e = sys::errno();
                sys::write(
                    status_fds[1],
                    core::ptr::from_ref(&e).cast::<u8>(),
                    core::mem::size_of::<sys::c_int>(),
                );
                sys::_exit(sys::CHILD_EXEC_FAILED_STATUS);
            }
            sys::execve(*argv, argv, envp.as_ptr());
            let e = sys::errno();
            sys::write(
                status_fds[1],
                core::ptr::from_ref(&e).cast::<u8>(),
                core::mem::size_of::<sys::c_int>(),
            );
            sys::_exit(sys::CHILD_EXEC_FAILED_STATUS);
        }
    }

    // The parent. Close the ends the child owns, then read the exec-status
    // pipe: bytes mean the child never got to run, end of file means it did.
    // SAFETY: descriptors this frame opened.
    unsafe {
        sys::close(out_fds[1]);
        sys::close(status_fds[1]);
    }
    let mut err: sys::c_int = 0;
    // SAFETY: a four byte read into this frame's own integer.
    let n = unsafe {
        sys::read(
            status_fds[0],
            core::ptr::from_mut(&mut err).cast::<u8>(),
            core::mem::size_of::<sys::c_int>(),
        )
    };
    // SAFETY: a descriptor this frame opened.
    unsafe { sys::close(status_fds[0]) };
    if n > 0 {
        // The child reported a failure and is exiting; reap it so it leaves no
        // zombie, then report the spawn failure rather than a child exit.
        let mut status: sys::c_int = 0;
        // SAFETY: the child this frame forked.
        unsafe { sys::waitpid(pid, core::ptr::from_mut(&mut status), 0) };
        // SAFETY: a descriptor this frame opened.
        unsafe { sys::close(out_fds[0]) };
        return Spawned::Failed(err);
    }
    Spawned::Child {
        pid,
        out: out_fds[0],
    }
}

/// Ask the child to stop, and stop it at the authored deadline if it does not.
///
/// The configured stop signal first, then a bounded wait whose deadline is a
/// comparison of two of Cake's own monotonic readings, then SIGKILL. A child
/// that ignores termination is killed at the deadline; nothing here waits
/// forever.
///
/// **T065.** The polite signal is `stop_signal` from the immutable
/// configuration, [`wire::DEFAULT_STOP_SIGNAL`] when the configuration names
/// none. `decode` has already refused anything above
/// [`wire::MAX_STOP_SIGNAL`] and refused SIGKILL, so the number reaching
/// `kill(2)` here is a standard catchable signal. The escalation below is
/// unchanged and is always SIGKILL. The signal actually delivered is an
/// accounted fact rather than an inference, because the control that proves a
/// wrong signal leaves a child's cleanup marker unwritten has to say which was
/// delivered: the signal a child died of is carried in the `waitpid(2)` status
/// word this module already publishes in its exit event, and the signal a child
/// survived is carried by the cleanup marker that child writes.
fn terminate_child(table: &CakeImportsV1, cfg: &Config, pid: sys::pid_t) {
    let signal = cfg.stop_signal_or_default() as sys::c_int;
    // SAFETY: the child this activation forked.
    unsafe { sys::kill(pid, signal) };
    SUP.terminate_signals.fetch_add(1, Ordering::AcqRel);

    let started = now_ns(table);
    let deadline = started.saturating_add(cfg.terminate_deadline_ns);
    let mut left = WAIT_BUDGET;
    loop {
        let mut status: sys::c_int = 0;
        // SAFETY: the child this activation forked.
        let seen = unsafe { sys::waitpid(pid, core::ptr::from_mut(&mut status), sys::WNOHANG) };
        if seen == pid {
            SUP.reaped_status.store(status, Ordering::Relaxed);
            SUP.reaped.store(1, Ordering::Release);
            return;
        }
        if seen < 0 {
            // No such child: something else already reaped it, which this
            // module never does twice. Nothing to kill.
            return;
        }
        if left == 0 || now_ns(table) >= deadline {
            break;
        }
        left -= 1;
        sys::yield_now();
    }
    // SAFETY: the child this activation forked.
    unsafe { sys::kill(pid, sys::SIGKILL) };
    SUP.kill_signals.fetch_add(1, Ordering::AcqRel);
    let mut status: sys::c_int = 0;
    // SAFETY: as above; SIGKILL cannot be caught, so this returns.
    unsafe { sys::waitpid(pid, core::ptr::from_mut(&mut status), 0) };
    SUP.reaped_status.store(status, Ordering::Relaxed);
    SUP.reaped.store(1, Ordering::Release);
}

/// What ended one child's output pump.
enum Pumped {
    /// The child's output reached end of file; the child may be reaped.
    Ended,
    /// A stop request arrived under the control that does not terminate the
    /// child, so the thread leaves it running on purpose.
    LeftRunning,
}

/// Read the child's output until end of file, accounting for every byte, and
/// answer a stop request while doing it.
fn pump_output(table: &CakeImportsV1, cfg: &Config, pid: sys::pid_t, out: sys::c_int) -> Pumped {
    let mut buf = [0u8; READ_CHUNK];
    let mut terminating = false;
    let mut left = WAIT_BUDGET;
    loop {
        if SUP.stop_requested() && !terminating {
            if cfg.has(wire::FLAG_THREAD_STOP_WITHOUT_KILL) {
                // SAFETY: a descriptor this activation opened.
                unsafe { sys::close(out) };
                SUP.children_left_running.fetch_add(1, Ordering::AcqRel);
                return Pumped::LeftRunning;
            }
            terminate_child(table, cfg, pid);
            terminating = true;
        }
        let mut fds = [sys::PollFd {
            fd: out,
            events: sys::POLLIN,
            revents: 0,
        }];
        // SAFETY: a one element array this frame owns.
        let ready = unsafe { sys::poll(fds.as_mut_ptr(), 1, POLL_TIMEOUT_MS) };
        if ready < 0 {
            // SAFETY: reading this thread's own error number.
            if unsafe { sys::errno() } == sys::EINTR {
                continue;
            }
            break;
        }
        if ready > 0 && (fds[0].revents & (sys::POLLIN | sys::POLLHUP)) != 0 {
            // SAFETY: a read into this frame's own buffer.
            let n = unsafe { sys::read(out, buf.as_mut_ptr(), READ_CHUNK) };
            if n > 0 {
                account(&buf[..n as usize], cfg);
                continue;
            }
            if n == 0 {
                break;
            }
            // SAFETY: reading this thread's own error number.
            let e = unsafe { sys::errno() };
            if e == sys::EINTR || e == sys::EAGAIN {
                continue;
            }
            break;
        }
        if left == 0 {
            break;
        }
        left -= 1;
    }
    // SAFETY: a descriptor this activation opened.
    unsafe { sys::close(out) };
    Pumped::Ended
}

/// Reap the child, using the status [`terminate_child`] already collected when
/// it collected one.
fn reap_child(pid: sys::pid_t) -> sys::c_int {
    if SUP.reaped.swap(0, Ordering::AcqRel) == 1 {
        return SUP.reaped_status.load(Ordering::Acquire);
    }
    let mut status: sys::c_int = 0;
    // SAFETY: the child this activation forked, not yet reaped.
    unsafe { sys::waitpid(pid, core::ptr::from_mut(&mut status), 0) };
    status
}

/// Run the configured post-exit safe-stop command once, and account for it.
///
/// **T065.** Called from exactly one place per observed child exit, whatever
/// ended that child: a clean exit, a signal from outside, this module's own
/// polite stop signal, or the SIGKILL at the authored deadline. The supervisor
/// observes all four at the same point, the reap in [`supervise`], so "exactly
/// once per observed exit" is a property of where this is called from rather
/// than of a flag this function reads.
///
/// A configuration carrying no safe-stop command returns immediately and
/// counts nothing, which is what "safe stop runs with no configured command 0"
/// measures.
///
/// The safe-stop child is bounded by the same `terminate_deadline_ns` the
/// supervised child is: its output is pumped until end of file or the deadline,
/// and a safe-stop that ignores termination is sent SIGKILL at that deadline
/// and reaped. Its output is accounted through [`account`], so it shares the
/// supervised child's log file and the same configured log byte bound. A spawn
/// failure is a typed counted event and a FAULTED health state, never a crash
/// of the resident.
fn run_safe_stop(table: &CakeImportsV1, instance: cake_instance_t, cfg: &Config) {
    if !cfg.has_safe_stop() {
        return;
    }
    // SAFETY: built in `create` out of the module's own configuration copy and
    // NUL terminated.
    let safe_argv = unsafe { SAFE_ARGV.get() };
    match spawn_with(cfg, safe_argv.as_ptr()) {
        Spawned::Failed(errno) => {
            let failures = SUP.safe_stop_failures.fetch_add(1, Ordering::AcqRel) + 1;
            emit(
                table,
                instance,
                events::EVT_SUPERVISOR_SAFE_STOP_FAILED,
                errno as u64,
                u64::from(failures),
                false,
            );
            note_health(table, instance, false);
        }
        Spawned::Child { pid, out } => {
            let deadline = now_ns(table).saturating_add(cfg.terminate_deadline_ns);
            let ended = pump_until(table, cfg, out, deadline);
            let mut status: sys::c_int = 0;
            if !ended {
                // The safe-stop is bounded by the same authored deadline the
                // supervised child is, and by nothing else.
                // SAFETY: the safe-stop child this frame forked.
                unsafe { sys::kill(pid, sys::SIGKILL) };
                SUP.safe_stop_deadline_kills.fetch_add(1, Ordering::AcqRel);
            }
            // SAFETY: the safe-stop child this frame forked, not yet reaped.
            unsafe { sys::waitpid(pid, core::ptr::from_mut(&mut status), 0) };
            let runs = SUP.safe_stop_runs.fetch_add(1, Ordering::AcqRel) + 1;
            emit(
                table,
                instance,
                events::EVT_SUPERVISOR_SAFE_STOP_RAN,
                status as u32 as u64,
                u64::from(runs),
                false,
            );
        }
    }
}

/// Read a child's output until end of file or `deadline`, accounting for every
/// byte. True means end of file was reached; false means the deadline passed
/// first and the caller still owns a running child.
///
/// The deadline is a comparison of two readings of Cake's own monotonic import
/// and of nothing else.
fn pump_until(table: &CakeImportsV1, cfg: &Config, out: sys::c_int, deadline: u64) -> bool {
    let mut buf = [0u8; READ_CHUNK];
    let mut left = WAIT_BUDGET;
    let mut ended = false;
    loop {
        let mut fds = [sys::PollFd {
            fd: out,
            events: sys::POLLIN,
            revents: 0,
        }];
        // SAFETY: a one element array this frame owns.
        let ready = unsafe { sys::poll(fds.as_mut_ptr(), 1, POLL_TIMEOUT_MS) };
        if ready > 0 && (fds[0].revents & (sys::POLLIN | sys::POLLHUP)) != 0 {
            // SAFETY: a read into this frame's own buffer.
            let n = unsafe { sys::read(out, buf.as_mut_ptr(), READ_CHUNK) };
            if n > 0 {
                account(&buf[..n as usize], cfg);
                continue;
            }
            if n == 0 {
                ended = true;
                break;
            }
            // SAFETY: reading this thread's own error number.
            let e = unsafe { sys::errno() };
            if e == sys::EINTR || e == sys::EAGAIN {
                continue;
            }
            break;
        }
        if ready < 0 {
            // SAFETY: reading this thread's own error number.
            if unsafe { sys::errno() } == sys::EINTR {
                continue;
            }
            break;
        }
        if left == 0 || now_ns(table) >= deadline {
            break;
        }
        left -= 1;
    }
    // SAFETY: a descriptor this frame opened.
    unsafe { sys::close(out) };
    ended
}

/// Wait until Cake's monotonic clock reaches `deadline`, or a stop request
/// arrives. False means a stop request arrived.
fn backoff_until(table: &CakeImportsV1, deadline: u64) -> bool {
    let mut left = WAIT_BUDGET;
    while left > 0 {
        if SUP.stop_requested() {
            return false;
        }
        if now_ns(table) >= deadline {
            return true;
        }
        left -= 1;
        sys::yield_now();
    }
    true
}

// --- the owned thread ---------------------------------------------------------

/// The owned thread's body.
///
/// Declared first (CAKE-ABI-014), gated on ACTIVE second (Specification 6.4),
/// then the bounded supervision loop, then the terminal state, then it gives
/// the thread handle back and returns. It never allocates and never unwinds:
/// the payload links no unwinder at all.
extern "C" fn thread_main(_arg: *mut c_void) -> *mut c_void {
    let null = core::ptr::null_mut();
    let Some(table) = SUP.table() else {
        SUP.register_status.store(status::ERROR, Ordering::Relaxed);
        SUP.register_answered.store(1, Ordering::Release);
        SUP.stopped.store(1, Ordering::Release);
        return null;
    };
    let instance = SUP.instance.load(Ordering::Acquire);

    // 1. Declare the thread before it can hold a Cake resource or spawn
    //    anything (CAKE-ABI-014).
    let Some(register) = table.owned_thread_register else {
        SUP.register_status
            .store(status::NOT_SUPPORTED, Ordering::Relaxed);
        SUP.register_answered.store(1, Ordering::Release);
        SUP.stopped.store(1, Ordering::Release);
        return null;
    };
    let mut handle: u64 = 0;
    // SAFETY: called on the thread being declared, before it does anything
    // else, with a writable out parameter this frame owns.
    let rc = unsafe {
        register(
            table.kernel_context,
            instance,
            core::ptr::from_mut(&mut handle),
        )
    };
    if rc != status::OK || handle == 0 {
        SUP.register_status.store(
            if rc == status::OK { status::ERROR } else { rc },
            Ordering::Relaxed,
        );
        SUP.register_answered.store(1, Ordering::Release);
        SUP.stopped.store(1, Ordering::Release);
        return null;
    }
    SUP.thread_handle.store(handle, Ordering::Release);
    SUP.registered_ever.store(1, Ordering::Release);
    SUP.register_status.store(status::OK, Ordering::Relaxed);
    SUP.register_answered.store(1, Ordering::Release);

    let Some(cfg) = SUP.config() else {
        finish(table, instance);
        return null;
    };

    // 2. Normal work begins only after the instance is ACTIVE (Specification
    //    6.4, Owned thread row). The gate counts its own polls: `activate`
    //    will not move the instance to ACTIVE until it has seen one, so a
    //    thread that skipped the gate is visible from the other side too. The
    //    early-thread control removes the gate, which is what makes the count
    //    of threads created before activation a measurement.
    if !cfg.has(wire::FLAG_EARLY_THREAD)
        && !wait_bounded(|| {
            SUP.gate_polls.fetch_add(1, Ordering::AcqRel);
            SUP.active_latch.load(Ordering::Acquire) == 1 || SUP.stop_requested()
        })
    {
        finish(table, instance);
        return null;
    }

    open_log(table, &cfg);
    supervise(table, instance, &cfg);
    finish(table, instance);
    null
}

/// The bounded restart policy, and the terminal give-up state it ends in.
fn supervise(table: &CakeImportsV1, instance: cake_instance_t, cfg: &Config) {
    let mut ordinal: u32 = 0;
    loop {
        if SUP.stop_requested() {
            return;
        }
        if ordinal > 0 {
            // The backoff grows with the restart ordinal, and is a comparison
            // of two of Cake's own monotonic readings and of nothing else.
            let step = cfg.restart_backoff_ns.saturating_mul(u64::from(ordinal));
            let deadline = now_ns(table).saturating_add(step);
            if !backoff_until(table, deadline) {
                return;
            }
        }

        SUP.spawn_attempts.fetch_add(1, Ordering::AcqRel);
        match spawn_child(cfg) {
            Spawned::Failed(errno) => {
                // The failure envelope: a counted typed event and a FAULTED
                // health state, never a crash of the resident.
                SUP.spawn_failures.fetch_add(1, Ordering::AcqRel);
                emit(
                    table,
                    instance,
                    events::EVT_SUPERVISOR_SPAWN_FAILED,
                    errno as u64,
                    u64::from(ordinal),
                    false,
                );
                note_health(table, instance, false);
            }
            Spawned::Child { pid, out } => {
                SUP.spawns.fetch_add(1, Ordering::AcqRel);
                if SUP.gave_up.load(Ordering::Acquire) > 0 {
                    SUP.spawns_after_give_up.fetch_add(1, Ordering::AcqRel);
                }
                SUP.child_pid.store(pid, Ordering::Release);
                emit(
                    table,
                    instance,
                    events::EVT_SUPERVISOR_CHILD_STARTED,
                    u64::from(ordinal),
                    u64::from(SUP.spawns.load(Ordering::Relaxed)),
                    false,
                );
                note_health(table, instance, false);

                match pump_output(table, cfg, pid, out) {
                    Pumped::LeftRunning => {
                        // The control that isolates the parent-death signal
                        // from this module's own kill: the thread stops and the
                        // child is not signalled by anything in this module.
                        SUP.child_pid.store(0, Ordering::Release);
                        return;
                    }
                    Pumped::Ended => {}
                }
                let status_word = reap_child(pid);
                SUP.child_pid.store(0, Ordering::Release);
                SUP.last_status_word.store(status_word, Ordering::Release);
                SUP.exits.fetch_add(1, Ordering::AcqRel);
                emit(
                    table,
                    instance,
                    events::EVT_SUPERVISOR_CHILD_EXITED,
                    status_word as u32 as u64,
                    u64::from(ordinal),
                    false,
                );
                emit(
                    table,
                    instance,
                    events::EVT_SUPERVISOR_OUTPUT_ACCOUNTED,
                    SUP.lines.load(Ordering::Acquire),
                    SUP.output_bytes.load(Ordering::Acquire),
                    false,
                );
                // T065: the one place a safe-stop run belongs, reached by every
                // exit this module observes and by nothing else. It runs before
                // the stop check below, so an exit seen on the way out of an
                // activation gets its safe stop like any other.
                run_safe_stop(table, instance, cfg);
            }
        }

        if SUP.stop_requested() {
            return;
        }
        if ordinal >= cfg.restart_bound {
            if SUP.gave_up.load(Ordering::Acquire) == 0 {
                give_up(table, instance, ordinal, cfg);
            }
            if !cfg.has(wire::FLAG_IGNORE_RESTART_BOUND) {
                break;
            }
            if ordinal >= cfg.restart_bound.saturating_add(CONTROL_EXTRA_RESTARTS) {
                break;
            }
        }
        SUP.restarts.fetch_add(1, Ordering::AcqRel);
        ordinal += 1;
    }

    // The terminal state. Nothing further is spawned; the thread parks until
    // the drain request. The only resumes are a resident restart or a Plan
    // re-apply, and this module implements no operation that clears it.
    let mut left = WAIT_BUDGET;
    while left > 0 && !SUP.stop_requested() {
        sys::yield_now();
        left -= 1;
    }
}

/// Enter the terminal give-up state: one event, one health transition, and no
/// further restarts.
///
/// Both records are emitted exempt from the module's own emission budget, so
/// the two records that say the module stopped supervising can never be the
/// ones the budget drops.
fn give_up(table: &CakeImportsV1, instance: cake_instance_t, ordinal: u32, cfg: &Config) {
    SUP.gave_up.store(1, Ordering::Release);
    // The control, and only the control: entering the terminal state is not an
    // observed child exit, so nothing here runs the safe-stop command unless
    // the configuration asks for the injection that makes the zero above
    // capable of being nonzero.
    if cfg.has(wire::FLAG_SAFE_STOP_ON_GIVE_UP) {
        run_safe_stop(table, instance, cfg);
    }
    emit(
        table,
        instance,
        events::EVT_SUPERVISOR_RESTART_BOUND_REACHED,
        u64::from(ordinal),
        u64::from(cfg.restart_bound),
        true,
    );
    note_health(table, instance, true);
}

/// Give the thread handle back and mark the thread stopped.
///
/// The last store is what `prepare_quiesce` waits on, and it is made after the
/// last import call, so a `prepare_quiesce` that observes it knows no import of
/// this instance is still in flight.
fn finish(table: &CakeImportsV1, _instance: cake_instance_t) {
    let handle = SUP.thread_handle.swap(0, Ordering::AcqRel);
    // The control for CAKE-ABI-014's balance: a thread that stops without
    // giving its handle back leaves Cake holding a registration for a thread
    // that no longer exists, which is what the nominal path's zero is a
    // measurement of.
    if SUP
        .config()
        .is_some_and(|cfg| cfg.has(wire::FLAG_SKIP_UNREGISTER))
    {
        SUP.stopped.store(1, Ordering::Release);
        return;
    }
    if handle != 0 {
        if let Some(unregister) = table.owned_thread_unregister {
            // SAFETY: exactly one unregister per successful register, on the
            // thread that registered, as its last import call.
            unsafe { unregister(table.kernel_context, handle) };
        }
    }
    SUP.stopped.store(1, Ordering::Release);
}

/// Create the declared thread and wait for it to report the outcome of its own
/// registration.
fn start_thread() -> cake_status_t {
    if SUP.thread.load(Ordering::Acquire) != 0 {
        return status::INVALID_STATE;
    }
    let mut thread: sys::pthread_t = 0;
    // SAFETY: `thread_main` does not unwind and takes no argument; the null
    // attribute asks for the platform default thread, so this module makes no
    // scheduling claim.
    let rc = unsafe {
        sys::pthread_create(
            core::ptr::from_mut(&mut thread),
            core::ptr::null(),
            thread_main,
            core::ptr::null_mut(),
        )
    };
    if rc != 0 || thread == 0 {
        // Specification 4.4: "required external condition temporarily
        // unavailable". The thread is a resource of the host this module asked
        // for and did not get; it never continues single threaded as if it had
        // one.
        return status::UNAVAILABLE;
    }
    SUP.thread.store(thread, Ordering::Release);

    if !wait_bounded(|| SUP.register_answered.load(Ordering::Acquire) == 1) {
        return status::TIMEOUT;
    }
    let registered = SUP.register_status.load(Ordering::Acquire);
    if registered != status::OK {
        if wait_bounded(|| SUP.stopped.load(Ordering::Acquire) == 1) {
            join_thread();
        }
        return registered;
    }
    status::OK
}

/// Join the declared thread, after it has already reported that it stopped.
fn join_thread() -> bool {
    let t = SUP.thread.swap(0, Ordering::AcqRel);
    if t == 0 {
        return true;
    }
    // SAFETY: a thread this module created and has not joined before.
    unsafe { sys::pthread_join(t, core::ptr::null_mut()) == 0 }
}

/// Request the declared thread to stop and join it, on an `activate` that is
/// going to fail with a thread already created.
fn stop_and_join_thread() {
    SUP.stop_requests.fetch_add(1, Ordering::AcqRel);
    if !wait_bounded(|| SUP.stopped.load(Ordering::Acquire) == 1) {
        return;
    }
    join_thread();
}

// --- the lifecycle callbacks --------------------------------------------------

unsafe extern "C" fn create(
    ctx: *const CakeCreateContextV1,
    out: *mut cake_instance_t,
) -> cake_status_t {
    // One declared owned thread means one live instance at a time; a second
    // candidate is refused rather than silently sharing the first's thread.
    if SUP.instance.load(Ordering::Acquire) != 0 {
        return status::UNAVAILABLE;
    }
    if ctx.is_null() || out.is_null() {
        return status::INVALID_ARGUMENT;
    }
    let ctx = &*ctx;
    if ctx.header.struct_size as usize != core::mem::size_of::<CakeCreateContextV1>()
        || ctx.header.abi_major != ABI_MAJOR
        || ctx.header.abi_minor != ABI_MINOR
    {
        return status::INVALID_ARGUMENT;
    }
    if ctx.slot_handle == 0 || ctx.generation == 0 || ctx.imports.is_null() {
        return status::INVALID_ARGUMENT;
    }
    let table = &*ctx.imports;
    if table.header.struct_size as usize != core::mem::size_of::<CakeImportsV1>()
        || table.header.abi_major != ABI_MAJOR
        || table.header.abi_minor != ABI_MINOR
    {
        return status::INVALID_ARGUMENT;
    }
    // The entries this module's declared thread and its data directory need. A
    // module that cannot declare its thread is non-conforming (CAKE-ABI-014); a
    // module that cannot obtain the directory its Plan grants it has nowhere to
    // put the child's output and will not put it anywhere else; a module with
    // no monotonic clock has no way to express a bound (CAKE-ABI-013). Each is
    // refused here rather than discovered mid run, and a null function pointer
    // is a jump to address zero, not a refusal.
    if table.owned_thread_register.is_none()
        || table.owned_thread_unregister.is_none()
        || table.epoch_enter.is_none()
        || table.epoch_exit.is_none()
        || table.monotonic_ns.is_none()
        || table.resource_map.is_none()
    {
        return status::NOT_SUPPORTED;
    }
    // Specification 5.2 encoding 0: module-defined bytes, whose
    // canonicalization is this module schema's own.
    if ctx.config_encoding != 0 {
        return status::NOT_SUPPORTED;
    }
    if ctx.config_bytes.is_null() || ctx.config_size == 0 {
        return status::INVALID_ARGUMENT;
    }
    let size = ctx.config_size as usize;
    if size > wire::CONFIG_COPY_CAPACITY {
        return status::INVALID_ARGUMENT;
    }

    SUP.reset();
    // CAKE-INST-003: the bytes are copied once, here, and Cake's own buffer is
    // never retained past this callback.
    let bytes = CONFIG_BYTES.get();
    *bytes = [0u8; wire::CONFIG_COPY_CAPACITY];
    core::ptr::copy_nonoverlapping(ctx.config_bytes, bytes.as_mut_ptr(), size);

    let cfg = match wire::decode(&bytes[..size]) {
        Ok(cfg) => cfg,
        Err(refusal) => {
            *CONFIG.get() = None;
            // An unsupported schema version refuses loudly and differently from
            // bytes that are not this schema at all, so an operator who
            // deployed a newer configuration against an older capsule sees
            // which of the two happened.
            return match refusal {
                ConfigRefusal::UnsupportedVersion(_) => status::NOT_SUPPORTED,
                _ => status::INVALID_ARGUMENT,
            };
        }
    };
    *CONFIG.get() = Some(cfg);

    // The argument and environment vectors `execve(2)` will be given, built
    // once out of the module's own copy so that the child's exec needs no
    // allocation and no string handling at all.
    let argv = ARGV.get();
    *argv = [core::ptr::null(); wire::MAX_ARGV + 1];
    let mut n = 0usize;
    while n < cfg.argv_count as usize {
        argv[n] = bytes[cfg.argv[n].start..].as_ptr();
        n += 1;
    }
    let envp = ENVP.get();
    *envp = [core::ptr::null(); wire::MAX_ENV + 1];
    let mut n = 0usize;
    while n < cfg.env_count as usize {
        envp[n] = bytes[cfg.env[n].start..].as_ptr();
        n += 1;
    }
    // The safe-stop command's vector, built in the same place and out of the
    // same copy, so the post-exit path allocates and handles no strings either.
    let safe = SAFE_ARGV.get();
    *safe = [core::ptr::null(); wire::MAX_SAFE_STOP_ARGV + 1];
    let mut n = 0usize;
    while n < cfg.safe_stop_argv_count as usize {
        safe[n] = bytes[cfg.safe_stop_argv[n].start..].as_ptr();
        n += 1;
    }

    RESIDENT_PID.store(sys::own_pid(), Ordering::Release);
    SUP.table_addr.store(ctx.imports as u64, Ordering::Release);
    SUP.kernel_context
        .store(table.kernel_context, Ordering::Relaxed);
    // OUR FORK (see payload/README.md): the handle comes from the engine's
    // per-slot handle, which is unique across every instance in the process,
    // instead of from a counter inside this mapping. Upstream:
    //     let ordinal = SUP.handles_minted.fetch_add(1, Ordering::AcqRel) + 1;
    // Every capsule copy is its own mapping, so that counter restarts at 1 and
    // two instances mint the same handle; the engine keys its published ports by
    // this value and refuses the second publication (`PortRefused`).
    let _ = SUP.handles_minted.fetch_add(1, Ordering::AcqRel);
    let ordinal = ctx.slot_handle;
    let handle = (INSTANCE_HANDLE_TAG << INSTANCE_HANDLE_TAG_SHIFT) | ordinal;
    SUP.phase.store(PHASE_CREATED, Ordering::Release);
    SUP.instance.store(handle, Ordering::Release);
    *out = handle;
    status::OK
}

unsafe extern "C" fn publish_provisions(
    handle: cake_instance_t,
    set: *mut CakeProvisionSetV1,
) -> cake_status_t {
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return status::INVALID_ARGUMENT;
    }
    if set.is_null() {
        return status::INVALID_ARGUMENT;
    }
    let set = &mut *set;
    if set.header.struct_size as usize != core::mem::size_of::<CakeProvisionSetV1>()
        || set.header.abi_major != ABI_MAJOR
        || set.header.abi_minor != ABI_MINOR
    {
        return status::INVALID_ARGUMENT;
    }
    // A supervisor publishes nothing and still implements the callback,
    // returning an empty validated set (CAKE-ABI-008). Neither the records
    // pointer nor the capacity is touched (CAKE-BIND-001).
    set.count = 0;
    SUP.phase.store(PHASE_PUBLISHED, Ordering::Release);
    status::OK
}

unsafe extern "C" fn bind(
    handle: cake_instance_t,
    snapshot: *const CakeBindingSnapshotV1,
) -> cake_status_t {
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return status::INVALID_ARGUMENT;
    }
    if snapshot.is_null() {
        return status::INVALID_ARGUMENT;
    }
    let snap = &*snapshot;
    if snap.header.struct_size as usize != core::mem::size_of::<CakeBindingSnapshotV1>()
        || snap.header.abi_major != ABI_MAJOR
        || snap.header.abi_minor != ABI_MINOR
    {
        return status::INVALID_ARGUMENT;
    }
    // This module declares no requirement, so a candidate that carries a target
    // for it is a candidate for some other module (CAKE-BIND-006 has nothing to
    // cache here either: what survives this callback is a phase, not a target).
    if snap.count != 0 {
        return status::REJECTED;
    }
    SUP.phase.store(PHASE_BOUND, Ordering::Release);
    status::OK
}

unsafe extern "C" fn initialize(handle: cake_instance_t) -> cake_status_t {
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return status::INVALID_ARGUMENT;
    }
    if SUP.phase.load(Ordering::Acquire) != PHASE_BOUND {
        return status::INVALID_STATE;
    }
    SUP.phase.store(PHASE_INITIALIZED, Ordering::Release);
    let Some(cfg) = SUP.config() else {
        return status::INVALID_STATE;
    };
    // The control for "the thread was created before activate": start the
    // declared thread one stage early, so Cake's own count of registrations at
    // the import table before `activate` was called can be nonzero.
    if cfg.has(wire::FLAG_EARLY_THREAD) {
        return start_thread();
    }
    status::OK
}

unsafe extern "C" fn activate(handle: cake_instance_t) -> cake_status_t {
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return status::INVALID_ARGUMENT;
    }
    let phase = SUP.phase.load(Ordering::Acquire);
    if phase != PHASE_INITIALIZED && phase != PHASE_QUIESCENT {
        return status::INVALID_STATE;
    }
    let Some(cfg) = SUP.config() else {
        return status::INVALID_STATE;
    };
    if !cfg.has(wire::FLAG_EARLY_THREAD) {
        let started = start_thread();
        if started != status::OK {
            // A module that cannot create or declare its thread fails here with
            // a typed status instead of running single threaded (Specification
            // 6.4, Appendix B).
            return started;
        }
    }
    // The ordering witness for Specification 6.4's "normal work begins only
    // after ACTIVE": this callback refuses to move the instance to ACTIVE until
    // the thread has said, by polling its gate at least once, that it reached
    // the gate. A thread that skipped the gate never polls, so this wait runs
    // its budget out and `activate` fails with a typed status rather than
    // reaching ACTIVE under a thread that is already spawning.
    if !cfg.has(wire::FLAG_EARLY_THREAD)
        && !wait_bounded(|| SUP.gate_polls.load(Ordering::Acquire) > 0)
    {
        stop_and_join_thread();
        return status::TIMEOUT;
    }
    SUP.phase.store(PHASE_ACTIVE, Ordering::Release);
    SUP.active_latch.store(1, Ordering::Release);
    status::OK
}

unsafe extern "C" fn prepare_quiesce(handle: cake_instance_t, deadline_ns: u64) -> cake_status_t {
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return status::INVALID_ARGUMENT;
    }
    let phase = SUP.phase.load(Ordering::Acquire);
    if phase != PHASE_ACTIVE && phase != PHASE_QUIESCENT {
        return status::INVALID_STATE;
    }
    // CAKE-LIFE-005: stop admitting new module-owned work, and request the
    // declared thread to drain. One store does both, before anything is waited
    // on: the thread spawns nothing further once it can see a drain request,
    // and the request stands even if the wait below times out.
    SUP.stop_requests.fetch_add(1, Ordering::AcqRel);

    let has_thread = SUP.thread.load(Ordering::Acquire) != 0;
    let mut satisfied = !has_thread || SUP.stopped.load(Ordering::Acquire) == 1;
    if !satisfied {
        if let Some(table) = SUP.table() {
            // CAKE-ABI-013: the deadline is Cake-comparable monotonic time, so
            // it is compared against Cake's own clock and never against a
            // reading this module made up. The iteration budget is the second
            // bound and is not redundant: a table publishing no clock answers 0
            // to every reading, and `0 < deadline_ns` would otherwise hold
            // forever.
            let mut left = WAIT_BUDGET;
            while !satisfied && left > 0 && now_ns(table) < deadline_ns {
                sys::yield_now();
                left -= 1;
                satisfied = SUP.stopped.load(Ordering::Acquire) == 1;
            }
        }
    }
    if !satisfied {
        // The deadline cannot be met. The instance stays ACTIVE so the request
        // is retryable, and the drain request above stands.
        return status::TIMEOUT;
    }
    if !join_thread() {
        return status::ERROR;
    }
    SUP.phase.store(PHASE_QUIESCENT, Ordering::Release);
    status::OK
}

unsafe extern "C" fn deactivate(handle: cake_instance_t) -> cake_status_t {
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return status::INVALID_ARGUMENT;
    }
    // CAKE-LIFE-006: nothing of this module may still be running here. The
    // thread was joined by `prepare_quiesce`; if one is somehow still live this
    // refuses rather than letting Cake proceed to unmap under it.
    if SUP.thread.load(Ordering::Acquire) != 0 {
        return status::BUSY;
    }
    if SUP.phase.load(Ordering::Acquire) != PHASE_QUIESCENT {
        return status::INVALID_STATE;
    }
    SUP.phase.store(PHASE_DEACTIVATED, Ordering::Release);
    status::OK
}

unsafe extern "C" fn destroy(handle: cake_instance_t) {
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return;
    }
    let fd = SUP.log_fd.swap(-1, Ordering::AcqRel);
    if fd >= 0 {
        sys::close(fd);
    }
    SUP.instance.store(0, Ordering::Release);
    SUP.table_addr.store(0, Ordering::Release);
    SUP.phase.store(PHASE_NONE, Ordering::Release);
    *CONFIG.get() = None;
}

/// The module's own record of what it supervised, read on Cake's thread
/// (Specification 16.4, CAKE-ABI-009).
///
/// **Gate 1 decision (T050): what the record's spare words carry.**
/// Specification 16.4 gives `cake_health_v1` a `flags`, a `code`, a
/// `reserved0`, a `sequence` and two argument words and assigns them no
/// module-facing meaning. This module reports its restart count, the last
/// child's `waitpid(2)` status word, the number of events its own budget
/// dropped, the number of children spawned, the lines it accounted for and the
/// running child's process id, in that order. The process id is there so a
/// supervising test can ask the operating system whether the child this module
/// spawned is still alive; it is host dependent and no evidence file carries
/// it.
unsafe extern "C" fn health(handle: cake_instance_t, out: *mut CakeHealthV1) -> cake_status_t {
    if out.is_null() {
        return status::INVALID_ARGUMENT;
    }
    if handle != SUP.instance.load(Ordering::Acquire) || handle == 0 {
        return status::INVALID_ARGUMENT;
    }
    *out = CakeHealthV1 {
        state: SUP.health.load(Ordering::Acquire),
        flags: SUP.restarts.load(Ordering::Acquire),
        code: SUP.last_status_word.load(Ordering::Acquire),
        reserved0: SUP.events_dropped.load(Ordering::Acquire),
        sequence: u64::from(SUP.spawns.load(Ordering::Acquire)),
        // A freestanding module has no clock of its own; Cake owns monotonic
        // time (CAKE-ABI-013) and this record carries none rather than
        // inventing one.
        changed_monotonic_ns: 0,
        arg0: SUP.lines.load(Ordering::Acquire),
        arg1: SUP.child_pid.load(Ordering::Acquire) as u32 as u64,
        reserved: [0; 2],
    };
    status::OK
}

static EXPORTS: CakeModuleExportsV1 = CakeModuleExportsV1 {
    header: header(EXPORTS_STRUCT_SIZE),
    create: Some(create),
    publish_provisions: Some(publish_provisions),
    bind: Some(bind),
    initialize: Some(initialize),
    activate: Some(activate),
    prepare_quiesce: Some(prepare_quiesce),
    deactivate: Some(deactivate),
    destroy: Some(destroy),
    // Owned thread, not callback: Cake schedules nothing for this module, so it
    // declares neither execution callback and both are null (CAKE-ABI-009).
    step: None,
    on_event: None,
    health: Some(health),
    reserved: [0; 8],
};

/// The process-lifetime immutable table `cake_module_entry_v1` returns
/// (CAKE-ABI-007).
pub static ENTRY: CakeModuleEntryV1 = CakeModuleEntryV1 {
    header: header(ENTRY_STRUCT_SIZE),
    implementation_id: IMPLEMENTATION_ID,
    descriptor_sha256: DESCRIPTOR_SHA256,
    flags: 0,
    exports: &EXPORTS,
    build_id: BUILD_ID,
    reserved: [0; 5],
};
