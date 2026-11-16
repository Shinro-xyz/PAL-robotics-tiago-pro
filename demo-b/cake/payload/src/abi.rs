//! The public v1 structures this module payload needs, declared for a
//! freestanding module ELF.
//!
//! `crates/cake-abi` is the repository's source of truth for these layouts, but
//! it is a `std` crate: linking it into a module ELF would drag the Rust
//! standard library in, and the standard library registers an `.init_array`
//! entry that CAKE-LOAD-001 rejects. The declarations below are therefore a
//! freestanding mirror of the same shape `fixtures/modules/src/abi.rs` carries,
//! and [`DECLARED_LAYOUT`] republishes the size, alignment and every field
//! offset the Rust compiler actually gave them here. The supervisor crate's own
//! test holds that table equal to `cake_abi::types` field for field
//! (`crates/lekiwi-supervisor/tests/capsule.rs`), so a transcription error in
//! this file fails a test rather than producing a module that reads Cake's
//! bytes at the wrong offsets.
//!
//! Field names, field order and field types are transcribed from Cake
//! Specification v1.1 sections 3.1, 2.2, 4.2, 4.3, 5.1, 5.3, 6.4, 7.1, 7.2,
//! 16.4, 21 and Appendix A.

use core::mem::{align_of, offset_of, size_of};

/// `typedef int32_t cake_status_t;` (Specification 4.3).
#[allow(non_camel_case_types)]
pub type cake_status_t = i32;

/// Process-local module instance handle; 0 invalid (Specification 2.4).
#[allow(non_camel_case_types)]
pub type cake_instance_t = u64;

/// Process-local resource handle; 0 invalid (Specification 2.4, 14.2).
#[allow(non_camel_case_types)]
pub type cake_resource_handle_t = u64;

/// Specification 3.1, extensible root header.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeAbiHeaderV1 {
    pub struct_size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
}

/// Specification 2.2. RFC 9562 canonical byte sequence.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeUuidV1 {
    pub bytes: [u8; 16],
}

/// Specification 2.2. Hash-derived compact identifier; not a UUID.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeId128V1 {
    pub bytes: [u8; 16],
}

/// Specification 2.2. `algorithm` 1 is SHA-256; `size` is 32 in v1.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeDigest32V1 {
    pub algorithm: u16,
    pub size: u16,
    pub bytes: [u8; 32],
    pub reserved: u32,
}

/// Specification 16.4. Borrowed for the callback only.
#[repr(C)]
pub struct CakeBytesViewV1 {
    pub ptr: *const u8,
    pub len: u64,
}

/// Specification 4.2. `struct_size` is 128 for v1.0.
#[repr(C)]
pub struct CakeModuleEntryV1 {
    pub header: CakeAbiHeaderV1,
    pub implementation_id: CakeId128V1,
    pub descriptor_sha256: [u8; 32],
    pub flags: u64,
    pub exports: *const CakeModuleExportsV1,
    pub build_id: CakeUuidV1,
    pub reserved: [u64; 5],
}

// The entry table is a process-lifetime immutable static (CAKE-ABI-007); the
// raw pointer it carries is to another such static in the same module.
unsafe impl Sync for CakeModuleEntryV1 {}

/// Specification 4.3. `step`, `on_event` and `health` may be null
/// (CAKE-ABI-009); the other eight callbacks must not be (CAKE-ABI-008).
#[repr(C)]
pub struct CakeModuleExportsV1 {
    pub header: CakeAbiHeaderV1,
    pub create: Option<
        unsafe extern "C" fn(*const CakeCreateContextV1, *mut cake_instance_t) -> cake_status_t,
    >,
    pub publish_provisions:
        Option<unsafe extern "C" fn(cake_instance_t, *mut CakeProvisionSetV1) -> cake_status_t>,
    pub bind: Option<
        unsafe extern "C" fn(cake_instance_t, *const CakeBindingSnapshotV1) -> cake_status_t,
    >,
    pub initialize: Option<unsafe extern "C" fn(cake_instance_t) -> cake_status_t>,
    pub activate: Option<unsafe extern "C" fn(cake_instance_t) -> cake_status_t>,
    pub prepare_quiesce: Option<unsafe extern "C" fn(cake_instance_t, u64) -> cake_status_t>,
    pub deactivate: Option<unsafe extern "C" fn(cake_instance_t) -> cake_status_t>,
    pub destroy: Option<unsafe extern "C" fn(cake_instance_t)>,
    pub step:
        Option<unsafe extern "C" fn(cake_instance_t, *const CakeExecContextV1) -> cake_status_t>,
    pub on_event: Option<
        unsafe extern "C" fn(
            cake_instance_t,
            *const CakeExecContextV1,
            *const CakeEventV1,
            *const CakeBytesViewV1,
        ) -> cake_status_t,
    >,
    pub health: Option<unsafe extern "C" fn(cake_instance_t, *mut CakeHealthV1) -> cake_status_t>,
    pub reserved: [u64; 8],
}

// Immutable for the lifetime of the mapping, like the entry table above.
unsafe impl Sync for CakeModuleExportsV1 {}

/// Specification 5.1.
#[repr(C)]
pub struct CakeCreateContextV1 {
    pub header: CakeAbiHeaderV1,
    pub slot_uuid: CakeUuidV1,
    pub slot_handle: u64,
    pub generation: u64,
    pub imports: *const CakeImportsV1,
    pub config_bytes: *const u8,
    pub config_size: u64,
    pub config_schema_id: CakeId128V1,
    pub config_schema_version: u32,
    pub config_encoding: u32,
    pub config_digest: CakeDigest32V1,
    pub candidate_epoch: u64,
    pub transaction_handle: u64,
    pub reserved: [u64; 2],
}

/// Specification 5.3. `table_addr` is a process address, 0 only for a
/// resource-only provision.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeProvisionV1 {
    pub contract_id: CakeId128V1,
    pub contract_major: u16,
    pub contract_minor: u16,
    pub provision_index: u32,
    pub table_addr: u64,
    pub context: u64,
    pub flags: u64,
    pub reserved: [u64; 2],
}

/// Specification 5.3. Cake allocates the record buffer; the module must not
/// replace the records pointer or write beyond capacity (CAKE-BIND-001).
#[repr(C)]
pub struct CakeProvisionSetV1 {
    pub header: CakeAbiHeaderV1,
    pub capacity: u32,
    pub count: u32,
    pub records: *mut CakeProvisionV1,
    pub reserved: u64,
}

/// Specification 7.1.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeBindingTargetV1 {
    pub contract_id: CakeId128V1,
    pub contract_major: u16,
    pub contract_minor: u16,
    pub requirement_index: u32,
    pub provider_slot: u64,
    pub provider_generation: u64,
    pub table_addr: u64,
    pub context: u64,
    pub flags: u64,
}

/// Specification 7.1. The snapshot and its target records are immutable
/// (CAKE-BIND-004).
#[repr(C)]
pub struct CakeBindingSnapshotV1 {
    pub header: CakeAbiHeaderV1,
    pub born_epoch: u64,
    pub count: u32,
    pub reserved0: u32,
    pub targets: *const CakeBindingTargetV1,
    pub binding_revision: u64,
    pub reserved1: u64,
}

/// Specification 6.4 and 7.2. Carries the guard's coherent binding snapshot.
#[repr(C)]
pub struct CakeExecContextV1 {
    pub header: CakeAbiHeaderV1,
    pub monotonic_ns: u64,
    pub epoch: u64,
    pub binding_snapshot_addr: u64,
    pub deadline_ns: u64,
    pub sequence: u64,
    pub flags: u64,
    pub reserved: u64,
}

/// Specification 16.4.
#[repr(C)]
pub struct CakeEventV1 {
    pub event_code: u32,
    pub severity: u16,
    pub flags: u16,
    pub sequence: u64,
    pub monotonic_ns: u64,
    pub subject_handle: u64,
    pub arg0: u64,
    pub arg1: u64,
}

/// Specification 16.4. `state` is one of UNKNOWN, HEALTHY, DEGRADED, FAULTED.
#[repr(C)]
pub struct CakeHealthV1 {
    pub state: u32,
    pub flags: u32,
    pub code: i32,
    pub reserved0: u32,
    pub sequence: u64,
    pub changed_monotonic_ns: u64,
    pub arg0: u64,
    pub arg1: u64,
    pub reserved: [u64; 2],
}

/// Specification 7.2. `token` 0 means the guard is inactive.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeEpochGuardV1 {
    pub token: u64,
    pub epoch: u64,
    pub binding_snapshot_addr: u64,
    pub reserved: u64,
}

/// Specification Appendix A. The region view the class 5 resource operation
/// fills: on entry `base_addr` is a buffer this module owns and `byte_size` its
/// capacity, on success `byte_size` is the path length Cake copied into it
/// (`crates/cake-runtime/src/create.rs`, `recording_resource_map`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CakeRegionViewV1 {
    pub handle: cake_resource_handle_t,
    pub base_addr: u64,
    pub byte_size: u64,
    pub generation: u64,
    pub flags: u64,
    pub reserved: u64,
}

/// Specification 21, the reference import table: the resident control services
/// a module cannot implement on its own.
#[repr(C)]
pub struct CakeImportsV1 {
    pub header: CakeAbiHeaderV1,
    pub kernel_context: u64,
    pub emit_event: Option<
        unsafe extern "C" fn(
            u64,
            cake_instance_t,
            *const CakeEventV1,
            *const CakeBytesViewV1,
        ) -> cake_status_t,
    >,
    pub report_health:
        Option<unsafe extern "C" fn(u64, cake_instance_t, *const CakeHealthV1) -> cake_status_t>,
    pub epoch_enter:
        Option<unsafe extern "C" fn(u64, cake_instance_t, *mut CakeEpochGuardV1) -> cake_status_t>,
    pub epoch_exit: Option<unsafe extern "C" fn(u64, *mut CakeEpochGuardV1)>,
    pub resource_map: Option<
        unsafe extern "C" fn(
            u64,
            cake_resource_handle_t,
            u32,
            *mut CakeRegionViewV1,
        ) -> cake_status_t,
    >,
    pub resource_unmap: Option<unsafe extern "C" fn(u64, *mut CakeRegionViewV1)>,
    pub monotonic_ns: Option<unsafe extern "C" fn(u64) -> u64>,
    pub owned_thread_register:
        Option<unsafe extern "C" fn(u64, cake_instance_t, *mut u64) -> cake_status_t>,
    pub owned_thread_unregister: Option<unsafe extern "C" fn(u64, u64)>,
    pub reserved: [u64; 9],
}

// The table Cake hands a module at `create` is Cake's, is immutable for the
// instance lifetime, and is read from the module's own declared thread as well
// as from its lifecycle callbacks (Specification 21, CAKE-ABI-014).
unsafe impl Sync for CakeImportsV1 {}

/// The four health states Specification 16.4 names for `cake_health_v1.state`.
/// The Specification names the states but assigns them no numbers; these are
/// the Gate 0 numerals `fixtures/modules/src/abi.rs` already publishes and this
/// module reuses them rather than minting a second set.
pub mod health_state {
    pub const UNKNOWN: u32 = 0;
    pub const HEALTHY: u32 = 1;
    pub const DEGRADED: u32 = 2;
    pub const FAULTED: u32 = 3;
}

/// `struct_size` for `cake_module_entry_v1`, read back out of the Rust layout
/// rather than written down (Specification 3.1).
pub const ENTRY_STRUCT_SIZE: u32 = size_of::<CakeModuleEntryV1>() as u32;
/// `struct_size` for `cake_module_exports_v1`.
pub const EXPORTS_STRUCT_SIZE: u32 = size_of::<CakeModuleExportsV1>() as u32;

/// The v1.0 ABI level (Specification Appendix A, `CAKE_ABI_MAJOR`).
pub const ABI_MAJOR: u16 = 1;
/// The v1.0 ABI level (Specification Appendix A, `CAKE_ABI_MINOR`).
pub const ABI_MINOR: u16 = 0;

/// A v1.0 root header for a table of `struct_size` bytes.
#[must_use]
pub const fn header(struct_size: u32) -> CakeAbiHeaderV1 {
    CakeAbiHeaderV1 {
        struct_size,
        abi_major: ABI_MAJOR,
        abi_minor: ABI_MINOR,
    }
}

/// One structure's layout as the Rust compiler laid it out here.
pub struct Decl {
    /// The C name the published ABI uses.
    pub name: &'static str,
    pub size: usize,
    pub align: usize,
    /// Field name and byte offset, in declaration order.
    pub fields: &'static [(&'static str, usize)],
}

macro_rules! decl {
    ($c_name:literal, $ty:ty, [$($field:ident),* $(,)?]) => {
        Decl {
            name: $c_name,
            size: size_of::<$ty>(),
            align: align_of::<$ty>(),
            fields: &[$((stringify!($field), offset_of!($ty, $field))),*],
        }
    };
}

/// Every structure this module payload declares, with the size, alignment and
/// field offsets it actually has. `crates/lekiwi-supervisor/tests/capsule.rs`
/// holds this equal to `cake_abi::types` for each entry.
pub static DECLARED_LAYOUT: &[Decl] = &[
    decl!(
        "cake_abi_header_v1",
        CakeAbiHeaderV1,
        [struct_size, abi_major, abi_minor]
    ),
    decl!("cake_uuid_v1", CakeUuidV1, [bytes]),
    decl!("cake_id128_v1", CakeId128V1, [bytes]),
    decl!(
        "cake_digest32_v1",
        CakeDigest32V1,
        [algorithm, size, bytes, reserved]
    ),
    decl!("cake_bytes_view_v1", CakeBytesViewV1, [ptr, len]),
    decl!(
        "cake_module_entry_v1",
        CakeModuleEntryV1,
        [
            header,
            implementation_id,
            descriptor_sha256,
            flags,
            exports,
            build_id,
            reserved
        ]
    ),
    decl!(
        "cake_module_exports_v1",
        CakeModuleExportsV1,
        [
            header,
            create,
            publish_provisions,
            bind,
            initialize,
            activate,
            prepare_quiesce,
            deactivate,
            destroy,
            step,
            on_event,
            health,
            reserved
        ]
    ),
    decl!(
        "cake_create_context_v1",
        CakeCreateContextV1,
        [
            header,
            slot_uuid,
            slot_handle,
            generation,
            imports,
            config_bytes,
            config_size,
            config_schema_id,
            config_schema_version,
            config_encoding,
            config_digest,
            candidate_epoch,
            transaction_handle,
            reserved
        ]
    ),
    decl!(
        "cake_provision_v1",
        CakeProvisionV1,
        [
            contract_id,
            contract_major,
            contract_minor,
            provision_index,
            table_addr,
            context,
            flags,
            reserved
        ]
    ),
    decl!(
        "cake_provision_set_v1",
        CakeProvisionSetV1,
        [header, capacity, count, records, reserved]
    ),
    decl!(
        "cake_binding_target_v1",
        CakeBindingTargetV1,
        [
            contract_id,
            contract_major,
            contract_minor,
            requirement_index,
            provider_slot,
            provider_generation,
            table_addr,
            context,
            flags
        ]
    ),
    decl!(
        "cake_binding_snapshot_v1",
        CakeBindingSnapshotV1,
        [
            header,
            born_epoch,
            count,
            reserved0,
            targets,
            binding_revision,
            reserved1
        ]
    ),
    decl!(
        "cake_epoch_guard_v1",
        CakeEpochGuardV1,
        [token, epoch, binding_snapshot_addr, reserved]
    ),
    decl!(
        "cake_region_view_v1",
        CakeRegionViewV1,
        [handle, base_addr, byte_size, generation, flags, reserved]
    ),
    decl!(
        "cake_imports_v1",
        CakeImportsV1,
        [
            header,
            kernel_context,
            emit_event,
            report_health,
            epoch_enter,
            epoch_exit,
            resource_map,
            resource_unmap,
            monotonic_ns,
            owned_thread_register,
            owned_thread_unregister,
            reserved
        ]
    ),
    decl!(
        "cake_exec_context_v1",
        CakeExecContextV1,
        [
            header,
            monotonic_ns,
            epoch,
            binding_snapshot_addr,
            deadline_ns,
            sequence,
            flags,
            reserved
        ]
    ),
    decl!(
        "cake_event_v1",
        CakeEventV1,
        [
            event_code,
            severity,
            flags,
            sequence,
            monotonic_ns,
            subject_handle,
            arg0,
            arg1
        ]
    ),
    decl!(
        "cake_health_v1",
        CakeHealthV1,
        [
            state,
            flags,
            code,
            reserved0,
            sequence,
            changed_monotonic_ns,
            arg0,
            arg1,
            reserved
        ]
    ),
];

/// The Specification 4.4 status codes this module returns. Zero is the only
/// generic success value (CAKE-ABI-011).
pub mod status {
    use super::cake_status_t;

    /// success
    pub const OK: cake_status_t = 0;
    /// unspecified module error
    pub const ERROR: cake_status_t = -1;
    /// invalid input supplied to callback
    pub const INVALID_ARGUMENT: cake_status_t = -2;
    /// callback not valid in current module state
    pub const INVALID_STATE: cake_status_t = -3;
    /// required external condition temporarily unavailable
    pub const UNAVAILABLE: cake_status_t = -4;
    /// requested optional behavior unsupported
    pub const NOT_SUPPORTED: cake_status_t = -5;
    /// deadline expired
    pub const TIMEOUT: cake_status_t = -6;
    /// module cannot enter requested lifecycle transition yet
    pub const BUSY: cake_status_t = -7;
    /// candidate binding, config or resource set intentionally rejected
    pub const REJECTED: cake_status_t = -10;
}
