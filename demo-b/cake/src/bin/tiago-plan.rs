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
//! # The three stub sets
//!
//! They exist to prove the transaction's shape before any ROS process is
//! involved (ledger N.0):
//!
//! - `stub-a` / `stub-b` differ in two slots and one one-shot slot, and are
//!   identical in the rest. The identical ones must keep their generation and
//!   their child PID across the swap.
//! - `stub-c` differs from `stub-b` in **the slot `stub-a` and `stub-b` agree
//!   on**, so applying it must recreate a slot that the A→B swap left alone. If
//!   the closure did not read configuration identity, that distinction would not
//!   exist to be measured.
//!
//! A real set (`tiago-gripper`, `tiago-no-ee`) is built by `demo-b/build-plans.py`
//! from `demo-b/slots.yaml`; this binary holds no ROS knowledge at all.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lekiwi_supervisor::demo;
use tiago_demo::key::Key;
use tiago_demo::slots::{self, BuildOptions, SlotSet, SlotSpec};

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
        Some("-h") | Some("--help") | None => {
            println!(
                "usage:\n  tiago-plan build --out-dir DIR (--gate-fixture-key | \
                 --signing-key-file PATH) --set stub-a|stub-b|stub-c\n  \
                 tiago-plan diff --a MANIFEST --b MANIFEST"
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
    // tree.
    let stub = demo::write_deployed_stub_child(&out_dir)?;
    let set = with_stub_child(&set, &stub);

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
fn stub_set(name: &str) -> Result<SlotSet, String> {
    let long = |tag: &str| {
        let mut slot = SlotSpec::long_lived(tag, vec!["/bin/sleep".into(), "3600".into()]);
        slot.env = vec![format!("SLOT_TAG={tag}")];
        slot
    };
    let set = match name {
        "stub-a" => SlotSet::new(
            name,
            vec![long("keeper"), long("end-effector"), long("witness")],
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
                "unknown --set '{other}'; this binary knows stub-a, stub-b, stub-c. The TIAGo \
                 sets are built by demo-b/build-plans.py"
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

fn diff(args: &[String]) -> Result<(), String> {
    let a = read_manifest(&required(args, "--a")?)?;
    let b = read_manifest(&required(args, "--b")?)?;

    let mut unchanged: Vec<&str> = Vec::new();
    let mut changed: Vec<&str> = Vec::new();
    let mut removed: Vec<&str> = Vec::new();
    for (name, digest) in &a {
        match b.iter().find(|(other, _)| other == name) {
            None => removed.push(name),
            Some((_, other)) if other == digest => unchanged.push(name),
            Some(_) => changed.push(name),
        }
    }
    let mut added: Vec<&str> = b
        .iter()
        .filter(|(name, _)| !a.iter().any(|(other, _)| other == name))
        .map(|(name, _)| name.as_str())
        .collect();

    for list in [&mut unchanged, &mut changed, &mut removed, &mut added] {
        list.sort_unstable();
    }
    for (label, list) in [
        ("unchanged", unchanged),
        ("changed", changed),
        ("removed", removed),
        ("added", added),
    ] {
        println!("{label} {}", list.join(" "));
    }
    Ok(())
}

/// One manifest reduced to `(slot name, its config digest)`, in file order.
fn read_manifest(path: &str) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut rows = Vec::new();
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
        if field == "config_digest" {
            rows.push((name.to_string(), value.to_string()));
        }
    }
    Ok(rows)
}
