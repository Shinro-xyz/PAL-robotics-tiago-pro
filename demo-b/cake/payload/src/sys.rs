//! Every platform entry point this module payload calls, hand declared.
//!
//! # Gate 1 decision (T050): the child-creation mechanism, and why it is not
//! `posix_spawn`
//!
//! **Decision.** A supervised child is created with `fork(2)` on the module's
//! own registered owned thread; between the fork and the `execve(2)` the child
//! calls `prctl(PR_SET_PDEATHSIG, SIGKILL)` on itself, so the kernel kills the
//! child the moment the thread that forked it stops existing. This file is the
//! code location that decides it and `docs/gate1-encoding-decisions.md` records
//! it citing this file.
//!
//! **Why not `posix_spawn(3)`.** The task contract names `posix_spawn` in its
//! extern list, and it is the ordinary answer for "spawn a process". It cannot
//! be the answer here, and the contract's own parenthetical says why without
//! drawing the conclusion: PR_SET_PDEATHSIG is a property the **child** sets on
//! itself, and it is cleared across `fork(2)` precisely so that a child does not
//! inherit its parent's setting. `posix_spawn` publishes no hook that runs in
//! the child between the fork and the exec: glibc 2.39's `spawn.h` offers
//! `POSIX_SPAWN_RESETIDS`, `SETPGROUP`, `SETSIGDEF`, `SETSIGMASK`,
//! `SETSCHEDPARAM`, `SETSCHEDULER`, `USEVFORK`, `SETSID` and `SETCGROUP`, and
//! file actions for `open`, `close`, `dup2`, `chdir`, `fchdir`, `closefrom` and
//! `tcsetpgrp`. None of them runs `prctl`. A child spawned through
//! `posix_spawn` therefore carries no parent-death signal, and the property
//! FR-001 requires ("the child MUST NOT outlive the resident") would hold for a
//! clean shutdown and fail for exactly the case the demo exists to show, a
//! SIGKILLed resident, where no instruction of this module runs again. The
//! alternatives that keep `posix_spawn` all move the guarantee off the module:
//! a child that watches an inherited pipe for end of file, or a trampoline
//! binary that calls `prctl` and execs the real command, both require the child
//! to cooperate, and the child is the operator's configuration. So the spawn is
//! `fork` and `execve`, which is what `posix_spawn` itself is built from, with
//! one extra async-signal-safe call in the child.
//!
//! **The consequence, stated rather than hidden.** PR_SET_PDEATHSIG fires on
//! the death of the **thread** that forked, not of the process. Every thread of
//! a SIGKILLed process dies, so the resident case is covered; but the child also
//! dies if this module's owned thread alone stops while the resident lives.
//! That is measured on both paths rather than argued
//! (`crates/lekiwi-supervisor/tests/capsule.rs`), each against a control that
//! omits the `prctl` call and leaves a survivor.
//!
//! **What in the child is async-signal-safe.** Between `fork` and `execve` the
//! child calls only `prctl`, `dup2`, `close`, `chdir`, `write`, `execve` and
//! `_exit`, every one of them a thin system-call wrapper, plus
//! `__errno_location`, which is a thread-local address. Nothing allocates,
//! takes a lock or formats.
//!
//! Nothing else in this file is a choice: every declaration below is the entry
//! point exactly as the Linux hosted ABI profile of Specification 1.1 declares
//! it, taken from `libc.so.6`, the one shared library the active target profile
//! allows (Specification 10.3, Dependencies row). The `#[link]` attribute makes
//! that dependency declared rather than implicit, the same way
//! `fixtures/modules/src/thread.rs` declares `pthread_create`: without it a
//! `#![no_std]` payload links no C library at all and these become undefined
//! symbols the dynamic loader happens to satisfy from whatever is already in the
//! process, which is the one thing the Dependencies row exists to refuse.

use core::ffi::c_void;

#[allow(non_camel_case_types)]
pub type c_int = i32;
#[allow(non_camel_case_types)]
pub type c_uint = u32;
#[allow(non_camel_case_types)]
pub type c_long = i64;
#[allow(non_camel_case_types)]
pub type c_ulong = u64;
#[allow(non_camel_case_types)]
pub type pid_t = i32;
/// `pthread_t` is `unsigned long` in the glibc Linux ABI on both v1 machines
/// (Specification 1.1: `x86_64-linux-gnu` and `aarch64-linux-gnu`).
#[allow(non_camel_case_types)]
pub type pthread_t = u64;

/// `struct pollfd` (`poll.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PollFd {
    pub fd: c_int,
    pub events: i16,
    pub revents: i16,
}

#[link(name = "c")]
extern "C" {
    /// `int pthread_create(pthread_t *, const pthread_attr_t *,`
    /// `void *(*)(void *), void *);` `attr` is always null here: this module
    /// asks for no stack size, no scheduling policy and no detach state, so the
    /// thread it declares is the platform default one and the module makes no
    /// scheduling claim.
    pub fn pthread_create(
        thread: *mut pthread_t,
        attr: *const c_void,
        start_routine: extern "C" fn(*mut c_void) -> *mut c_void,
        arg: *mut c_void,
    ) -> c_int;

    /// `int pthread_join(pthread_t, void **);`
    pub fn pthread_join(thread: pthread_t, retval: *mut *mut c_void) -> c_int;

    /// `int sched_yield(void);` Used only in this module's bounded wait loops.
    pub fn sched_yield() -> c_int;

    /// `pid_t fork(void);`
    pub fn fork() -> pid_t;

    /// `int execve(const char *, char *const [], char *const []);`
    pub fn execve(path: *const u8, argv: *const *const u8, envp: *const *const u8) -> c_int;

    /// `int prctl(int option, ...);` Called with
    /// [`PR_SET_PDEATHSIG`] in the forked child, before `execve`.
    pub fn prctl(option: c_int, ...) -> c_int;

    /// `pid_t waitpid(pid_t, int *, int);`
    pub fn waitpid(pid: pid_t, status: *mut c_int, options: c_int) -> pid_t;

    /// `int kill(pid_t, int);`
    pub fn kill(pid: pid_t, sig: c_int) -> c_int;

    /// `int pipe(int [2]);` The child's standard output and standard error.
    pub fn pipe(fds: *mut c_int) -> c_int;

    /// `int pipe2(int [2], int flags);` The exec-status pipe, opened
    /// `O_CLOEXEC` so that a successful `execve` closes it and the parent reads
    /// end of file, while a failing `execve` leaves the child's own error
    /// number in it. This is how a spawn failure becomes a typed event instead
    /// of an ordinary child exit.
    pub fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;

    /// `ssize_t read(int, void *, size_t);`
    pub fn read(fd: c_int, buf: *mut u8, count: usize) -> isize;

    /// `ssize_t write(int, const void *, size_t);`
    pub fn write(fd: c_int, buf: *const u8, count: usize) -> isize;

    /// `int close(int);`
    pub fn close(fd: c_int) -> c_int;

    /// `int dup2(int, int);`
    pub fn dup2(oldfd: c_int, newfd: c_int) -> c_int;

    /// `int open(const char *, int, ...);`
    pub fn open(path: *const u8, flags: c_int, ...) -> c_int;

    /// `int chdir(const char *);` The child's working directory comes from the
    /// immutable configuration and is set in the child, never in the resident.
    pub fn chdir(path: *const u8) -> c_int;

    /// `int poll(struct pollfd *, nfds_t, int timeout);`
    ///
    /// The timeout argument is a scheduling hint and not a clock this module
    /// reads: every **bound** this module enforces (the restart backoff, the
    /// termination deadline) is a comparison of two readings of Cake's own
    /// `monotonic_ns` import (CAKE-ABI-013). This module reads no clock of its
    /// own, and no wall clock anywhere.
    pub fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;

    /// `void _exit(int);` The only exit path the forked child ever takes.
    pub fn _exit(status: c_int) -> !;

    /// `pid_t getpid(void);` Read once on the lifecycle thread, so the forked
    /// child can tell whether the resident is still its parent.
    pub fn getpid() -> pid_t;

    /// `pid_t getppid(void);` Called in the forked child only.
    pub fn getppid() -> pid_t;

    /// glibc's `errno` accessor. A thread-local address; async-signal-safe.
    pub fn __errno_location() -> *mut c_int;
}

/// This process's own identifier.
#[must_use]
pub fn own_pid() -> pid_t {
    // SAFETY: `getpid` takes no arguments and cannot fail.
    unsafe { getpid() }
}

/// `PR_SET_PDEATHSIG` (`linux/prctl.h`), option 1: "Set the parent-death
/// signal of the calling process".
pub const PR_SET_PDEATHSIG: c_int = 1;

/// `SIGTERM`, the first signal a supervised child is asked to stop with.
pub const SIGTERM: c_int = 15;
/// `SIGKILL`, the signal a child that ignored SIGTERM is stopped with at the
/// authored deadline, and the parent-death signal this module installs.
pub const SIGKILL: c_int = 9;

/// The interrupt signal. Named here only so a reader of this file finds the
/// number a configuration would carry to ask for it; nothing in this module
/// sends it unless a configuration names it. See
/// `docs/gate1-encoding-decisions.md` for why a per-child stop signal exists.
pub const SIGINT: c_int = 2;

/// `O_CLOEXEC`, `O_WRONLY`, `O_CREAT`, `O_APPEND` and `O_TRUNC` (`fcntl.h`),
/// same values on both v1 machines.
pub const O_CLOEXEC: c_int = 0o2_000_000;
pub const O_WRONLY: c_int = 1;
pub const O_CREAT: c_int = 0o100;
pub const O_APPEND: c_int = 0o2000;
pub const O_TRUNC: c_int = 0o1000;

/// `POLLIN` and `POLLHUP` (`poll.h`).
pub const POLLIN: i16 = 0x001;
pub const POLLHUP: i16 = 0x010;

/// `ENOENT`, the error number an `execve` of a command that is not there
/// reports. Named so the module can tell a missing command from any other
/// spawn failure without reading a string.
pub const ENOENT: c_int = 2;

/// `EINTR`, the error number a call interrupted by a signal reports.
pub const EINTR: c_int = 4;

/// `EAGAIN`, the error number a non-blocking read with nothing to read, and a
/// `fork` the system has no resources for, both report.
pub const EAGAIN: c_int = 11;

/// The file mode a module-owned log file is created with: owner read and
/// write, and nothing for anyone else. The same posture
/// `cake_runtime::resources` gives the data directory it hands out.
pub const LOG_FILE_MODE: c_uint = 0o600;

/// The current error number.
///
/// # Safety
/// Reads the calling thread's own `errno` slot.
pub unsafe fn errno() -> c_int {
    *__errno_location()
}

/// Offer the processor to another runnable thread. Used inside this module's
/// bounded wait loops so a wait does not spin a whole core.
pub fn yield_now() {
    // SAFETY: `sched_yield` takes no arguments and cannot fail in a way this
    // module must act on.
    unsafe {
        sched_yield();
    }
}

/// Exit status the forked child uses when `execve` did not happen at all: the
/// conventional shell value for "command not executable". Only ever observed
/// alongside the error number the child wrote to the exec-status pipe, which is
/// what the module actually reports.
pub const CHILD_EXEC_FAILED_STATUS: c_int = 126;

/// `WNOHANG` (`sys/wait.h`).
pub const WNOHANG: c_int = 1;

/// Whether a `waitpid(2)` status word says the child exited normally, and with
/// what code. Written out rather than taken from a macro because a freestanding
/// payload has no `sys/wait.h`.
#[must_use]
pub const fn wait_exited(status: c_int) -> bool {
    (status & 0x7f) == 0
}

/// The exit code of a status word for which [`wait_exited`] holds.
#[must_use]
pub const fn wait_exit_status(status: c_int) -> c_int {
    (status >> 8) & 0xff
}

/// Whether a `waitpid(2)` status word says the child was terminated by a
/// signal, and which one.
#[must_use]
pub const fn wait_signalled(status: c_int) -> bool {
    let low = status & 0x7f;
    low != 0 && low != 0x7f
}

/// The terminating signal of a status word for which [`wait_signalled`] holds.
#[must_use]
pub const fn wait_term_signal(status: c_int) -> c_int {
    status & 0x7f
}

/// A `c_long` cast that keeps the module free of a `TryFrom` import.
#[must_use]
pub const fn as_long(value: usize) -> c_long {
    value as c_long
}
