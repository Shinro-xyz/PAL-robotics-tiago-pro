//! `tiago-plan` — build an N-slot Plan, print its manifest, and compare two
//! manifests.
//!
//! Two modes, both offline and both deterministic:
//!
//! ```text
//! tiago-plan build --out-dir DIR (--gate-fixture-key | --signing-key-file PATH)
//!                  --set stub-a|stub-b|stub-c
//! tiago-plan diff --a MANIFEST --b MANIFEST
//! ```
//!
//! `build` writes the store, the Plan artifact, the capsule and one
//! configuration blob per slot, then prints `key value` lines in sorted key
//! order with no timestamps — the same convention the workspace's `demo-plan`
//! uses, so a shell script can compare two builds without parsing prose.
//!
//! `diff` reads two manifests and prints what a swap between them must touch,
//! computed by this crate's own rule ([`tiago_demo::slots::diff`]). That answer
//! is a **prediction**: the demo checks it against the closure the engine
//! computes when it applies the second Plan, and a disagreement is a finding.
//!
//! # The stub sets
//!
//! They exist to prove the transaction's shape before any ROS process is
//! involved (ledger N.0):
//!
//! - `stub-a` / `stub-b` differ in **one slot's environment value**, and are
//!   identical otherwise. The identical ones must keep their generation and their
//!   child PID across the swap; the changed one must not.
//! - `stub-c` differs from `stub-b` in **the slot `stub-a` and `stub-b` agree
//!   on**, so applying it must recreate a slot that the A→B swap left alone. If
//!   the closure did not read configuration identity, that distinction would not
//!   exist to be measured.
//! - `stub-one`, `stub-one-b`, `stub-two` exist to bisect: `stub-one` activates,
//!   `stub-two` is where a slot count starts to matter, and `stub-one-b` differs
//!   from `stub-one` in one environment value only, so a refusal about
//!   configuration content can be told apart from every other refusal.
//!
//! None of them carries a one-shot slot: whether a slot that spawns once and exits
//! is a usable step needs a real helper, and that question belongs with the
//! deployment rather than with a stub.
//!
//! A real set (`tiago-gripper`, `tiago-no-ee`) is built by `demo-b/build-plans.py`
//! from `demo-b/slots.yaml`; this binary holds no ROS knowledge at all.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lekiwi_supervisor::demo;
use tiago_demo::key::Key;
use tiago_demo::slots::{self, BuildOptions, SlotFact, SlotSet, SlotSpec};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("tiago-plan: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("build") => build(&args[1..]),
        Some("diff") => diff(&args[1..]),
        Some("descriptor") => descriptor(&args[1..]),
        Some("-h") | Some("--help") | None => {
            println!(
                "usage:\n  tiago-plan build --out-dir DIR (--gate-fixture-key | \
                 --signing-key-file PATH) --set stub-a|stub-b|stub-c\n  \
                 tiago-plan diff --a MANIFEST --b MANIFEST\n  \
                 tiago-plan descriptor --out FILE"
            );
            Ok(())
        }
        Some(other) => Err(format!("unknown mode '{other}'")),
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == name {
            return iter.next().cloned();
        }
    }
    None
}

fn required(args: &[String], name: &str) -> Result<String, String> {
    flag(args, name).ok_or_else(|| format!("{name} is required"))
}

fn build(args: &[String]) -> Result<(), String> {
    let out_dir = PathBuf::from(required(args, "--out-dir")?);
    let set = required(args, "--set")?;
    let key = signing_key(args)?;
    let set = stub_set(&set)?;

    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    // The stub child travels with the deployment (T068's rule in the workspace):
    // the configuration names a path beside the store, not a path into a build
    // tree. The `pal-*` sets name real children — the container's own `ros2` and
    // the two helper scripts — so the stub is not written for them, and their
    // configuration is what the table above says it is.
    let set = if set.name.starts_with("pal-") {
        set
    } else {
        let stub = demo::write_deployed_stub_child(&out_dir)?;
        with_stub_child(&set, &stub)
    };

    let staged = slots::build(&BuildOptions::new(out_dir.clone()), &set, &key)?;
    for (key, value) in staged.manifest() {
        println!("{key} {value}");
    }
    Ok(())
}

fn signing_key(args: &[String]) -> Result<Key, String> {
    let gate = args.iter().any(|a| a == "--gate-fixture-key");
    let file = flag(args, "--signing-key-file");
    match (gate, file) {
        (true, None) => Key::gate_fixture(),
        (false, Some(path)) => Key::from_key_file(Path::new(&path)),
        (true, Some(_)) => {
            Err("--gate-fixture-key and --signing-key-file are alternatives; give one".to_string())
        }
        (false, None) => Err(
            "one of --gate-fixture-key or --signing-key-file is required: a build that could \
             silently fall back to a fixture key would let a demo claim a policy it does not run"
                .to_string(),
        ),
    }
}

/// The three stub sets: three long-lived slots, of which one changes each way.
///
/// - `stub-a` → `stub-b` changes `end-effector` and leaves `keeper` and
///   `witness` alone.
/// - `stub-b` → `stub-c` changes `keeper` — the slot the first swap left alone —
///   and leaves `end-effector` alone.
/// - `witness` never changes in any direction, so it is the control: if it ever
///   moves, the closure read something it should not have.
///
/// One-shot slots are deliberately absent here. N.0 is about the Plan and the
/// closure; whether a slot that spawns once and exits is a usable step is N.4's
/// question, and it needs a real helper to answer.
/// The demo's real slot table: one slot per ROS node group, both end-effector
/// values sharing it, so a Plan difference is a *configuration* difference and
/// never a slot-set difference (CAKE-UPD-001 refuses Add and Remove).
///
/// Every argv is the per-node form the swap rehearsal measured
/// (`pal-findings/test-swap.sh` lines 131-186), not the aggregate launch: a slot
/// supervises one launch, and `default_controllers.launch.py` is never one of
/// them (it never exits — see `TIMING-swap-vs-relaunch.md`).
///
/// `ROS` is the container's own CLI. The engine `exec`s argv directly, so the
/// first element is an absolute path and the launch name is a real argument.
fn pal_set(name: &str, ee: &str) -> SlotSet {
    const ROS: &str = "/opt/ros/humble/bin/ros2";
    let launch = |pkg: &str, file: &str| {
        let mut argv = vec![
            ROS.to_string(),
            "launch".to_string(),
            pkg.to_string(),
            file.to_string(),
            format!("end_effector_right:={ee}"),
            format!("end_effector_left:={ee}"),
            "use_sim_time:=True".to_string(),
        ];
        argv.shrink_to_fit();
        argv
    };

    // gz keeps its configuration byte-identical across the two values, so the
    // engine leaves it alone: witness 1, by construction rather than by luck.
    let gz = SlotSpec::long_lived(
        "gz",
        vec![
            ROS.to_string(),
            "launch".to_string(),
            "tiago_pro_gazebo".to_string(),
            "tiago_pro_gazebo.launch.py".to_string(),
            "use_sim_time:=True".to_string(),
        ],
    );

    // The model swap and the controller spawners are one-shot children whose
    // completion is their exit; they carry the target value in the environment
    // so their configuration changes with it and the engine re-runs them.
    let oneshot = |slot: &str, script: &str| {
        let mut s = SlotSpec::one_shot(
            slot,
            vec!["/usr/bin/python3".to_string(), script.to_string()],
        );
        s.env = vec![format!("TARGET_EE={ee}")];
        s
    };

    // The grasper pair serves a gripper and has nothing to serve otherwise: on
    // the no-end-effector Plan it is an inert child, because the slot set is
    // frozen at start and a slot cannot be removed (measured:
    // `executable_action` refuses Remove).
    let grasper = |slot: &str| {
        if ee.contains("end-effector") {
            SlotSpec::long_lived(slot, vec!["/bin/sleep".to_string(), "infinity".to_string()])
        } else {
            SlotSpec::long_lived(
                slot,
                vec![
                    ROS.to_string(),
                    "run".to_string(),
                    "gripper_grasper_srv".to_string(),
                    "gripper_grasper_srv".to_string(),
                ],
            )
        }
    };

    SlotSet::new(
        name,
        vec![
            gz,
            SlotSpec::long_lived(
                "rsp",
                launch("tiago_pro_description", "robot_state_publisher.launch.py"),
            ),
            SlotSpec::long_lived("mg", launch("tiago_pro_moveit_config", "move_group.launch.py")),
            SlotSpec::long_lived(
                "pm2",
                launch("tiago_pro_bringup", "tiago_pro_play_motion2.launch.py"),
            ),
            grasper("gs1"),
            grasper("gs2"),
            oneshot("model-swap", "/opt/demo/model_swap.py"),
            oneshot("spawners", "/opt/demo/spawner_step.py"),
        ],
    )
}

fn stub_set(name: &str) -> Result<SlotSet, String> {
    match name {
        "pal-gripper" => return Ok(pal_set(name, "gripper")),
        "pal-noee" => return Ok(pal_set(name, "no-end-effector")),
        _ => {}
    }
    let long = |tag: &str| {
        let mut slot = SlotSpec::long_lived(tag, vec!["/bin/sleep".into(), "3600".into()]);
        slot.env = vec![format!("SLOT_TAG={tag}")];
        slot
    };
    // A slot that selects a capsule **shared by a variant** rather than derived
    // from its own name. The slot keeps its own name as the child's tag, so a
    // process table still says which slot a child belongs to; what the swap moves
    // is the capsule.
    let variant = |mut slot: SlotSpec, capsule: &str, tag: &str| {
        slot.capsule_variant = Some(capsule.to_string());
        slot.env = vec![format!("SLOT_TAG={tag}")];
        slot
    };
    let set = match name {
        "stub-a" => SlotSet::new(
            name,
            vec![long("keeper"), long("end-effector"), long("witness")],
        ),
        // Route 3's shape, in the fixture: both end effectors are **capsules**
        // admitted at start, every configuration is byte-identical between the two
        // Plans, and the swap only re-points slots at capsules the resident already
        // holds. `variants-a` and `variants-b` differ in exactly two slots' capsule
        // digests and in nothing else — no configuration changes at all.
        //
        // The pair exists because one capsule cannot back two slots: `ee` holds the
        // active variant and `ee-spare` holds the other, so each capsule is selected
        // once per Plan and the swap exchanges them.
        "variants-a" => SlotSet::new(
            name,
            vec![
                long("keeper"),
                variant(long("ee"), "ee-gripper", "ee-active"),
                variant(long("ee-spare"), "ee-noee", "ee-standby"),
                long("witness"),
            ],
        ),
        "variants-b" => SlotSet::new(
            name,
            vec![
                long("keeper"),
                variant(long("ee"), "ee-noee", "ee-active"),
                variant(long("ee-spare"), "ee-gripper", "ee-standby"),
                long("witness"),
            ],
        ),
        // Two slots on **one** capsule. The Plan is legal (our descriptor declares
        // `multi_instance: true`), which makes this the measurement of whether the
        // module can actually hold two instances in one mapping: a refusal at
        // start/ACTIVATING is the module answering no (`SUP.instance != 0`).
        "shared-capsule" => SlotSet::new(
            name,
            vec![
                long("keeper"),
                variant(long("ee-a"), "ee-shared", "ee-a"),
                variant(long("ee-b"), "ee-shared", "ee-b"),
                long("witness"),
            ],
        ),
        // Bisection sets, for localising a failure to a slot count. They are
        // part of the tool, not of the demo: a resident that refuses three slots
        // has to be told apart from one that refuses two.
        "stub-one" => SlotSet::new(name, vec![long("keeper")]),
        // Identical to `stub-one` except one environment value, i.e. the
        // smallest possible configuration change. It exists to tell a refusal
        // about configuration content apart from every other reason an apply
        // can fail.
        "stub-one-b" => {
            let mut moved = long("keeper");
            moved.env = vec!["SLOT_TAG=keeper-b".to_string()];
            SlotSet::new(name, vec![moved])
        }
        "stub-two" => SlotSet::new(name, vec![long("keeper"), long("end-effector")]),
        "stub-b" => {
            let mut moved = long("end-effector");
            moved.env = vec!["SLOT_TAG=end-effector-b".to_string()];
            SlotSet::new(name, vec![long("keeper"), moved, long("witness")])
        }
        // Differs from stub-b in the slot a and b agree on: applying it must
        // recreate `keeper`, which the a→b swap left alone.
        "stub-c" => {
            let mut keeper = long("keeper");
            keeper.env = vec!["SLOT_TAG=keeper-c".to_string()];
            let mut moved = long("end-effector");
            moved.env = vec!["SLOT_TAG=end-effector-b".to_string()];
            SlotSet::new(name, vec![keeper, moved, long("witness")])
        }
        other => {
            return Err(format!(
                "unknown --set '{other}'; the sets are stub-a, stub-b, stub-c, stub-one, \
                 stub-one-b, stub-two, variants-a, variants-b, shared-capsule. The TIAGo sets are built by \
                 demo-b/build-plans.py"
            ));
        }
    };
    Ok(set)
}

/// Point every slot's child at the deployed stub, with the slot's own tag as its
/// argument so a process table shows which slot a child belongs to.
fn with_stub_child(set: &SlotSet, stub: &Path) -> SlotSet {
    let slots = set
        .slots
        .iter()
        .map(|slot| {
            let tag = slot
                .env
                .iter()
                .find_map(|e| e.strip_prefix("SLOT_TAG="))
                .unwrap_or(&slot.name)
                .to_string();
            SlotSpec {
                argv: vec![
                    stub.display().to_string(),
                    "3".to_string(),
                    "0".to_string(),
                    "900".to_string(),
                    tag,
                ],
                // The stub calls `sleep`, so it needs the one environment the
                // workspace's own demo gives it: what it gets is what the
                // configuration names, inherited nothing.
                env: vec![demo::CHILD_ENVIRONMENT.to_string()],
                ..slot.clone()
            }
        })
        .collect();
    SlotSet {
        name: set.name.clone(),
        slots,
    }
}

/// Write the compiled descriptor this builder embeds in every capsule.
///
/// It exists so the authoring form (`descriptors/supervisor.cmdl`) can be
/// proven equal to it: `verify-descriptor.sh` compiles the `.cmdl` and compares
/// the two byte for byte, so the reviewable file and the deployed value cannot
/// drift apart.
fn descriptor(args: &[String]) -> Result<(), String> {
    let out = PathBuf::from(required(args, "--out")?);
    let bytes = tiago_demo::capsule::descriptor_bytes();
    std::fs::write(&out, &bytes).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    let mut hex = String::new();
    for b in cake_artifact::sha256(&bytes) {
        hex.push_str(&format!("{b:02x}"));
    }
    println!("descriptor_artifact {}", out.display());
    println!("descriptor_sha256 {hex}");
    Ok(())
}

fn diff(args: &[String]) -> Result<(), String> {
    let a = read_manifest(&required(args, "--a")?)?;
    let b = read_manifest(&required(args, "--b")?)?;
    let diff = tiago_demo::slots::diff_facts(&a, &b);
    // The one implementation lives in the library, so the fixture's prediction and
    // the library's own `diff` cannot drift apart. Printing is all this mode adds.
    let join = |names: &[String]| names.join(" ");
    for (label, list) in [
        ("unchanged", &diff.unchanged),
        ("changed", &diff.changed),
        ("removed", &diff.removed),
        ("added", &diff.added),
    ] {
        println!("{label} {}", join(list));
    }
    Ok(())
}

/// One manifest reduced to the facts a diff compares, in file order.
///
/// Reads `slot.<name>.uuid` and `slot.<name>.config_digest`. `slots::build`
/// refuses a slot name containing whitespace, so a name is one field and the
/// `key value` split is unambiguous here.
fn read_manifest(path: &str) -> Result<Vec<SlotFact>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut names: Vec<String> = Vec::new();
    let mut uuids: std::collections::BTreeMap<String, [u8; 16]> = std::collections::BTreeMap::new();
    let mut digests: std::collections::BTreeMap<String, [u8; 32]> =
        std::collections::BTreeMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        let Some(rest) = key.strip_prefix("slot.") else {
            continue;
        };
        let Some((name, field)) = rest.rsplit_once('.') else {
            continue;
        };
        match field {
            "uuid" => {
                uuids.insert(name.to_string(), parse_hex::<16>(value, "uuid")?);
                names.push(name.to_string());
            }
            "config_digest" => {
                digests.insert(name.to_string(), parse_hex::<32>(value, "config_digest")?);
            }
            _ => {}
        }
    }
    let mut facts = Vec::with_capacity(names.len());
    for name in names {
        let uuid = uuids
            .get(&name)
            .copied()
            .ok_or_else(|| format!("{path}: slot {name} carries no uuid"))?;
        let config_digest = digests
            .get(&name)
            .copied()
            .ok_or_else(|| format!("{path}: slot {name} carries no config_digest"))?;
        facts.push(SlotFact {
            name,
            slot_uuid: uuid,
            config_digest,
        });
    }
    Ok(facts)
}

/// `N` bytes of lowercase hex, named in the refusal.
fn parse_hex<const N: usize>(value: &str, field: &str) -> Result<[u8; N], String> {
    if value.len() != N * 2 {
        return Err(format!("{field} '{value}' is not {} hex characters", N * 2));
    }
    let mut out = [0u8; N];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)
            .map_err(|_| format!("{field} '{value}' is not hexadecimal"))?;
    }
    Ok(out)
}
