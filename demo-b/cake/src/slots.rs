//! The N-slot Plan builder: a deployment and the Plan that names it.
//!
//! This is the one thing the Cake workspace does not already have. Its demo
//! builder (`lekiwi_supervisor::demo::build`) stages one slot whose name and
//! identity are constants ([`lekiwi_supervisor::wire::SLOT_NAME`]); route B
//! needs N instances of the same implementation, each with its own
//! configuration, sharing one capsule digest and one signature.
//!
//! # What a build produces
//!
//! A content-addressed store holding the signed supervisor capsule and one
//! configuration blob per slot; a Plan artifact naming every slot and granting
//! each one PERSISTENCE-class access to its own log directory; and a manifest of
//! `key value` lines (sorted, no timestamps) so a second process can decide what
//! was built without reading this one's output.
//!
//! # The identity rules, stated because the closure depends on them
//!
//! - **`slot_uuid` comes from the slot's name** ([`slot_uuid`]). Two Plans that
//!   both have a slot called `rsp` name the *same* identity, which is what makes
//!   "unchanged" a thing the closure can observe rather than a thing the author
//!   asserts.
//! - **Every slot carries the same `implementation_id` and its own capsule.** The
//!   payload is the same module in each; the capsule differs by `build_id`
//!   because one capsule cannot back two slots in a resident (see
//!   `crate::capsule`). A capsule's identity is derived from the slot's **name**,
//!   so the same slot has the same capsule in two Plans and a swap changes
//!   configurations, never code — CAKE-UPD-002's "immutable configuration creates
//!   a new generation" applies per slot, and the slots whose configuration did not
//!   change keep their generation and their child process.
//! - **the store is content-addressed and shared by the two Plans.** Building B
//!   beside A must not re-admit A's objects under new identities, or the closure
//!   would see a store difference where there is none.

use std::path::PathBuf;

use cake_artifact;
use cake_capsule::DOMAIN_IMPLEMENTATION;
use cake_plan::model::{Plan, PlanResource, PlanSlot};
use cake_plan::Digest32;
use cake_runtime::resources;
use cake_store::Store;

use crate::key::Key;
use lekiwi_supervisor::{pack, wire};

use crate::config;

/// One slot: a name, the child it supervises, and the few configuration facts
/// the supervisor needs to stop it.
#[derive(Debug, Clone)]
pub struct SlotSpec {
    /// Stable across Plans. The identity is derived from this string, so a
    /// slot that keeps its name keeps its `slot_uuid`, its generation and — if
    /// its configuration is unchanged — its child process.
    pub name: String,
    /// The child command and its arguments, exactly as the supervisor will
    /// `exec` them.
    pub argv: Vec<String>,
    /// `KEY=value` pairs in the child's environment. Part of the configuration's
    /// identity, so this is how a slot is told which end effector it is for.
    pub env: Vec<String>,
    /// The signal `terminate_child` sends first; 0 takes the schema's default
    /// (SIGTERM).
    pub stop_signal: u32,
    /// Restarts permitted after the first spawn. `Some(0)` is a one-shot slot:
    /// spawn once, and its exit is the event the composition layer waits for.
    pub restart_bound: Option<u32>,
    /// How long the child gets after the stop signal before escalation.
    pub terminate_deadline_ns: Option<u64>,
    /// Run once per observed child exit, whatever ended it.
    pub safe_stop_argv: Vec<String>,
    /// Whether this slot's `argv` survives the builder's stub substitution.
    ///
    /// The stub sets exist to prove the transaction's shape with a child that needs nothing,
    /// and the builder replaces every slot's command with the deployed stub so a Plan always
    /// names a file that exists. A fixture that is *about* the child — the one-shot re-run
    /// probe (`tests/fixture-oneshot.sh`) — sets this, because what it measures is how many
    /// times the child it named was actually executed.
    pub keep_argv: bool,
    /// Which capsule this slot selects, when that is **not** the slot's own
    /// name.
    ///
    /// `None` keeps the original rule (a capsule per slot, identity derived
    /// from the slot name), which is what makes a swap a configuration change
    /// and never a code change. `Some(label)` names a capsule shared by the
    /// variant, so two Plans can point one slot at two different held capsules
    /// while every configuration stays byte-identical — the "end effector as
    /// code" shape (`FINDING-two-bounds-to-a-configuration-swap.md`, route 3).
    /// Two slots in one Plan must not select the same label.
    pub capsule_variant: Option<String>,
}

impl SlotSpec {
    /// A slot that runs its child and keeps it running.
    #[must_use]
    pub fn long_lived(name: &str, argv: Vec<String>) -> Self {
        Self {
            name: name.to_string(),
            argv,
            env: Vec::new(),
            stop_signal: 0,
            restart_bound: None,
            terminate_deadline_ns: None,
            safe_stop_argv: Vec::new(),
            capsule_variant: None,
            keep_argv: false,
        }
    }

    /// A slot whose child does one job and exits. Its exit — not its health —
    /// is the completion signal, because a module that spawned a child reports
    /// HEALTHY (`lekiwi-supervisor/capsule/src/supervisor.rs::recompute_health`).
    #[must_use]
    pub fn one_shot(name: &str, argv: Vec<String>) -> Self {
        Self {
            restart_bound: Some(0),
            ..Self::long_lived(name, argv)
        }
    }
}

/// A named set of slots: one Plan's worth.
#[derive(Debug, Clone)]
pub struct SlotSet {
    /// The Plan's name, which is also its Plan file name.
    pub name: String,
    pub slots: Vec<SlotSpec>,
}

impl SlotSet {
    #[must_use]
    pub fn new(name: &str, slots: Vec<SlotSpec>) -> Self {
        Self {
            name: name.to_string(),
            slots,
        }
    }

    /// The slot with this name, if the set has one.
    #[must_use]
    pub fn slot(&self, name: &str) -> Option<&SlotSpec> {
        self.slots.iter().find(|slot| slot.name == name)
    }
}

/// What a build wrote, and the identities a caller needs to act on it.
#[derive(Debug, Clone)]
pub struct Staged {
    /// The store, which is also the resident's state root.
    pub store_root: PathBuf,
    /// The Plan artifact the resident configuration's `plan_artifact` names.
    pub plan_artifact: PathBuf,
    /// The artifact's own content digest, read back out of the bytes this build
    /// wrote through the engine's own reader (`PlanArtifact::read`).
    ///
    /// Exposed so a caller can decide "is the resident running the Plan I built"
    /// without re-implementing the artifact's header layout. The shell fixture
    /// used to splice 40 bytes, 32 zeros and the tail to recompute this, which
    /// coupled a demo assertion to a wire layout it has no business knowing.
    pub plan_digest: [u8; 32],
    /// Per slot: its identity, its capsule's identity and its configuration's.
    /// Two Plans compared field by field is the whole of "which slots changed" —
    /// and because the capsule identity is derived from the slot's name, an
    /// unchanged slot compares equal on both digests and a changed one differs on
    /// the configuration alone.
    pub slots: Vec<StagedSlot>,
    /// The public half of the key that verifies the capsule.
    pub public_key: [u8; 32],
}

/// One slot as staged: what the Plan says and what the closure will compare.
#[derive(Debug, Clone)]
pub struct StagedSlot {
    pub name: String,
    pub slot_uuid: [u8; 16],
    /// This slot's capsule, and the artifact it was written to.
    pub capsule_digest: [u8; 32],
    pub capsule_artifact: PathBuf,
    pub config_digest: [u8; 32],
    pub config_artifact: PathBuf,
    pub relative_data_directory: PathBuf,
}

impl Staged {
    /// The manifest, as `key value` lines in sorted key order, no timestamps.
    /// One line per fact a second process needs; slot lines are prefixed with
    /// the slot's name so two slots' facts can never be confused.
    #[must_use]
    pub fn manifest(&self) -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = vec![
            ("store_root".into(), self.store_root.display().to_string()),
            (
                "plan_artifact".into(),
                self.plan_artifact.display().to_string(),
            ),
            ("plan_digest".into(), hex(&self.plan_digest)),
            ("public_key".into(), hex(&self.public_key)),
            ("slots".into(), self.slots.len().to_string()),
        ];
        for slot in &self.slots {
            rows.push((format!("slot.{}.uuid", slot.name), hex(&slot.slot_uuid)));
            rows.push((
                format!("slot.{}.capsule", slot.name),
                slot.capsule_artifact.display().to_string(),
            ));
            rows.push((
                format!("slot.{}.capsule_digest", slot.name),
                hex(&slot.capsule_digest),
            ));
            rows.push((
                format!("slot.{}.config_digest", slot.name),
                hex(&slot.config_digest),
            ));
            rows.push((
                format!("slot.{}.config_artifact", slot.name),
                slot.config_artifact.display().to_string(),
            ));
            rows.push((
                format!("slot.{}.data_directory", slot.name),
                slot.relative_data_directory.display().to_string(),
            ));
        }
        rows.sort();
        rows
    }
}

/// What a caller may vary about one build.
#[derive(Debug, Clone)]
pub struct BuildOptions {
    /// The directory the store, the Plan and the capsule files are written
    /// under. Two Plans of one deployment share it, so the second build reuses
    /// the first's admitted objects instead of duplicating them.
    pub out_dir: PathBuf,
    /// Every child's working directory is created under here, one per slot, so
    /// two children cannot write over each other's files.
    pub child_cwd_root: PathBuf,
}

impl BuildOptions {
    #[must_use]
    pub fn new(out_dir: PathBuf) -> Self {
        let child_cwd_root = out_dir.join("child-cwd");
        Self {
            out_dir,
            child_cwd_root,
        }
    }
}

/// The `slot_uuid` of a slot named `name`.
///
/// Derived, not assigned: a table of identities would be a second place to keep
/// in step with the slot names, and the one property the closure needs —
/// "`rsp` in Plan A is `rsp` in Plan B" — follows from the name and nothing
/// else.
#[must_use]
pub fn slot_uuid(name: &str) -> [u8; 16] {
    cake_artifact::id128(crate::DOMAIN_SLOT, name)
}

/// Build one slot set under `options.out_dir`, signed with `key`.
///
/// # Errors
/// A message naming what failed: a directory that could not be created, a store
/// that would not admit an object, or a Plan that does not compile.
pub fn build(options: &BuildOptions, set: &SlotSet, key: &Key) -> Result<Staged, String> {
    if set.slots.is_empty() {
        return Err(format!("slot set '{}' names no slots", set.name));
    }
    let mut seen: Vec<&str> = Vec::new();
    for slot in &set.slots {
        if slot.argv.is_empty() {
            return Err(format!("slot '{}' names no child command", slot.name));
        }
        // A name with whitespace cannot be read back out of a manifest line
        // (`key value`, and the key carries the name) and would vanish from every
        // diff silently, so it is refused where it is cheap to refuse.
        if slot.name.chars().any(char::is_whitespace) {
            return Err(format!(
                "slot name '{}' contains whitespace; a slot name must survive being written into \
                 a 'slot.<name>.<field> value' manifest line",
                slot.name
            ));
        }
        if seen.contains(&slot.name.as_str()) {
            return Err(format!(
                "slot '{}' appears twice in '{}'",
                slot.name, set.name
            ));
        }
        seen.push(&slot.name);
    }

    // Canonical first: a caller's relative `--out-dir` would otherwise be baked
    // into the signed configuration as a relative `working_directory` and into
    // the manifest as a relative `store_root`, which the resident resolves
    // against ITS working directory. Measured: `--out-dir ../../x` produced a
    // manifest the resident refused with "must be an absolute path".
    std::fs::create_dir_all(&options.out_dir)
        .map_err(|e| format!("cannot create {}: {e}", options.out_dir.display()))?;
    let out_dir = std::fs::canonicalize(&options.out_dir).map_err(|e| {
        format!(
            "cannot resolve the absolute path of {}: {e}",
            options.out_dir.display()
        )
    })?;
    let child_cwd_root = out_dir.join("child-cwd");

    let plans_dir = out_dir.join("plans");
    let artifacts_dir = out_dir.join("artifacts");
    for dir in [&plans_dir, &artifacts_dir, &child_cwd_root] {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }

    // One capsule per slot: their payload and their descriptor, with a
    // `build_id` derived from the slot's own name. A capsule cannot back two
    // slots — the payload refuses a second live instance — so the capsule set is
    // as wide as the slot set. See [`crate::capsule`].
    let profile = pack::profile();
    let store = Store::open(&out_dir.join("state-root"))
        .map_err(|e| format!("cannot open the store: {e}"))?;

    let implementation_id = cake_artifact::id128(DOMAIN_IMPLEMENTATION, wire::IMPLEMENTATION_NAME);
    let persistence = resources::class_id(cake_runtime::fixture::persistence_class_name());

    let mut plan_slots: Vec<PlanSlot> = Vec::new();
    let mut plan_resources: Vec<PlanResource> = Vec::new();
    let mut staged_slots: Vec<StagedSlot> = Vec::new();

    for slot in &set.slots {
        // A slot selects its own capsule unless it names a variant. Two slots
        // selecting one capsule is refused by the resident (`non-multi-
        // instance-selected-twice` for a single-instance payload), so a variant
        // Two slots on one capsule is refused by the **resident**, not by the
        // builder, and only when the module's descriptor says
        // `multi_instance: false`. This demo's descriptor says `true`
        // (`crate::capsule`), so the Plan is legal — and whether the module can
        // actually hold two instances is the question the `shared-capsule` set
        // exists to measure (a refusal at ACTIVATING is the module answering no).
        let capsule_identity = slot.capsule_variant.as_deref().unwrap_or(&slot.name);
        let capsule_bytes = crate::capsule::signed_capsule(&profile, capsule_identity, key);
        let capsule_path = artifacts_dir.join(format!("{}.{}.cakecap", set.name, slot.name));
        std::fs::write(&capsule_path, &capsule_bytes)
            .map_err(|e| format!("cannot write {}: {e}", capsule_path.display()))?;

        // The binding check, on the capsule this build actually produced: the
        // public half the caller will trust must verify the signature the seed
        // just made. Their builder checks theirs (`demo::build`); ours is a
        // different manifest, so ours is checked rather than inherited.
        let capsule = cake_capsule::Capsule::read(&capsule_bytes, &profile.digest().bytes)
            .map_err(|e| {
                format!(
                    "slot '{}': the signed capsule does not read back: {e:?}",
                    slot.name
                )
            })?;
        capsule.verify_signature(key.public_key()).map_err(|e| {
            format!(
                "slot '{}': the declared public key does not verify this capsule's signature: {e:?}",
                slot.name
            )
        })?;
        let (capsule_digest, _) = store.admit(&capsule_bytes).map_err(|e| {
            format!(
                "slot '{}': capsule not admitted to the store: {e}",
                slot.name
            )
        })?;

        let cwd = child_cwd_root.join(&slot.name);
        std::fs::create_dir_all(&cwd)
            .map_err(|e| format!("cannot create {}: {e}", cwd.display()))?;
        let config_bytes = config::encode(slot, &cwd);
        let (config_digest, _) = store
            .admit(&config_bytes)
            .map_err(|e| format!("slot '{}': configuration not admitted: {e}", slot.name))?;
        let config_artifact = artifacts_dir.join(format!("{}.{}.config", set.name, slot.name));
        std::fs::write(&config_artifact, &config_bytes)
            .map_err(|e| format!("cannot write {}: {e}", config_artifact.display()))?;

        let uuid = slot_uuid(&slot.name);
        plan_slots.push(PlanSlot {
            slot_uuid: uuid,
            implementation_id,
            capsule_digest: Digest32::new(capsule_digest),
            config_digest: Digest32::new(config_digest),
            config_schema_id: config::schema_id(),
            config_schema_version: wire::SCHEMA_VERSION,
            // Specification 12.2 assigns no bit at v1.0: carried opaque, zero.
            flags: 0,
            slot_name: slot.name.clone(),
            impl_name: wire::IMPLEMENTATION_NAME.to_string(),
        });
        plan_resources.push(PlanResource {
            slot: uuid,
            resource_class_id: persistence,
            name: config::resource_name().to_string(),
            // Specification 14.2 publishes no numeric encoding for the v1
            // rights vocabulary; zero rather than an invented bit.
            rights: 0,
        });
        staged_slots.push(StagedSlot {
            name: slot.name.clone(),
            slot_uuid: uuid,
            capsule_digest,
            capsule_artifact: capsule_path,
            config_digest,
            config_artifact,
            relative_data_directory: config::relative_data_directory(slot),
        });
    }

    let plan = Plan {
        target_profile_digest: Digest32::new(profile.digest().bytes),
        // An opaque identity in Specification 12.1, naming what this Plan is.
        policy_digest: Digest32::new(cake_artifact::sha256(b"dev.shinro.tiago.demo plan policy")),
        slots: plan_slots,
        bindings: Vec::new(),
        resources: plan_resources,
        lifecycle_edges: Vec::new(),
    };
    let artifact = plan
        .compile()
        .map_err(|e| format!("the Plan for '{}' does not compile: {e}", set.name))?;
    let plan_digest = cake_plan::PlanArtifact::read(&artifact)
        .map_err(|e| format!("the Plan for '{}' does not read back: {e}", set.name))?
        .digest();
    let plan_artifact = plans_dir.join(format!("{}.cakepln", set.name));
    std::fs::write(&plan_artifact, &artifact)
        .map_err(|e| format!("cannot write {}: {e}", plan_artifact.display()))?;

    Ok(Staged {
        store_root: out_dir.join("state-root"),
        plan_artifact,
        plan_digest,
        slots: staged_slots,
        public_key: *key.public_key(),
    })
}

/// The facts a diff compares: a slot's identity and the two digests that decide
/// whether it moves.
///
/// A named type rather than a tuple so the two producers — a [`Staged`] build and
/// a manifest file — cannot disagree about field order, and so there is one diff
/// implementation ([`diff_facts`]) instead of one per producer. It was two, and the
/// fixture asserted against the untested one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotFact {
    pub name: String,
    pub slot_uuid: [u8; 16],
    pub config_digest: [u8; 32],
}

impl Staged {
    /// This build's facts, in slot order.
    #[must_use]
    pub fn facts(&self) -> Vec<SlotFact> {
        self.slots
            .iter()
            .map(|slot| SlotFact {
                name: slot.name.clone(),
                slot_uuid: slot.slot_uuid,
                config_digest: slot.config_digest,
            })
            .collect()
    }
}

/// Compare two sets of facts slot by slot: which slots are identical, which
/// changed, which are only in one.
///
/// The one implementation. [`diff`] feeds it from two builds; `tiago-plan diff`
/// feeds it from two manifests, because those are what a shell script has.
#[must_use]
pub fn diff_facts(left: &[SlotFact], right: &[SlotFact]) -> SlotDiff {
    let mut unchanged = Vec::new();
    let mut changed = Vec::new();
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for fact in left {
        match right.iter().find(|other| other.slot_uuid == fact.slot_uuid) {
            None => removed.push(fact.name.clone()),
            Some(other) if other.config_digest == fact.config_digest => {
                unchanged.push(fact.name.clone())
            }
            Some(_) => changed.push(fact.name.clone()),
        }
    }
    for fact in right {
        if !left.iter().any(|other| other.slot_uuid == fact.slot_uuid) {
            added.push(fact.name.clone());
        }
    }
    SlotDiff {
        unchanged,
        changed,
        removed,
        added,
    }
}

/// Two stagings compared. See [`diff_facts`].
#[must_use]
pub fn diff(left: &Staged, right: &Staged) -> SlotDiff {
    diff_facts(&left.facts(), &right.facts())
}

/// The four lists [`diff`] produces, each sorted by the slot set's own order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotDiff {
    pub unchanged: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

impl SlotDiff {
    /// The number of slots a swap of this pair must touch.
    #[must_use]
    pub fn touched(&self) -> usize {
        self.changed.len() + self.removed.len() + self.added.len()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
