//! The supervisor's immutable configuration schema: one encoding, decided
//! here, shared by the module payload and by the crate that writes blobs for
//! it.
//!
//! This file is `#![no_std]`-clean and carries no allocation, so it compiles
//! unchanged into the freestanding module ELF and into the `lekiwi-supervisor`
//! crate beside it (`#[path]`). One definition, two compilations: a blob a test
//! writes and a blob the module reads can never drift apart.
//!
//! # Gate 1 decision (T050): the configuration schema
//!
//! Specification 5.2 encoding 0 is "module-defined opaque bytes, whose
//! canonicalization is the module schema's own", and the Profile names no
//! process-supervisor configuration at all, so every byte of the layout below
//! is this repository's. The schema is
//! `dev.shinro.lekiwi.supervisor.config` at version [`SCHEMA_VERSION`]
//! (operator answer 1, intake 005 Clarifications). It is decided here and
//! recorded in `docs/gate1-encoding-decisions.md` citing this file.
//!
//! ```text
//! offset size field
//!      0    8 magic, the ASCII bytes of MAGIC
//!      8    4 schema_version, little endian; anything but SCHEMA_VERSION is
//!             refused at create
//!     12    4 flags, the control bits below; 0 in every deployment
//!     16    8 data_directory_handle, the PERSISTENCE grant this slot's Plan
//!             assigns it, the handle cake_runtime::resources::resource_handle
//!             derives from the grant name
//!     24    8 restart_backoff_ns, the first backoff step in monotonic
//!             nanoseconds; step n waits n times this
//!     32    8 terminate_deadline_ns, how long after SIGTERM a child that has
//!             not exited is sent SIGKILL, in monotonic nanoseconds
//!     40    8 log_byte_bound, the most bytes the module-owned log file may
//!             hold; output beyond it is counted and dropped
//!     48    4 restart_bound, restarts permitted after the first spawn
//!     52    4 argv_count, at least 1
//!     56    4 env_count
//!     60    4 stop_signal, the signal number `terminate_child` sends first;
//!             0 means [`DEFAULT_STOP_SIGNAL`]
//!     64    8 total_size, which must equal the blob length exactly
//!     72    4 safe_stop_argv_count, 0 when this configuration carries no
//!             post-exit safe-stop command
//!     76    4 reserved, must be 0
//!     80  ... the string table
//! ```
//!
//! The string table is a run of NUL-terminated byte strings in exactly this
//! order and no other: the log file name (relative to the granted data
//! directory), the child's working directory, `argv_count` argument strings
//! beginning with the program path, `env_count` environment strings, then
//! `safe_stop_argv_count` safe-stop argument strings beginning with the
//! safe-stop program path. The terminators are part of the encoding rather
//! than a convenience: the module hands the very bytes of its own copy to
//! `execve(2)`, which requires NUL-terminated strings, so a decoder that had
//! to append one would need an allocator the payload does not have.
//!
//! # Gate 1 decision (T065): the stop signal and the safe-stop command
//!
//! Version 1 of this schema hardcoded SIGTERM in `terminate_child` and carried
//! no post-exit command. Two fields are added here and the version is bumped
//! to 2 rather than the fields being smuggled into the version 1 layout: the
//! `reserved` word at offset 60 that version 1 required to be zero now carries
//! `stop_signal`, and offsets 72 and 76 are new header words, so a version 1
//! blob and a version 2 blob of the same strings differ in length as well as
//! in meaning. A decoder that read one as the other would read the string
//! table at the wrong offset, which is precisely the drift a version number
//! exists to refuse. [`decode`] therefore refuses every version but
//! [`SCHEMA_VERSION`] with [`ConfigRefusal::UnsupportedVersion`] carrying the
//! version it found, and the caller reports it beside [`SCHEMA_VERSION`] so a
//! refusal names both.
//!
//! The safe-stop command inherits the supervised child's working directory and
//! environment rather than carrying its own: it is the same deployment's own
//! shutdown step, its output is accounted against the same log bound, and a
//! second copy of the environment in the string table would be two places for
//! one fact.
//!
//! Every multi-byte field is little endian. Both v1 machines (Specification
//! 3.3, `x86_64-linux-gnu` and `aarch64-linux-gnu`) are little endian, and a
//! fixed endianness is what makes one committed known-answer vector
//! (`fixtures/gate3/supervisor/config-kat.txt`) an answer for both.

/// The eight magic bytes every blob of this schema begins with.
pub const MAGIC: [u8; 8] = *b"CAKESUPV";

/// The only schema version this module supports. A blob naming any other is
/// refused at create with `CAKE_STATUS_NOT_SUPPORTED`, loudly and before an
/// instance exists. Version 2 added `stop_signal` and the safe-stop command;
/// version 1 blobs are refused by the same rule as any other version.
pub const SCHEMA_VERSION: u32 = 2;

/// The canonical configuration schema name (operator answer 1). The `/1` of
/// `dev.shinro.lekiwi.supervisor.config/1` is [`SCHEMA_VERSION`], carried in
/// the Plan slot record's own `config_schema_version` field.
pub const SCHEMA_NAME: &str = "dev.shinro.lekiwi.supervisor.config";

/// The implementation name this module publishes (operator answer 1).
pub const IMPLEMENTATION_NAME: &str = "dev.shinro.lekiwi.supervisor";

/// The slot name the demo Plan gives this module (operator answer 1). Carried
/// here so the one place that decides the three authored names is this file.
pub const SLOT_NAME: &str = "supervisor.lekiwi";

/// The fixed header size in bytes.
pub const HEADER_SIZE: usize = 80;

/// **Gate 1 decision (T065).** The signal `terminate_child` sends first when a
/// configuration names none, and what a `stop_signal` of 0 decodes to.
///
/// SIGTERM, because it is the signal a process that has installed no handler
/// at all still dies from, and because it is what version 1 of this schema
/// hardcoded: a deployment that says nothing about its stop signal keeps the
/// behaviour it had. A deployment whose child releases what it holds only on a
/// different signal says so in this field; the reason that case exists is
/// operator configuration at deploy time and is documented in
/// `docs/gate1-encoding-decisions.md`, never implemented here.
pub const DEFAULT_STOP_SIGNAL: u32 = 15;

/// **Gate 1 decision (T065).** The largest signal number a configuration may
/// name.
///
/// The standard signals of both v1 machines (Specification 3.3) are 1 through
/// 31; above that are the real-time signals, whose numbers are platform
/// dependent and which this module has no use for. A blob naming a number
/// above this, and a blob naming SIGKILL, is refused as
/// [`ConfigRefusal::Malformed`] rather than truncated to something else:
/// SIGKILL cannot be caught, so a child could never run a cleanup handler for
/// it, and naming it as the *polite* stop signal would make the bounded wait
/// and the escalation that follows it meaningless.
pub const MAX_STOP_SIGNAL: u32 = 31;

/// The signal number a configuration may not name as its stop signal. The
/// escalation at the authored deadline still sends it.
pub const UNCATCHABLE_SIGNAL: u32 = 9;

/// **Gate 1 decision (T065).** The most argument strings one safe-stop command
/// may carry, and the size of the pointer array the payload builds for its
/// `execve(2)`. Smaller than [`MAX_ARGV`] because a shutdown step is a command
/// and not a program invocation with a configuration of its own; fixed because
/// the payload has no allocator.
pub const MAX_SAFE_STOP_ARGV: usize = 8;

/// **Gate 1 decision (T050).** The most configuration bytes one instance may
/// carry.
///
/// CAKE-INST-003 forbids a module from retaining `config_bytes` past `create`,
/// and a freestanding payload has no allocator, so `create` copies the whole
/// blob into a fixed buffer of this size and every string the module later
/// hands `execve(2)` points into that copy. A blob larger than this is refused
/// at create rather than truncated. The number is this repository's: research
/// found no configuration blob size limit in `cake-plan`, so nothing outside
/// this module constrains it.
pub const CONFIG_COPY_CAPACITY: usize = 4096;

/// **Gate 1 decision (T050).** The most argument strings and the most
/// environment strings one configuration may carry, and therefore the size of
/// the two pointer arrays the payload builds for `execve(2)`. Fixed because the
/// payload has no allocator.
pub const MAX_ARGV: usize = 32;
/// See [`MAX_ARGV`].
pub const MAX_ENV: usize = 32;

/// Control bit: create the owned thread in `initialize` rather than in
/// `activate`.
///
/// Every bit below is a **control**, exists so a measurement this module's
/// tests take can be nonzero, and is 0 in every deployment configuration. They
/// are the same shape as `fixtures/modules/src/config.rs`'s misbehaviour bits
/// and are named in `docs/gate1-encoding-decisions.md` for that reason.
pub const FLAG_EARLY_THREAD: u32 = 1 << 0;

/// Control bit: do not install the parent-death signal in the forked child.
/// The control for "the child cannot outlive the resident": with this bit set
/// the child survives both a resident SIGKILL and an owned-thread stop, so the
/// zero the nominal configuration reports is a measurement.
pub const FLAG_NO_DEATH_SIGNAL: u32 = 1 << 1;

/// Control bit: the owned thread returns on a stop request without terminating
/// the child. Isolates the parent-death signal from the module's own explicit
/// kill.
pub const FLAG_THREAD_STOP_WITHOUT_KILL: u32 = 1 << 2;

/// Control bit: keep restarting past the restart bound. The control for
/// "spawns after give up 0".
pub const FLAG_IGNORE_RESTART_BOUND: u32 = 1 << 3;

/// Control bit: open the log file at the configured name relative to the
/// child's working directory instead of inside the granted data directory. The
/// control for "log writes outside the declared data directory 0".
pub const FLAG_LOG_OUTSIDE_DATA_DIRECTORY: u32 = 1 << 4;

/// Control bit: the owned thread stops without giving its thread handle back.
/// The control for "owned thread registrations without a matching
/// unregistration 0", which CAKE-ABI-014 requires to be balanced.
pub const FLAG_SKIP_UNREGISTER: u32 = 1 << 5;

/// Control bit (T065): run the post-exit safe-stop command a second time on
/// entering the terminal give-up state. The control for "safe stop runs on the
/// give up state 0" and, because the extra run belongs to an exit that already
/// had one, for "safe stop runs beyond one per exit 0" as well. A bit that
/// injects the run is the only way either zero can be shown capable of being
/// nonzero: without it the assertion excludes a thing the code never does.
pub const FLAG_SAFE_STOP_ON_GIVE_UP: u32 = 1 << 6;

/// Every control bit, so a reader and a test share one list. There is no bit
/// for "quiesce without killing" and there deliberately is not one: the control
/// that leaves a child running past `prepare_quiesce` is
/// [`FLAG_THREAD_STOP_WITHOUT_KILL`] together with [`FLAG_NO_DEATH_SIGNAL`],
/// because with the death signal installed the child dies when the owned thread
/// stops whether or not this module killed it, and a bit that could not change
/// the outcome would be a control that controls nothing.
pub const ALL_CONTROL_FLAGS: u32 = FLAG_EARLY_THREAD
    | FLAG_NO_DEATH_SIGNAL
    | FLAG_THREAD_STOP_WITHOUT_KILL
    | FLAG_IGNORE_RESTART_BOUND
    | FLAG_LOG_OUTSIDE_DATA_DIRECTORY
    | FLAG_SKIP_UNREGISTER
    | FLAG_SAFE_STOP_ON_GIVE_UP;

/// Why a blob was not accepted. Each maps to one Specification 4.4 status at
/// the call site; the distinction between "a version this build does not
/// implement" and "bytes that are not this schema at all" is the one the
/// module reports differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigRefusal {
    /// The blob is shorter than the fixed header, or its `total_size` field
    /// does not equal its length.
    Truncated,
    /// The first eight bytes are not [`MAGIC`].
    NotThisSchema,
    /// The magic is right and the version is not [`SCHEMA_VERSION`].
    UnsupportedVersion(u32),
    /// A reserved field is nonzero, a count is out of range, or the string
    /// table does not hold exactly the strings the counts name.
    Malformed,
    /// The blob is longer than [`CONFIG_COPY_CAPACITY`].
    TooLarge,
}

/// Where one NUL-terminated string sits inside the blob: `start` is the first
/// byte, `end` is the index of its NUL terminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    /// The string's length in bytes, not counting the terminator.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.end - self.start
    }

    /// Whether the string is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.end == self.start
    }
}

/// A decoded configuration: the scalars by value, the strings as spans into
/// the blob the caller decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub flags: u32,
    /// The signal [`DEFAULT_STOP_SIGNAL`] stands in for when this is 0. Read
    /// through [`Config::stop_signal_or_default`] and never directly, so the
    /// default lives in one place.
    pub stop_signal: u32,
    pub data_directory_handle: u64,
    pub restart_backoff_ns: u64,
    pub terminate_deadline_ns: u64,
    pub log_byte_bound: u64,
    pub restart_bound: u32,
    pub argv_count: u32,
    pub env_count: u32,
    pub safe_stop_argv_count: u32,
    pub log_name: Span,
    pub working_directory: Span,
    pub argv: [Span; MAX_ARGV],
    pub env: [Span; MAX_ENV],
    pub safe_stop_argv: [Span; MAX_SAFE_STOP_ARGV],
}

impl Config {
    /// Whether `bit` is set.
    #[must_use]
    pub const fn has(&self, bit: u32) -> bool {
        self.flags & bit != 0
    }

    /// The signal to send first when asking the child to stop:
    /// [`DEFAULT_STOP_SIGNAL`] when the configuration names none.
    #[must_use]
    pub const fn stop_signal_or_default(&self) -> u32 {
        if self.stop_signal == 0 {
            DEFAULT_STOP_SIGNAL
        } else {
            self.stop_signal
        }
    }

    /// Whether this configuration carries a post-exit safe-stop command.
    #[must_use]
    pub const fn has_safe_stop(&self) -> bool {
        self.safe_stop_argv_count != 0
    }
}

const EMPTY_SPAN: Span = Span { start: 0, end: 0 };

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_u64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes([
        bytes[at],
        bytes[at + 1],
        bytes[at + 2],
        bytes[at + 3],
        bytes[at + 4],
        bytes[at + 5],
        bytes[at + 6],
        bytes[at + 7],
    ])
}

/// Take one NUL-terminated string starting at `at`, or `None` when there is no
/// terminator before the end of the blob.
fn take(bytes: &[u8], at: usize) -> Option<(Span, usize)> {
    let mut end = at;
    while end < bytes.len() {
        if bytes[end] == 0 {
            return Some((Span { start: at, end }, end + 1));
        }
        end += 1;
    }
    None
}

/// Decode one configuration blob.
///
/// Every refusal is a refusal of the whole blob: nothing partial is returned,
/// and the caller has no half-decoded state to clean up.
///
/// # Errors
/// The [`ConfigRefusal`] naming the first rule the bytes break.
pub fn decode(bytes: &[u8]) -> Result<Config, ConfigRefusal> {
    if bytes.len() > CONFIG_COPY_CAPACITY {
        return Err(ConfigRefusal::TooLarge);
    }
    if bytes.len() < HEADER_SIZE {
        return Err(ConfigRefusal::Truncated);
    }
    let mut i = 0usize;
    while i < MAGIC.len() {
        if bytes[i] != MAGIC[i] {
            return Err(ConfigRefusal::NotThisSchema);
        }
        i += 1;
    }
    let version = read_u32(bytes, 8);
    if version != SCHEMA_VERSION {
        return Err(ConfigRefusal::UnsupportedVersion(version));
    }
    if read_u32(bytes, 76) != 0 {
        return Err(ConfigRefusal::Malformed);
    }
    if read_u64(bytes, 64) != bytes.len() as u64 {
        return Err(ConfigRefusal::Truncated);
    }
    let argv_count = read_u32(bytes, 52);
    let env_count = read_u32(bytes, 56);
    let safe_stop_argv_count = read_u32(bytes, 72);
    if argv_count == 0
        || argv_count as usize > MAX_ARGV
        || env_count as usize > MAX_ENV
        || safe_stop_argv_count as usize > MAX_SAFE_STOP_ARGV
    {
        return Err(ConfigRefusal::Malformed);
    }
    let stop_signal = read_u32(bytes, 60);
    if stop_signal > MAX_STOP_SIGNAL || stop_signal == UNCATCHABLE_SIGNAL {
        return Err(ConfigRefusal::Malformed);
    }

    let Some((log_name, mut at)) = take(bytes, HEADER_SIZE) else {
        return Err(ConfigRefusal::Malformed);
    };
    if log_name.is_empty() {
        return Err(ConfigRefusal::Malformed);
    }
    let Some((working_directory, next)) = take(bytes, at) else {
        return Err(ConfigRefusal::Malformed);
    };
    at = next;
    if working_directory.is_empty() {
        return Err(ConfigRefusal::Malformed);
    }

    let mut argv = [EMPTY_SPAN; MAX_ARGV];
    let mut n = 0usize;
    while n < argv_count as usize {
        let Some((span, next)) = take(bytes, at) else {
            return Err(ConfigRefusal::Malformed);
        };
        argv[n] = span;
        at = next;
        n += 1;
    }
    if argv[0].is_empty() {
        return Err(ConfigRefusal::Malformed);
    }

    let mut env = [EMPTY_SPAN; MAX_ENV];
    let mut n = 0usize;
    while n < env_count as usize {
        let Some((span, next)) = take(bytes, at) else {
            return Err(ConfigRefusal::Malformed);
        };
        env[n] = span;
        at = next;
        n += 1;
    }

    let mut safe_stop_argv = [EMPTY_SPAN; MAX_SAFE_STOP_ARGV];
    let mut n = 0usize;
    while n < safe_stop_argv_count as usize {
        let Some((span, next)) = take(bytes, at) else {
            return Err(ConfigRefusal::Malformed);
        };
        safe_stop_argv[n] = span;
        at = next;
        n += 1;
    }
    // A safe-stop command whose program path is empty is not a command.
    if safe_stop_argv_count != 0 && safe_stop_argv[0].is_empty() {
        return Err(ConfigRefusal::Malformed);
    }
    // The string table ends exactly where the blob does: trailing bytes are a
    // different encoding, not this one.
    if at != bytes.len() {
        return Err(ConfigRefusal::Malformed);
    }

    Ok(Config {
        flags: read_u32(bytes, 12),
        stop_signal,
        data_directory_handle: read_u64(bytes, 16),
        restart_backoff_ns: read_u64(bytes, 24),
        terminate_deadline_ns: read_u64(bytes, 32),
        log_byte_bound: read_u64(bytes, 40),
        restart_bound: read_u32(bytes, 48),
        argv_count,
        env_count,
        safe_stop_argv_count,
        log_name,
        working_directory,
        argv,
        env,
        safe_stop_argv,
    })
}

/// The scalar half of a blob to encode. The strings are passed separately
/// because a `#![no_std]` encoder cannot own them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub schema_version: u32,
    pub flags: u32,
    pub data_directory_handle: u64,
    pub restart_backoff_ns: u64,
    pub terminate_deadline_ns: u64,
    pub log_byte_bound: u64,
    pub restart_bound: u32,
    /// 0 means [`DEFAULT_STOP_SIGNAL`].
    pub stop_signal: u32,
}

/// How many bytes [`encode_into`] will write for these strings.
#[must_use]
pub fn encoded_len(
    log_name: &[u8],
    working_directory: &[u8],
    argv: &[&[u8]],
    env: &[&[u8]],
    safe_stop_argv: &[&[u8]],
) -> usize {
    let mut total = HEADER_SIZE + log_name.len() + 1 + working_directory.len() + 1;
    for s in argv {
        total += s.len() + 1;
    }
    for s in env {
        total += s.len() + 1;
    }
    for s in safe_stop_argv {
        total += s.len() + 1;
    }
    total
}

/// Encode one blob into `out`, returning the number of bytes written.
///
/// The one encoder for this schema, so a blob a test writes is a blob
/// [`decode`] reads by construction rather than by agreement.
///
/// # Errors
/// [`ConfigRefusal::Malformed`] when a string carries an interior NUL or a
/// count is out of range, and [`ConfigRefusal::TooLarge`] when `out` is
/// shorter than [`encoded_len`] says or the blob would pass
/// [`CONFIG_COPY_CAPACITY`].
pub fn encode_into(
    out: &mut [u8],
    header: &Header,
    log_name: &[u8],
    working_directory: &[u8],
    argv: &[&[u8]],
    env: &[&[u8]],
    safe_stop_argv: &[&[u8]],
) -> Result<usize, ConfigRefusal> {
    if argv.is_empty()
        || argv.len() > MAX_ARGV
        || env.len() > MAX_ENV
        || safe_stop_argv.len() > MAX_SAFE_STOP_ARGV
    {
        return Err(ConfigRefusal::Malformed);
    }
    if log_name.is_empty() || working_directory.is_empty() || argv[0].is_empty() {
        return Err(ConfigRefusal::Malformed);
    }
    if !safe_stop_argv.is_empty() && safe_stop_argv[0].is_empty() {
        return Err(ConfigRefusal::Malformed);
    }
    if header.stop_signal > MAX_STOP_SIGNAL || header.stop_signal == UNCATCHABLE_SIGNAL {
        return Err(ConfigRefusal::Malformed);
    }
    let total = encoded_len(log_name, working_directory, argv, env, safe_stop_argv);
    if total > out.len() || total > CONFIG_COPY_CAPACITY {
        return Err(ConfigRefusal::TooLarge);
    }
    out[..HEADER_SIZE].fill(0);
    out[..8].copy_from_slice(&MAGIC);
    out[8..12].copy_from_slice(&header.schema_version.to_le_bytes());
    out[12..16].copy_from_slice(&header.flags.to_le_bytes());
    out[16..24].copy_from_slice(&header.data_directory_handle.to_le_bytes());
    out[24..32].copy_from_slice(&header.restart_backoff_ns.to_le_bytes());
    out[32..40].copy_from_slice(&header.terminate_deadline_ns.to_le_bytes());
    out[40..48].copy_from_slice(&header.log_byte_bound.to_le_bytes());
    out[48..52].copy_from_slice(&header.restart_bound.to_le_bytes());
    out[52..56].copy_from_slice(&(argv.len() as u32).to_le_bytes());
    out[56..60].copy_from_slice(&(env.len() as u32).to_le_bytes());
    out[60..64].copy_from_slice(&header.stop_signal.to_le_bytes());
    out[64..72].copy_from_slice(&(total as u64).to_le_bytes());
    out[72..76].copy_from_slice(&(safe_stop_argv.len() as u32).to_le_bytes());
    out[76..80].copy_from_slice(&0u32.to_le_bytes());

    let mut at = HEADER_SIZE;
    at = put_string(out, at, log_name)?;
    at = put_string(out, at, working_directory)?;
    for s in argv {
        at = put_string(out, at, s)?;
    }
    for s in env {
        at = put_string(out, at, s)?;
    }
    for s in safe_stop_argv {
        at = put_string(out, at, s)?;
    }
    debug_assert_eq!(at, total);
    Ok(total)
}

/// Write one NUL-terminated string at `at`, returning the next free offset. An
/// interior NUL is refused rather than written: it would make the decoder read
/// a different string table than the encoder wrote.
fn put_string(out: &mut [u8], at: usize, s: &[u8]) -> Result<usize, ConfigRefusal> {
    for b in s {
        if *b == 0 {
            return Err(ConfigRefusal::Malformed);
        }
    }
    out[at..at + s.len()].copy_from_slice(s);
    out[at + s.len()] = 0;
    Ok(at + s.len() + 1)
}
