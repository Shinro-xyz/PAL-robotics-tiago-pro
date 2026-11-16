//! The LeKiwi process-supervisor module ELF (T050; intake 005 FR-001, FR-002,
//! US1).
//!
//! One cdylib, one default-visible dynamic symbol, `cake_module_entry_v1`
//! (Cake Specification v1.1 section 4.1, CAKE-ABI-006), which returns the
//! process-lifetime immutable entry table in [`supervisor::ENTRY`].
//!
//! The crate is `#![no_std]` on purpose. A module payload must carry no
//! load-time constructor or destructor (CAKE-LOAD-001), and the Rust standard
//! library registers an `.init_array` entry of its own; linking it would make
//! this capsule non-conforming. Freestanding also means no unwinder is linked
//! at all, which is the structural half of CAKE-ABI-010: no panic, exception or
//! foreign-language unwind can cross a Cake ABI callback boundary from here,
//! because there is no unwinder in the module to carry one. Every failure path
//! in this crate returns a Specification 4.4 status instead.
//!
//! `DT_NEEDED` is exactly `libc.so.6`, the one shared library the active target
//! profile's `allowed_dependencies` names, so Specification 10.3's Dependencies
//! row admits this payload as a subset rather than in spite of it. Every entry
//! point it takes from there is hand declared in [`sys`], which is also where
//! the child-creation and child-death mechanism is decided and labelled.
//!
//! Two of the four modules below are compiled a second time, unchanged, into
//! the `lekiwi-supervisor` crate beside this one: [`wire`], the configuration
//! encoding, and [`events`], the six event codes. One definition, two
//! compilations, so a blob a test writes is a blob this module reads and a code
//! the registry publishes is a code this module emits.

#![no_std]
// OUR FORK ONLY. `unsafe_op_in_unsafe_fn` is edition-2024 style; this
// payload is edition 2021, where it is allow-by-default and the code
// compiles as it stands. The allow is here so that this vendored copy
// stays byte-identical to upstream except for the one handle line in
// `supervisor::create` documented in `../README.md`.
#![allow(unsafe_op_in_unsafe_fn)]

/// The version script this payload is linked with, embedded so that cargo
/// tracks it as an input of this crate.
///
/// Never read: the constant is discarded. It is here because
/// `--version-script` reaches the linker through `CARGO_ENCODED_RUSTFLAGS`
/// and cargo has no other way to know the file it names took part in the
/// link. Without this, an edit to `exports.map` left the previously linked
/// object in place and a test that reads the exported symbol set back would
/// have been reading a stale ELF.
const _: &str = include_str!("../exports.map");

pub mod abi;
pub mod events;
pub mod supervisor;
pub mod sys;
pub mod wire;

/// The panic handler this module ELF uses.
///
/// Only reachable if a `core` operation this crate performs were ever to panic;
/// none of them can, and `-C panic=abort` means there is no unwinder to carry a
/// panic across the ABI boundary in any case. Spinning rather than calling
/// `abort` keeps the handler itself free of a further call.
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// The personality routine the `core` objects this payload links against name.
///
/// It is never called. `core` is distributed compiled with `-C panic=unwind`,
/// so the few non-generic helpers this payload reaches (the ones a slice copy
/// or a bounds check calls when it fails) carry a `.gcc_except_table` and name
/// `rust_eh_personality`. This payload itself is built `-C panic=abort`, has no
/// unwinder linked and cannot unwind, so nothing ever walks one of those
/// tables. Defining the symbol here rather than leaving it undefined is what
/// keeps the payload loadable at all: Specification 10.3 requires immediate
/// binding (`-z now`), under which an undefined symbol is a load failure and
/// not a lazily discovered one. The version script keeps it local, so this
/// definition is not a second exported entry point (CAKE-ABI-006).
#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

// STV_HIDDEN on the definition above, which is what keeps it out of `.dynsym`
// altogether. The version script's `local: *` alone does not demote a symbol
// that a linked-in precompiled object also names through a dynamic relocation:
// the linker keeps it default-visible, which would be a second exported symbol
// and a Specification 10.3 "Entry symbol" refusal. The directive is the ELF
// assembler's own and is identical on both v1 machines (Specification 3.3,
// x86-64 and AArch64); it emits no instruction.
core::arch::global_asm!(".hidden rust_eh_personality");

/// Cake Specification v1.1 section 4.1:
/// `const struct cake_module_entry_v1 *cake_module_entry_v1(void);`
#[no_mangle]
pub extern "C" fn cake_module_entry_v1() -> *const abi::CakeModuleEntryV1 {
    &supervisor::ENTRY
}

/// A second default-visible symbol, compiled only under the
/// `second-export-control` feature and linked only into the control ELF this
/// crate's build script produces beside the real payload.
///
/// It exists so that "exported dynamic symbols beyond the entry point 0" is a
/// measurement: an assertion that no ELF in this repository could ever fail is
/// worse than no assertion, so the thing being excluded is constructed and the
/// same scan and the same Specification 10.3 "Entry symbol" row are required to
/// reject it. The capsule this repository admits is built without the feature
/// and this function is not in it.
#[cfg(feature = "second-export-control")]
#[no_mangle]
pub extern "C" fn cake_module_entry_v1_second_export_control() -> *const abi::CakeModuleEntryV1 {
    &supervisor::ENTRY
}

/// One load-time constructor, compiled only under the `constructor-control`
/// feature and linked only into the control ELF this crate's build script
/// produces beside the real payload (bead ck-ctor, T069).
///
/// It exists so that "load-time constructors 0" is a measurement rather than a
/// restatement. The payload this repository admits carries no `.init_array` at
/// all, so on that ELF alone a scan for constructors is an assertion with no
/// failing case; CAKE-LOAD-001 is the row the whole demo's loader trust
/// boundary rests on, so the thing being excluded is constructed here and the
/// same scan, and the same Specification 10.3 constructors row at admission,
/// are both required to reject it.
///
/// `#[used]` is what keeps the entry in the object file when nothing
/// references it, and `.init_array` is the section the dynamic loader runs at
/// map time. The function body is empty: what is being measured is the
/// presence of the entry, not anything it does.
#[cfg(feature = "constructor-control")]
#[used]
#[link_section = ".init_array"]
static CONSTRUCTOR_CONTROL: extern "C" fn() = constructor_control_entry;

/// The function [`CONSTRUCTOR_CONTROL`] installs. Never reached in any ELF
/// this repository admits, because no admitted ELF is built with the feature.
#[cfg(feature = "constructor-control")]
extern "C" fn constructor_control_entry() {}

// One reference to a libc symbol whose newest version on this target is above
// the active target profile's `libc_min`, compiled only under the
// `symbol-version-control` feature (bead ck-dep, T071). See
// [`SYMBOL_VERSION_CONTROL`].
#[cfg(feature = "symbol-version-control")]
extern "C" {
    fn arc4random() -> u32;
}

/// A reference to `arc4random`, whose newest version on this target is above
/// the active target profile's `libc_min`, compiled only under the
/// `symbol-version-control` feature (bead ck-dep, T071).
///
/// It exists so that "the highest required symbol version is at or below
/// libc_min" is a measurement. The payload this repository admits requires
/// GLIBC_2.17 for everything except `pthread_create` and `pthread_join`,
/// which are GLIBC_2.34, and a symbol's required version is the newest
/// version that defines it rather than the floor the build was pinned to:
/// raising the cross build floor alone therefore leaves every required
/// version where it was (measured at floor 2.38 on 2026-09-07), and the
/// check would have no failing case. `arc4random` is defined at GLIBC_2.36
/// on `aarch64-unknown-linux-gnu`, so a build of this feature at a floor of
/// 2.36 or above requires GLIBC_2.36 and the check refuses it by name.
///
/// `#[used]` keeps the reference in the object when nothing calls it, and
/// nothing does: no ELF this repository admits is built with the feature and
/// the control ELF is never mapped.
#[cfg(feature = "symbol-version-control")]
#[used]
static SYMBOL_VERSION_CONTROL: unsafe extern "C" fn() -> u32 = arc4random;
